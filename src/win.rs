//! Дрібниці Windows: шляхи, лог, одна копія, автозапуск, повноекранний режим, звук, змінні середовища.
use std::fs::OpenOptions;
use std::io::Write;
use std::path::PathBuf;

pub fn exe_dir() -> PathBuf {
    std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.to_path_buf())).unwrap_or_default()
}

/// Папка налаштувань і журналу. Портативний режим: voice-input.json поруч з exe → там і лишаємось;
/// інакше (встановлена версія) — %APPDATA%\VoiceInput, бо в папку програми писати не можна.
pub fn data_dir() -> PathBuf {
    static D: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    D.get_or_init(|| {
        let exe = exe_dir();
        if exe.join("voice-input.json").exists() || exe.join("portable").exists() {
            return exe;
        }
        let d = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or(exe).join("VoiceInput");
        let _ = std::fs::create_dir_all(&d);
        d
    }).clone()
}

pub fn log_path() -> PathBuf {
    data_dir().join("voice-input.log")
}

/// Чіткі іконки трея на моніторах із масштабуванням.
pub fn dpi_aware() {
    use windows_sys::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
    unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
}

// ---------------------------------------------------------------- автозапуск (HKCU\...\Run)
const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const RUN_NAME: &str = "VoiceInput";

fn wz(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

fn run_value() -> Option<String> {
    use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_SZ};
    let mut buf = vec![0u16; 1024];
    let mut size = (buf.len() * 2) as u32;
    let rc = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, wz(RUN_KEY).as_ptr(), wz(RUN_NAME).as_ptr(), RRF_RT_REG_SZ,
                     std::ptr::null_mut(), buf.as_mut_ptr().cast(), &mut size)
    };
    (rc == 0).then(|| String::from_utf16_lossy(&buf[..(size as usize / 2).saturating_sub(1)]))
}

fn exe_cmd() -> String {
    format!("\"{}\"", std::env::current_exe().unwrap_or_default().display())
}

pub fn autostart_enabled() -> bool {
    run_value().is_some()
}

pub fn set_autostart(on: bool) {
    use windows_sys::Win32::System::Registry::{RegDeleteKeyValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ};
    unsafe {
        if on {
            let data = wz(&exe_cmd());
            RegSetKeyValueW(HKEY_CURRENT_USER, wz(RUN_KEY).as_ptr(), wz(RUN_NAME).as_ptr(), REG_SZ,
                            data.as_ptr().cast(), (data.len() * 2) as u32);
        } else {
            RegDeleteKeyValueW(HKEY_CURRENT_USER, wz(RUN_KEY).as_ptr(), wz(RUN_NAME).as_ptr());
        }
    }
}

/// Exe перенесли в іншу папку — оновити шлях автозапуску.
pub fn fix_autostart_path() {
    if run_value().is_some_and(|v| !v.eq_ignore_ascii_case(&exe_cmd())) {
        set_autostart(true);
    }
}

pub fn local_time() -> String {
    use windows_sys::Win32::System::SystemInformation::GetLocalTime;
    let mut t = unsafe { std::mem::zeroed() };
    unsafe { GetLocalTime(&mut t) };
    format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond)
}

pub fn log(msg: &str) {
    let line = format!("{} {}\n", local_time(), msg);
    print!("{line}");
    let path = log_path();
    if std::fs::metadata(&path).map(|m| m.len() > 1_000_000).unwrap_or(false) {
        let _ = std::fs::rename(&path, data_dir().join("voice-input.log.1"));
    }
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(path) {
        let _ = f.write_all(line.as_bytes());
    }
}

pub fn attach_console() {
    use windows_sys::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};
    unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
}

pub fn single_instance() -> bool {
    use windows_sys::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
    use windows_sys::Win32::System::Threading::CreateMutexW;
    let name: Vec<u16> = "Local\\VoiceInput-rs\0".encode_utf16().collect();
    unsafe {
        let h = CreateMutexW(std::ptr::null(), 0, name.as_ptr());
        !h.is_null() && GetLastError() != ERROR_ALREADY_EXISTS
    }
}

/// Активне вікно займає весь монітор (гра, відео на весь екран) і це не робочий стіл.
pub fn foreground_fullscreen() -> bool {
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetClassNameW, GetForegroundWindow, GetShellWindow, GetWindowRect};
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_null() || hwnd == GetShellWindow() {
            return false;
        }
        let mut cls = [0u16; 64];
        let n = GetClassNameW(hwnd, cls.as_mut_ptr(), 64) as usize;
        let cls = String::from_utf16_lossy(&cls[..n]);
        if cls == "WorkerW" || cls == "Progman" {
            return false;
        }
        let mut r: RECT = std::mem::zeroed();
        if GetWindowRect(hwnd, &mut r) == 0 {
            return false;
        }
        let mon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let mut mi: MONITORINFO = std::mem::zeroed();
        mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(mon, &mut mi) == 0 {
            return false;
        }
        let m = mi.rcMonitor;
        r.left <= m.left && r.top <= m.top && r.right >= m.right && r.bottom >= m.bottom
    }
}

/// Короткий сигнал у фоні (не блокує потік).
pub fn beep(freq: u32, ms: u32) {
    std::thread::spawn(move || unsafe {
        windows_sys::Win32::System::Diagnostics::Debug::Beep(freq, ms);
    });
}

/// Змінна середовища або HKCU\Environment (якщо процес стартував до того, як її задали).
pub fn user_env(name: &str) -> String {
    if let Ok(v) = std::env::var(name) {
        if !v.is_empty() {
            return v;
        }
    }
    use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_SZ};
    let key: Vec<u16> = "Environment\0".encode_utf16().collect();
    let val: Vec<u16> = format!("{name}\0").encode_utf16().collect();
    let mut buf = vec![0u16; 2048];
    let mut size = (buf.len() * 2) as u32;
    let rc = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), val.as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(),
                     buf.as_mut_ptr().cast(), &mut size)
    };
    if rc != 0 {
        return String::new();
    }
    String::from_utf16_lossy(&buf[..(size as usize / 2).saturating_sub(1)])
}
