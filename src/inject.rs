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

pub fn type_text(text: &str) {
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
