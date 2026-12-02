//! Whisper (whisper.cpp; CUDA / Vulkan / CPU — залежно від збірки): завантаження на вимогу,
//! вивантаження після простою.
use std::path::Path;
use std::time::Instant;
use whisper_rs::{FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters, WhisperState};

pub const BACKEND: &str = if cfg!(feature = "cuda") {
    "CUDA"
} else if cfg!(feature = "vulkan") {
    "Vulkan"
} else {
    "CPU"
};

/// Ваги + робочий стан (буфери ~250 МБ) живуть разом і перевикористовуються між фразами:
/// новий стан на кожну фразу — це зайві виділення пам'яті й затримка.
pub struct Stt {
    model: Option<(WhisperContext, WhisperState)>,
    pub last_used: Instant,
}

/// Потоки CPU: для GPU-збірок вистачає 4, для CPU — усі фізичні ядра (≈ половина логічних).
fn threads() -> i32 {
    let n = std::thread::available_parallelism().map_or(4, |n| n.get()) as i32;
    if BACKEND == "CPU" { (n / 2).clamp(2, 16) } else { 4.min(n) }
}

/// Типові «галюцинації» Whisper на тиші/шумі.
const HALLUCINATIONS: &[&str] = &[
    "дякую за перегляд", "дякуємо за перегляд", "субтитри", "підписуйтесь", "продовження слідує",
    "спасибо за просмотр", "редактор субтитров", "thank you for watching", "ставте лайк",
];

impl Stt {
    pub fn new() -> Self {
        Stt { model: None, last_used: Instant::now() }
    }

    pub fn loaded(&self) -> bool {
        self.model.is_some()
    }

    pub fn load(&mut self, path: &Path) -> Result<(), String> {
        if self.model.is_some() {
            return Ok(());
        }
        if !path.exists() {
            return Err(format!("не знайдено модель {}", path.display()));
        }
        let t = Instant::now();
        let mut p = WhisperContextParameters::default();
        // flash attention прискорює лише CUDA; у Vulkan-бекенді частина операцій тоді йде на CPU
        p.use_gpu(BACKEND != "CPU").flash_attn(BACKEND != "Vulkan");
        let ctx = WhisperContext::new_with_params(path, p).map_err(|e| format!("модель {}: {e}", path.display()))?;
        let st = ctx.create_state().map_err(|e| format!("state: {e}"))?;
        crate::win::log(&format!("Модель Whisper ({BACKEND}) завантажена за {:.1} c", t.elapsed().as_secs_f32()));
        self.model = Some((ctx, st));
        self.last_used = Instant::now();
        Ok(())
    }

    pub fn unload(&mut self) {
        if self.model.take().is_some() {
            crate::win::log("Модель Whisper вивантажена (простій)");
        }
    }

    pub fn transcribe(&mut self, audio: &[f32], lang: &str, prompt: &str, beam: i32) -> Result<String, String> {
        self.last_used = Instant::now();
        let (_, st) = self.model.as_mut().ok_or("модель не завантажена")?;
        // на процесорі beam search уповільнює в ~4 рази (15 с замість 4 на фразу) — там лише жадібний пошук
        let beam = if BACKEND == "CPU" { 1 } else { beam };
        let strategy = if beam > 1 {
            SamplingStrategy::BeamSearch { beam_size: beam, patience: -1.0 }
        } else {
            SamplingStrategy::Greedy { best_of: 1 }
        };
        let mut p = FullParams::new(strategy);
        p.set_language(if lang == "auto" { None } else { Some(lang) });
        if !prompt.is_empty() {
            p.set_initial_prompt(prompt);
        }
        p.set_n_threads(threads());
        if BACKEND == "CPU" {
            // енкодер завжди рахує 30-секундне вікно (1500 кадрів); для короткої фрази на CPU це
            // основна затримка — обмежуємо вікно реальною довжиною аудіо із запасом
            let frames = (audio.len() as f32 / 16_000.0 * 50.0) as i32 + 128;
            if frames < 1500 {
                p.set_audio_ctx(frames.max(256));
            }
        }
        p.set_no_context(true);
        p.set_suppress_blank(true);
        p.set_no_speech_thold(0.6);
        p.set_print_progress(false);
        p.set_print_realtime(false);
        p.set_print_special(false);
        p.set_print_timestamps(false);
        st.full(p, audio).map_err(|e| format!("розпізнавання: {e}"))?;
        let mut out = String::new();
        for i in 0..st.full_n_segments() {
            if let Some(seg) = st.get_segment(i) {
                if seg.no_speech_probability() > 0.8 {
                    continue;
                }
                if let Ok(s) = seg.to_str_lossy() {
                    out.push_str(&s);
                }
            }
        }
        let text = out.split_whitespace().collect::<Vec<_>>().join(" ");
        let low = text.to_lowercase();
        if HALLUCINATIONS.iter().any(|h| low.contains(h)) && text.split_whitespace().count() <= 6 {
            return Ok(String::new());
        }
        Ok(text)
    }
}

/// Заміни цілих слів/фраз без урахування регістру; велика перша літера оригіналу зберігається.
pub fn apply_replacements(text: &str, map: &[(String, String)]) -> String {
    let is_word = |c: char| c.is_alphanumeric() || c == '\'' || c == '’';
    let mut chars: Vec<char> = text.chars().collect();
    for (from, to) in map {
        let key: Vec<char> = from.to_lowercase().chars().collect();
        if key.is_empty() {
            continue;
        }
        let mut out = Vec::with_capacity(chars.len());
        let mut i = 0;
        while i < chars.len() {
            let fits = i + key.len() <= chars.len()
                && chars[i..i + key.len()].iter().zip(&key).all(|(a, b)| a.to_lowercase().eq(std::iter::once(*b)))
                && (i == 0 || !is_word(chars[i - 1]))
                && (i + key.len() == chars.len() || !is_word(chars[i + key.len()]));
            if fits {
                let mut rep: Vec<char> = to.chars().collect();
                if chars[i].is_uppercase() {
                    if let Some(f) = rep.first_mut() {
                        if f.is_lowercase() {
                            *f = f.to_uppercase().next().unwrap_or(*f);
                        }
                    }
                }
                out.extend(rep);
                i += key.len();
            } else {
                out.push(chars[i]);
                i += 1;
            }
        }
        chars = out;
    }
    chars.into_iter().collect()
}
