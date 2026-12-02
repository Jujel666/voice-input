//! Введення тексту в активне поле: SendInput з KEYEVENTF_UNICODE (буфер обміну не чіпаємо).
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE,
};

fn key(scan: u16, up: bool) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: 0,
                wScan: scan,
                dwFlags: KEYEVENTF_UNICODE | if up { KEYEVENTF_KEYUP } else { 0 },
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

/// Прибирає керівні символи: `\r`/`\n`, набрані в терміналі, спрацюють як Enter і запустять недиктовану
/// команду (LLM-очищення може вставити перенос). Табуляція, нульові й інші невидимі — теж на пробіл.
pub fn sanitize(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        let bad = c.is_control()
            || matches!(c, '\u{2028}' | '\u{2029}' | '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}');
        if bad {
            if !out.ends_with(' ') && !out.is_empty() {
                out.push(' ');
            }
        } else {
            out.push(c);
        }
    }
    out.trim_end().to_string()
}

pub fn type_text(text: &str) {
    let text = sanitize(text);
    let mut inputs = Vec::with_capacity(text.len() * 2);
    for u in text.encode_utf16() {
        inputs.push(key(u, false));
        inputs.push(key(u, true));
    }
    // порціями: деякі програми гублять символи при дуже довгій черзі
    for chunk in inputs.chunks(200) {
        unsafe { SendInput(chunk.len() as u32, chunk.as_ptr(), std::mem::size_of::<INPUT>() as i32) };
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

#[cfg(test)]
mod tests {
    use super::sanitize;

    #[test]
    fn no_enter_or_controls_survive() {
        assert_eq!(sanitize("dir\r\nRemove-Item x"), "dir Remove-Item x");
        assert_eq!(sanitize("a\nb\tc\u{0}d\u{1b}[2Je"), "a b c d [2Je");
        assert_eq!(sanitize("line\u{2028}two\u{0085}three"), "line two three");
        assert_eq!(sanitize("txt\u{202E}exe.\u{200B}"), "txt exe.");
        assert_eq!(sanitize("Привіт, GitHub!\n"), "Привіт, GitHub!");
        for s in ["\r", "\n\n\n", "x\r", "\u{7f}"] {
            assert!(!sanitize(s).chars().any(|c| c.is_control()), "{s:?}");
        }
    }
}
