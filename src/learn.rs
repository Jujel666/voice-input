//! Адаптивний словник (%APPDATA%\VoiceInput\learned.json).
//!
//! 1. Виправлення від LLM: якщо Qwen кілька разів однаково виправляє слово Whisper («батлнет» →
//!    «Battle.net»), заміна стає постійною — і працює навіть коли LLM вивантажена.
//! 2. Рідкісні слова (латиниця, цифри, власні назви посеред речення) набирають «вагу» з забуванням;
//!    найважчі йдуть у підказку Whisper, щоб він писав їх так само.
//! Звичайні слова не відстежуються: Whisper їх і так знає, а підрахунок лише закріплював би помилки.
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

const PROMOTE_AFTER: u32 = 3; // однакових виправлень до постійної заміни
const TERM_MIN_SCORE: f64 = 3.0; // вага слова для підказки
const HALF_LIFE_DAYS: f64 = 30.0; // за місяць без вживання вага падає вдвічі
const MAX_PROMPT_TERMS: usize = 30; // підказка Whisper обмежена ~200 токенами
const MAX_TRACKED: usize = 2000;

pub struct Learner {
    path: PathBuf,
    replacements: Vec<(String, String)>,
    corrections: HashMap<String, u32>, // "з → на" → скільки разів
    words: HashMap<String, (f64, f64)>, // слово → (вага, коли востаннє)
    blocked: HashSet<String>,
    terms: Vec<String>, // поточні слова для підказки (кеш)
}

fn now() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64())
}

fn decayed(score: f64, last: f64, t: f64) -> f64 {
    score * 0.5f64.powf(((t - last) / 86_400.0).max(0.0) / HALF_LIFE_DAYS)
}

/// Слово без розділових знаків по краях.
fn strip(w: &str) -> &str {
    w.trim_matches(|c: char| !c.is_alphanumeric() && c != '\'' && c != '’' && c != '.' && c != '-')
        .trim_end_matches(['.', '-'])
}

fn is_cyr(s: &str) -> bool {
    s.chars().any(|c| ('\u{0400}'..='\u{04FF}').contains(&c))
}

/// Пари (сире, виправлене) з вирівнювання слів через найдовшу спільну підпослідовність.
/// Беремо лише короткі заміни (1–2 слова → 1–3 слова); вилучення («еее») і зміни регістру ігноруємо.
pub fn diff_pairs(raw: &str, clean: &str) -> Vec<(String, String)> {
    let a: Vec<&str> = raw.split_whitespace().map(strip).filter(|w| !w.is_empty()).collect();
    let b: Vec<&str> = clean.split_whitespace().map(strip).filter(|w| !w.is_empty()).collect();
    let (n, m) = (a.len(), b.len());
    if n == 0 || m == 0 || n > 300 || m > 300 {
        return vec![];
    }
    let key = |w: &str| w.to_lowercase();
    let (ka, kb): (Vec<String>, Vec<String>) = (a.iter().map(|w| key(w)).collect(), b.iter().map(|w| key(w)).collect());
    let mut dp = vec![vec![0u16; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            dp[i][j] = if ka[i] == kb[j] { dp[i + 1][j + 1] + 1 } else { dp[i + 1][j].max(dp[i][j + 1]) };
        }
    }
    let mut out = vec![];
    let (mut i, mut j, mut gi, mut gj) = (0, 0, 0, 0);
    let flush = |gi: usize, i: usize, gj: usize, j: usize, out: &mut Vec<(String, String)>| {
        let (la, lb) = (i - gi, j - gj);
        if (1..=2).contains(&la) && (1..=3).contains(&lb) {
            let from = ka[gi..i].join(" ");
            let to = b[gj..j].join(" ");
            if from != to.to_lowercase() && from.chars().count() >= 3 {
                out.push((from, to));
            }
        }
    };
    while i < n && j < m {
        if ka[i] == kb[j] {
            flush(gi, i, gj, j, &mut out);
            i += 1;
            j += 1;
            (gi, gj) = (i, j);
        } else if dp[i + 1][j] >= dp[i][j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    flush(gi, n, gj, m, &mut out);
    out
}

/// Кандидати в «рідкісні» слова: латиниця, цифри, або велика літера не на початку речення.
pub fn rare_words(text: &str) -> Vec<String> {
    let mut out = vec![];
    let mut sentence_start = true;
    for raw in text.split_whitespace() {
        let w = strip(raw);
        let ends = raw.ends_with(['.', '!', '?', '…']);
        if w.chars().count() >= 2 {
            let latin = w.chars().any(|c| c.is_ascii_alphabetic()) && !is_cyr(w);
            let digits = w.chars().any(|c| c.is_ascii_digit()) && w.chars().any(char::is_alphabetic);
            let proper = !sentence_start && w.chars().next().is_some_and(char::is_uppercase) && is_cyr(w);
            if latin || digits || proper {
                out.push(w.to_string());
            }
        }
        sentence_start = ends;
    }
    out
}

impl Learner {
    pub fn load() -> Self {
        let path = crate::win::data_dir().join("learned.json");
        let v: Value = std::fs::read_to_string(&path).ok()
            .and_then(|t| serde_json::from_str(t.trim_start_matches('\u{feff}')).ok())
            .unwrap_or_else(|| json!({}));
        let obj = |k: &str| v[k].as_object().cloned().unwrap_or_default();
        let mut l = Learner {
            replacements: obj("replacements").into_iter()
                .filter_map(|(k, x)| Some((k.to_lowercase(), x.as_str()?.to_string()))).collect(),
            corrections: obj("_corrections").into_iter()
                .filter_map(|(k, x)| Some((k, x.as_u64()? as u32))).collect(),
            words: obj("_words").into_iter()
                .filter_map(|(k, x)| Some((k, (x[0].as_f64()?, x[1].as_f64()?)))).collect(),
            blocked: v["blocked"].as_array().into_iter().flatten()
                .filter_map(|x| x.as_str().map(str::to_lowercase)).collect(),
            terms: vec![],
            path,
        };
        l.replacements.sort_by_key(|(k, _)| std::cmp::Reverse(k.chars().count()));
        l.refresh_terms();
        l
    }

    fn refresh_terms(&mut self) {
        let t = now();
        let mut v: Vec<(&String, f64)> = self.words.iter()
            .filter(|(w, _)| !self.blocked.contains(&w.to_lowercase()))
            .map(|(w, &(s, last))| (w, decayed(s, last, t)))
            .filter(|&(_, s)| s >= TERM_MIN_SCORE)
            .collect();
        v.sort_by(|a, b| b.1.total_cmp(&a.1));
        self.terms = v.into_iter().take(MAX_PROMPT_TERMS).map(|(w, _)| w.clone()).collect();
    }

    pub fn replacements(&self) -> &[(String, String)] {
        &self.replacements
    }

    /// Підказка Whisper: вивчені терміни, яких ще немає в базовій підказці.
    pub fn prompt(&self, base: &str) -> String {
        let extra: Vec<&str> = self.terms.iter().map(String::as_str).filter(|t| !base.contains(t)).collect();
        if extra.is_empty() { base.to_string() } else { format!("{} {base}", extra.join(" ")) }
    }

    /// Спостереження за однією фразою. Повертає щойно вивчені заміни (для сповіщення).
    pub fn observe(&mut self, raw: &str, clean: Option<&str>, final_text: &str) -> Vec<String> {
        let t = now();
        let mut learned = vec![];
        if let Some(clean) = clean {
            for (from, to) in diff_pairs(raw, clean) {
                if self.blocked.contains(&from) || self.replacements.iter().any(|(k, _)| *k == from) {
                    continue;
                }
                let c = self.corrections.entry(format!("{from} → {to}")).or_insert(0);
                *c += 1;
                if *c >= PROMOTE_AFTER {
                    learned.push(format!("{from} → {to}"));
                    self.replacements.push((from, to));
                }
            }
            if !learned.is_empty() {
                self.replacements.sort_by_key(|(k, _)| std::cmp::Reverse(k.chars().count()));
                // лічильники вже вивчених слів більше не потрібні
                let done: HashSet<String> = self.replacements.iter().map(|(k, _)| k.clone()).collect();
                self.corrections.retain(|k, _| !done.contains(k.split(" → ").next().unwrap_or("")));
            }
        }
        for w in rare_words(final_text) {
            let e = self.words.entry(w).or_insert((0.0, t));
            *e = (decayed(e.0, e.1, t) + 1.0, t);
        }
        if self.words.len() > MAX_TRACKED {
            // прибрати найлегші, щоб файл не ріс безмежно
            let mut v: Vec<(String, f64)> = self.words.iter().map(|(k, &(s, l))| (k.clone(), decayed(s, l, t))).collect();
            v.sort_by(|a, b| a.1.total_cmp(&b.1));
            for (k, _) in v.into_iter().take(self.words.len() - MAX_TRACKED) {
                self.words.remove(&k);
            }
        }
        self.refresh_terms();
        self.save();
        learned
    }

    pub fn save(&self) {
        let reps: Map<String, Value> = self.replacements.iter().map(|(k, v)| (k.clone(), json!(v))).collect();
        let mut words: Vec<(&String, &(f64, f64))> = self.words.iter().collect();
        words.sort_by(|a, b| b.1 .0.total_cmp(&a.1 .0));
        let words: Map<String, Value> = words.into_iter()
            .map(|(k, &(s, l))| (k.clone(), json!([(s * 100.0).round() / 100.0, l.round()]))).collect();
        let v = json!({
            "_note": "replacements — вивчені заміни (можна правити й видаляти). Щоб слово більше не вивчалось, \
                      додай його в blocked. terms — слова, які зараз підказуються Whisper. Після правок: \
                      меню трея → «Перечитати налаштування».",
            "replacements": reps,
            "blocked": self.blocked.iter().collect::<Vec<_>>(),
            "terms": self.terms,
            "_corrections": self.corrections,
            "_words": words,
        });
        let tmp = self.path.with_extension("json.tmp");
        if std::fs::write(&tmp, serde_json::to_string_pretty(&v).unwrap_or_default()).is_ok() {
            let _ = std::fs::rename(&tmp, &self.path);
        }
    }

    pub fn stats(&self) -> (usize, usize) {
        (self.replacements.len(), self.terms.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pairs_from_llm_fix() {
        let p = diff_pairs("Відкрий батлнет і продовжи завантаження гри варкрафт.",
                           "Відкрий Battle.net і продовжи завантаження гри Warcraft.");
        assert_eq!(p, vec![("батлнет".into(), "Battle.net".into()), ("варкрафт".into(), "Warcraft".into())]);
    }

    #[test]
    fn ignores_fillers_and_case() {
        assert!(diff_pairs("ну еее треба це зробити", "Треба це зробити.").is_empty());
        assert!(diff_pairs("привіт світ", "Привіт, світ!").is_empty());
    }

    #[test]
    fn rare() {
        let r = rare_words("Привіт. Відкрий Discord і напиши Олегу про RTX 4070 та Rust.");
        assert_eq!(r, vec!["Discord", "Олегу", "RTX", "Rust"]);
    }

    #[test]
    fn decay_halves() {
        assert!((decayed(4.0, 0.0, 30.0 * 86_400.0) - 2.0).abs() < 1e-9);
    }
}
