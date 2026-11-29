//! Голосовий ввід скрізь: тримаєш клавішу (типово правий Ctrl) — говориш — відпускаєш,
//! текст з'являється в активному полі. Whisper локально + необов'язкова чистка через LM Studio.
//! Керування — іконка в треї (лівий клік: увімкнути/вимкнути, правий: меню).
//!
//!   voice-input.exe                     робота у фоні
//!   voice-input.exe test a.wav [мова]   розпізнати WAV-файл (перевірка без мікрофона)
#![windows_subsystem = "windows"]

mod audio;
mod config;
mod icon;
mod inject;
mod learn;
mod llm;
mod stt;
mod tray;
mod win;

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, KBDLLHOOKSTRUCT, WM_KEYDOWN, WM_KEYUP, WM_SYSKEYDOWN, WM_SYSKEYUP,
};

pub enum Ev {
    Down,
    Up,
    Cancel,
    Reload,
}

pub static TX: OnceLock<Sender<Ev>> = OnceLock::new();
pub static HOTKEY: AtomicU32 = AtomicU32::new(0xA3);
pub static HELD: AtomicBool = AtomicBool::new(false);
pub static ENABLED: AtomicBool = AtomicBool::new(true);
pub static LLM_ON: AtomicBool = AtomicBool::new(true);
pub static LEARN_ON: AtomicBool = AtomicBool::new(true);
static OTHER: AtomicBool = AtomicBool::new(false);

const LLKHF_INJECTED: u32 = 0x10;

/// Низькорівневий хук клавіатури: лише стежить, нічого не блокує (комбінації з Ctrl працюють як завжди).
/// Стан клавіші відстежується завжди, а події йдуть лише коли диктування увімкнене.
unsafe extern "system" fn hook(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code >= 0 {
        let k = unsafe { &*(lp as *const KBDLLHOOKSTRUCT) };
        if k.flags & LLKHF_INJECTED == 0 {
            let down = matches!(wp as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
            let up = matches!(wp as u32, WM_KEYUP | WM_SYSKEYUP);
            let send = |e| {
                if ENABLED.load(Ordering::Relaxed) {
                    if let Some(tx) = TX.get() {
                        let _ = tx.send(e);
                    }
                }
            };
            if k.vkCode == HOTKEY.load(Ordering::Relaxed) {
                if down && !HELD.swap(true, Ordering::Relaxed) {
                    OTHER.store(false, Ordering::Relaxed);
                    send(Ev::Down);
                } else if up {
                    HELD.store(false, Ordering::Relaxed);
                    if !OTHER.load(Ordering::Relaxed) {
                        send(Ev::Up);
                    }
                }
            } else if down && HELD.load(Ordering::Relaxed) && !OTHER.swap(true, Ordering::Relaxed) {
                send(Ev::Cancel); // це комбінація (Ctrl+C тощо), а не диктування
            }
        }
    }
    unsafe { CallNextHookEx(std::ptr::null_mut(), code, wp, lp) }
}

fn model_error(e: &str) {
    win::log(&format!("Помилка: {e}"));
    tray::notify("Голосовий ввід: модель", e, true);
}

/// Розпізнати, почистити, вставити.
fn process(cfg: &config::Config, stt: &mut stt::Stt, learner: &mut learn::Learner, audio: &[f32], insert: bool)
           -> Option<String> {
    let sec = audio.len() as f32 / 16_000.0;
    let level = audio::rms(audio);
    if sec < 0.3 || level < 0.002 {
        win::log(&format!("Пропуск: {sec:.1} c, рівень {level:.4} (тиша або надто коротко)"));
        return None;
    }
    if let Err(e) = stt.load(&cfg.model_path) {
        model_error(&e);
        return None;
    }
    let t = Instant::now();
    let fix = |s: &str| stt::apply_replacements(&stt::apply_replacements(s, &cfg.replacements), learner.replacements());
    let raw = match stt.transcribe(audio, &cfg.language, &learner.prompt(&cfg.initial_prompt), cfg.beam_size) {
        Ok(s) => fix(&s),
        Err(e) => {
            win::log(&format!("Помилка: {e}"));
            return None;
        }
    };
    let t_stt = t.elapsed().as_secs_f32();
    if raw.is_empty() {
        win::log(&format!("Нічого не розпізнано ({sec:.1} c аудіо)"));
        return None;
    }
    let t = Instant::now();
    let clean = llm::cleanup(cfg, &raw).map(|c| fix(&c));
    let t_llm = t.elapsed().as_secs_f32();
    let llm_used = clean.is_some();
    let mut text = clean.clone().unwrap_or_else(|| raw.clone());
    if text.chars().last().is_some_and(char::is_alphanumeric) {
        text.push('.'); // Whisper часто губить крапку в кінці фрази
    }
    // приватність: повний текст у журнал — лише якщо людина сама ввімкнула log_text
    let shown = if cfg.log_text { text.clone() } else { format!("{} слів", text.split_whitespace().count()) };
    win::log(&format!("{sec:.1} c аудіо → Whisper {t_stt:.2} c{} | {shown}",
                      if llm_used { format!(", LLM {t_llm:.2} c") } else { String::new() }));
    if LEARN_ON.load(Ordering::Relaxed) {
        for w in learner.observe(&raw, clean.as_deref(), &text) {
            win::log(&format!("Вивчено заміну: {w}"));
            tray::notify("Голосовий ввід: нове слово", &format!("Запам'ятав: {w}"), false);
        }
    }
    if cfg.trailing_space {
        text.push(' ');
    }
    if insert {
        inject::type_text(&text);
    }
    Some(text)
}

fn read_wav(path: &str) -> Result<Vec<f32>, String> {
    let d = std::fs::read(path).map_err(|e| e.to_string())?;
    let u16le = |i: usize| u16::from_le_bytes([d[i], d[i + 1]]) as usize;
    let u32le = |i: usize| u32::from_le_bytes([d[i], d[i + 1], d[i + 2], d[i + 3]]) as usize;
    let (mut i, mut ch, mut rate, mut bits) = (12, 1, 16_000, 16);
    while i + 8 <= d.len() {
        let (id, len) = (&d[i..i + 4], u32le(i + 4));
        let body = i + 8;
        if id == b"fmt " {
            ch = u16le(body + 2);
            rate = u32le(body + 4);
            bits = u16le(body + 14);
        } else if id == b"data" {
            if bits != 16 {
                return Err(format!("потрібен 16-біт PCM, а тут {bits}"));
            }
            let end = (body + len).min(d.len());
            let mono: Vec<f32> = d[body..end].chunks_exact(2 * ch)
                .map(|f| f.chunks_exact(2).map(|s| i16::from_le_bytes([s[0], s[1]]) as f32 / 32768.0).sum::<f32>() / ch as f32)
                .collect();
            return Ok(audio::resample_16k(&mono, rate as u32));
        }
        i = body + len + (len & 1);
    }
    Err("у WAV немає даних".into())
}

/// Перший запуск на цьому ПК: драйвер компілює GPU-шейдери (Vulkan — до ~10 с), тож проганяємо
/// модель на тиші одразу, а не змушуємо людину чекати на першій фразі. Далі шейдери в кеші драйвера.
fn warm_up(cfg: &config::Config, stt: &mut stt::Stt) {
    let marker = win::data_dir().join(format!("warmed-{}", stt::BACKEND));
    if marker.exists() || stt::BACKEND == "CPU" || !cfg.model_path.exists() {
        return;
    }
    tray::set_state(icon::BUSY);
    tray::notify("Голосовий ввід", "Перший запуск: готую відеокарту (до хвилини)…", false);
    let t = Instant::now();
    let silence = vec![0.0f32; 16_000];
    if stt.load(&cfg.model_path).is_ok() && stt.transcribe(&silence, &cfg.language, "", 1).is_ok() {
        let _ = std::fs::write(&marker, b"");
        win::log(&format!("Розігрів GPU ({}) за {:.1} c", stt::BACKEND, t.elapsed().as_secs_f32()));
        tray::notify("Голосовий ввід", &format!("Готово! Тримай {} і говори.", config::key_name(cfg.hotkey_vk)), false);
    }
    stt.unload(); // шейдери вже в кеші драйвера; модель повернеться за ~1 с при першій фразі
    tray::set_state(icon::ON);
}

fn apply(cfg: &config::Config) {
    HOTKEY.store(cfg.hotkey_vk, Ordering::Relaxed);
    ENABLED.store(cfg.enabled, Ordering::Relaxed);
    LLM_ON.store(cfg.llm_cleanup, Ordering::Relaxed);
    LEARN_ON.store(cfg.learning, Ordering::Relaxed);
}

fn main() {
    win::attach_console();
    win::dpi_aware();
    whisper_rs::install_logging_hooks(); // службові логи whisper.cpp → крейт log (без логера — тиша)
    let mut cfg = config::Config::load();
    apply(&cfg);
    let args: Vec<String> = std::env::args().collect();

    if args.get(1).map(String::as_str) == Some("test") {
        if let Some(lang) = args.get(3) {
            cfg.language = lang.clone(); // test a.wav en
            cfg.initial_prompt.clear();
        }
        let mut stt = stt::Stt::new();
        let mut learner = learn::Learner::load();
        LEARN_ON.store(false, Ordering::Relaxed); // тестові файли не навчають словник
        match read_wav(args.get(2).map(String::as_str).unwrap_or("")) {
            Ok(a) => {
                process(&cfg, &mut stt, &mut learner, &a, false);
            }
            Err(e) => win::log(&format!("WAV: {e}")),
        }
        return;
    }

    if !win::single_instance() {
        win::log("voice-input уже запущений — виходжу");
        return;
    }
    win::fix_autostart_path();
    let (tx, rx) = mpsc::channel();
    let _ = TX.set(tx);
    tray::spawn(Some(hook));
    win::log(&format!("Голосовий ввід запущено ({}): тримай {} і говори", stt::BACKEND, config::key_name(cfg.hotkey_vk)));
    if !cfg.model_path.exists() {
        model_error(&format!("Не знайдено файл моделі {}", cfg.model_path.display()));
    }

    let mut stt = stt::Stt::new();
    let mut learner = learn::Learner::load();
    let (r, t) = learner.stats();
    win::log(&format!("Словник: вивчених замін {r}, термінів у підказці {t}"));
    warm_up(&cfg, &mut stt);
    let mut rec: Option<(audio::Recorder, Instant)> = None;
    let mut confirmed = false; // утримання довше min_hold — це диктування
    loop {
        let min_hold = Duration::from_millis(cfg.min_hold_ms);
        let timeout = match &rec {
            Some((_, t0)) if !confirmed => min_hold.saturating_sub(t0.elapsed()),
            _ => Duration::from_secs(30),
        };
        match rx.recv_timeout(timeout) {
            Ok(Ev::Down) => {
                if cfg.disable_in_fullscreen && win::foreground_fullscreen() {
                    continue; // гра або відео на весь екран
                }
                match audio::Recorder::start(cfg.max_record_sec) {
                    Ok(r) => {
                        rec = Some((r, Instant::now()));
                        confirmed = false;
                    }
                    Err(e) => {
                        win::log(&format!("Мікрофон: {e}"));
                        tray::notify("Голосовий ввід: мікрофон", &e, true);
                    }
                }
            }
            Ok(Ev::Cancel) => {
                if rec.take().is_some() && confirmed {
                    tray::set_state(icon::ON);
                }
            }
            Ok(Ev::Up) => {
                if let Some((r, t0)) = rec.take() {
                    let audio = r.finish();
                    if t0.elapsed() >= min_hold {
                        tray::set_state(icon::BUSY);
                        if process(&cfg, &mut stt, &mut learner, &audio, true).is_none() && cfg.beep {
                            win::beep(330, 120);
                        }
                    }
                    tray::set_state(icon::ON);
                }
            }
            Ok(Ev::Reload) => {
                let old_model = cfg.model_path.clone();
                cfg = config::Config::load();
                apply(&cfg);
                learner = learn::Learner::load(); // ручні правки learned.json
                if cfg.model_path != old_model {
                    stt.unload();
                }
                tray::set_state(icon::ON);
                win::log("Налаштування перечитано");
                tray::notify("Голосовий ввід", "Налаштування перечитано", false);
            }
            Err(RecvTimeoutError::Timeout) => {
                if rec.is_some() && !confirmed {
                    confirmed = true;
                    tray::set_state(icon::REC);
                    if cfg.beep {
                        win::beep(880, 60);
                    }
                    if !stt.loaded() {
                        // вантажимо модель, поки людина говорить (запис іде в окремому потоці)
                        if let Err(e) = stt.load(&cfg.model_path) {
                            model_error(&e);
                        }
                    }
                } else if cfg.idle_unload_min > 0 && stt.loaded()
                    && stt.last_used.elapsed() > Duration::from_secs(cfg.idle_unload_min * 60)
                {
                    stt.unload();
                }
            }
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
}
