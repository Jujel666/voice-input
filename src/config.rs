//! Налаштування: voice-input.json у папці даних (створюється з типовими значеннями, нові ключі дописуються).
use serde_json::{json, Map, Value};
use std::path::PathBuf;

pub struct Config {
    pub enabled: bool,
    pub model_path: PathBuf,
    pub language: String,
    pub initial_prompt: String,
    pub beam_size: i32,
    pub replacements: Vec<(String, String)>,
    pub hotkey_vk: u32,
    pub min_hold_ms: u64,
    pub max_record_sec: u64,
    pub idle_unload_min: u64,
    pub trailing_space: bool,
    pub beep: bool,
    pub disable_in_fullscreen: bool,
    pub llm_cleanup: bool,
    pub llm_min_words: usize,
    pub lm_base_url: String,
    pub lm_model: String,
    pub lm_token_env: String,
    pub learning: bool,
    pub log_text: bool,
}

pub const MODEL_FILE: &str = "ggml-large-v3-turbo-q5_0.bin";

// без переліків через кому: Whisper копіює стиль промпта і починає ставити зайві коми
pub const PROMPT: &str = "Привіт! Зараз я диктую текст українською мовою. В цілому все гаразд, тож можна продовжувати.";

fn defaults() -> Value {
    json!({
        "enabled": true,
        "model_path": format!("models\\{MODEL_FILE}"),
        "model_note": "відносний шлях рахується від папки програми",
        "language": "uk",
        "initial_prompt": PROMPT,
        "beam_size": 5,
        "english_terms": ["Whisper", "Rust", "Python", "GitHub", "Discord", "Telegram", "Steam", "Chrome",
                          "YouTube", "Windows", "Google", "Ctrl", "GPU", "CPU", "API", "email"],
        "replacements": {
            "віспер": "Whisper", "контрол": "Ctrl", "правий контрол": "правий Ctrl",
            "телеграм": "Telegram", "дискорд": "Discord", "гітхаб": "GitHub", "стім": "Steam",
            "хром": "Chrome", "ютуб": "YouTube", "пайтон": "Python", "гугл": "Google",
            "в целому": "в цілому", "целому": "цілому", "сейчас": "зараз"
        },
        "hotkey_vk": 163,
        "hotkey_note": "163 = правий Ctrl, 165 = правий Alt, 20 = CapsLock, 124 = F13",
        "min_hold_ms": 300,
        "max_record_sec": 120,
        "idle_unload_min": 15,
        "trailing_space": true,
        "beep": true,
        "disable_in_fullscreen": true,
        "llm_cleanup": true,
        "llm_min_words": 3,
        "lm_base_url": "http://127.0.0.1:1234",
        "lm_model": "auto",
        "lm_note": "OpenAI-сумісний сервер (LM Studio). auto = будь-яка вже завантажена модель",
        "lm_token_env": "LM_API_TOKEN",
        "learning": true,
        "learning_note": "вивчені заміни й терміни — у learned.json поруч",
        "log_text": false,
        "log_text_note": "true = писати в журнал повний продиктований текст (типово лише час і кількість слів)"
    })
}

pub fn path() -> PathBuf {
    crate::win::data_dir().join("voice-input.json")
}

fn read_user() -> Option<Map<String, Value>> {
    let t = std::fs::read_to_string(path()).ok()?;
    match serde_json::from_str(t.trim_start_matches('\u{feff}')).ok()? {
        Value::Object(m) => Some(m),
        _ => None,
    }
}

fn write(m: &Map<String, Value>) {
    let _ = std::fs::write(path(), serde_json::to_string_pretty(m).unwrap_or_default());
}

/// Змінити один ключ у файлі (решта налаштувань і ручні правки лишаються).
pub fn save_key(key: &str, val: Value) {
    let mut m = read_user().unwrap_or_default();
    m.insert(key.into(), val);
    write(&m);
}

pub fn key_name(vk: u32) -> String {
    match vk {
        0xA3 => "правий Ctrl".into(),
        0xA2 => "лівий Ctrl".into(),
        0xA5 => "правий Alt".into(),
        0x14 => "CapsLock".into(),
        0x7C..=0x87 => format!("F{}", vk - 0x7C + 13),
        0x70..=0x7B => format!("F{}", vk - 0x70 + 1),
        _ => format!("клавішу {vk}"),
    }
}

/// Відносний шлях — від папки програми; якщо там немає, шукаємо в папці даних.
fn resolve_model(p: &str) -> PathBuf {
    let p = PathBuf::from(p);
    if p.is_absolute() {
        return p;
    }
    let in_exe = crate::win::exe_dir().join(&p);
    if in_exe.exists() { in_exe } else { crate::win::data_dir().join(&p) }
}

impl Config {
    pub fn load() -> Self {
        let mut v = defaults();
        let user = read_user();
        let missing = user.as_ref().is_none_or(|u| v.as_object().unwrap().keys().any(|k| !u.contains_key(k)));
        if let Some(u) = &user {
            for (k, val) in u {
                v[k] = val.clone();
            }
        }
        if missing {
            write(v.as_object().unwrap()); // дописати нові ключі, не чіпаючи змінених
        }
        let s = |k: &str| v[k].as_str().unwrap_or_default().to_string();
        let u = |k: &str| v[k].as_u64().unwrap_or(0);
        let b = |k: &str| v[k].as_bool().unwrap_or(false);
        Config {
            enabled: b("enabled"),
            model_path: resolve_model(&s("model_path")),
            language: s("language"),
            // англійські терміни в промпті → Whisper пише їх латиницею, як у прикладі (без ком — див. PROMPT)
            initial_prompt: {
                let terms: Vec<&str> = v["english_terms"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
                let p = s("initial_prompt");
                if terms.is_empty() { p } else { format!("{} {p}", terms.join(" ")) }
            },
            beam_size: v["beam_size"].as_i64().unwrap_or(5) as i32,
            // довші ключі першими, щоб «правий контрол» спрацював раніше за «контрол»
            replacements: {
                let mut r: Vec<(String, String)> = v["replacements"].as_object().into_iter().flatten()
                    .filter_map(|(k, val)| Some((k.clone(), val.as_str()?.to_string()))).collect();
                r.sort_by_key(|(k, _)| std::cmp::Reverse(k.chars().count()));
                r
            },
            hotkey_vk: u("hotkey_vk") as u32,
            min_hold_ms: u("min_hold_ms"),
            max_record_sec: u("max_record_sec").max(5),
            idle_unload_min: u("idle_unload_min"),
            trailing_space: b("trailing_space"),
            beep: b("beep"),
            disable_in_fullscreen: b("disable_in_fullscreen"),
            llm_cleanup: b("llm_cleanup"),
            llm_min_words: u("llm_min_words") as usize,
            lm_base_url: s("lm_base_url").trim_end_matches('/').to_string(),
            lm_model: s("lm_model"),
            lm_token_env: s("lm_token_env"),
            learning: b("learning"),
            log_text: b("log_text"),
        }
    }
}
