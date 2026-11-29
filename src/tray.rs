//! Іконка в області сповіщень: лівий клік — увімкнути/вимкнути, правий — меню.
//! Окремий UI-потік: прихована вікно-ціль для повідомлень трея + хук клавіатури + цикл повідомлень.
use crate::{config, icon, win, Ev, ENABLED, HELD, LEARN_ON, LLM_ON, TX};
use std::sync::atomic::{AtomicIsize, AtomicU8, Ordering};
use std::sync::OnceLock;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    CreateBitmap, CreateDIBSection, DeleteObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Shell::{
    ShellExecuteW, Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_INFO, NIIF_WARNING, NIM_ADD,
    NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const WM_TRAY: u32 = WM_APP + 1;
const WM_STATE: u32 = WM_APP + 2;

static HWND_TRAY: AtomicIsize = AtomicIsize::new(0);
static STATE: AtomicU8 = AtomicU8::new(icon::ON);
static TASKBAR_CREATED: OnceLock<u32> = OnceLock::new();
static ICONS: OnceLock<[isize; 4]> = OnceLock::new();

fn w(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

fn copy_to(dst: &mut [u16], s: &str) {
    let src: Vec<u16> = s.encode_utf16().take(dst.len() - 1).collect();
    dst[..src.len()].copy_from_slice(&src);
    dst[src.len()] = 0;
}

fn hwnd() -> HWND {
    HWND_TRAY.load(Ordering::Relaxed) as HWND
}

/// HICON з RGBA-картинки.
fn make_icon(n: u32, state: u8) -> isize {
    let rgba = icon::draw(n, state);
    unsafe {
        let mut bi: BITMAPINFO = std::mem::zeroed();
        bi.bmiHeader = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: n as i32,
            biHeight: -(n as i32), // зверху вниз
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..std::mem::zeroed()
        };
        let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
        let color = CreateDIBSection(std::ptr::null_mut(), &bi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
        let dst = std::slice::from_raw_parts_mut(bits as *mut u8, rgba.len());
        for (d, s) in dst.chunks_exact_mut(4).zip(rgba.chunks_exact(4)) {
            d.copy_from_slice(&[s[2], s[1], s[0], s[3]]);
        }
        let mask = CreateBitmap(n as i32, n as i32, 1, 1, std::ptr::null());
        let info = ICONINFO { fIcon: 1, xHotspot: 0, yHotspot: 0, hbmMask: mask, hbmColor: color };
        let h = CreateIconIndirect(&info);
        DeleteObject(color);
        DeleteObject(mask);
        h as isize
    }
}

fn tooltip() -> String {
    if !ENABLED.load(Ordering::Relaxed) {
        return "Голосовий ввід — вимкнено".into();
    }
    match STATE.load(Ordering::Relaxed) {
        icon::REC => "Голосовий ввід — запис…".into(),
        icon::BUSY => "Голосовий ввід — розпізнавання…".into(),
        _ => format!("Голосовий ввід — тримай {}", config::key_name(crate::HOTKEY.load(Ordering::Relaxed))),
    }
}

fn nid() -> NOTIFYICONDATAW {
    let mut d: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
    d.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
    d.hWnd = hwnd();
    d.uID = 1;
    d
}

fn update_icon(msg: u32) {
    let st = if ENABLED.load(Ordering::Relaxed) { STATE.load(Ordering::Relaxed) } else { icon::OFF };
    let mut d = nid();
    d.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    d.uCallbackMessage = WM_TRAY;
    d.hIcon = ICONS.get().map_or(0, |i| i[st as usize]) as HICON;
    copy_to(&mut d.szTip, &tooltip());
    unsafe { Shell_NotifyIconW(msg, &d) };
}

/// Стан для іконки (викликається з робочого потоку).
pub fn set_state(s: u8) {
    STATE.store(s, Ordering::Relaxed);
    unsafe { PostMessageW(hwnd(), WM_STATE, 0, 0) };
}

/// Спливаюче сповіщення біля трея (можна з будь-якого потоку).
pub fn notify(title: &str, text: &str, warn: bool) {
    let mut d = nid();
    d.uFlags = NIF_INFO;
    copy_to(&mut d.szInfoTitle, title);
    copy_to(&mut d.szInfo, text);
    d.dwInfoFlags = if warn { NIIF_WARNING } else { NIIF_INFO };
    unsafe { Shell_NotifyIconW(NIM_MODIFY, &d) };
}

fn send(e: Ev) {
    if let Some(tx) = TX.get() {
        let _ = tx.send(e);
    }
}

fn open(path: &std::path::Path, with_notepad: bool) {
    let p = w(&path.display().to_string());
    unsafe {
        if with_notepad {
            ShellExecuteW(std::ptr::null_mut(), w("open").as_ptr(), w("notepad.exe").as_ptr(), p.as_ptr(),
                          std::ptr::null(), SW_SHOWNORMAL);
        } else {
            ShellExecuteW(std::ptr::null_mut(), w("open").as_ptr(), p.as_ptr(), std::ptr::null(), std::ptr::null(),
                          SW_SHOWNORMAL);
        }
    }
}

fn toggle_enabled() {
    let on = !ENABLED.load(Ordering::Relaxed);
    ENABLED.store(on, Ordering::Relaxed);
    if !on && HELD.load(Ordering::Relaxed) {
        send(Ev::Cancel); // вимкнули посеред запису
    }
    config::save_key("enabled", serde_json::json!(on));
    win::log(if on { "Увімкнено (трей)" } else { "Вимкнено (трей)" });
    update_icon(NIM_MODIFY);
}

fn show_menu() {
    const C_ENABLE: usize = 1;
    const C_LLM: usize = 2;
    const C_AUTO: usize = 3;
    const C_SETTINGS: usize = 4;
    const C_LOG: usize = 5;
    const C_RELOAD: usize = 6;
    const C_EXIT: usize = 7;
    const C_LEARN: usize = 8;
    const C_WORDS: usize = 9;
    unsafe {
        let m = CreatePopupMenu();
        let chk = |b: bool| if b { MF_CHECKED } else { MF_UNCHECKED };
        let key = config::key_name(crate::HOTKEY.load(Ordering::Relaxed));
        AppendMenuW(m, MF_STRING | MF_GRAYED, 0, w(&format!("Голосовий ввід · тримай {key}")).as_ptr());
        AppendMenuW(m, MF_SEPARATOR, 0, std::ptr::null());
        AppendMenuW(m, MF_STRING | chk(ENABLED.load(Ordering::Relaxed)), C_ENABLE, w("Увімкнено").as_ptr());
        AppendMenuW(m, MF_STRING | chk(LLM_ON.load(Ordering::Relaxed)), C_LLM,
                    w("Чистка тексту через Qwen (якщо завантажена)").as_ptr());
        AppendMenuW(m, MF_STRING | chk(LEARN_ON.load(Ordering::Relaxed)), C_LEARN, w("Навчатися новим словам").as_ptr());
        AppendMenuW(m, MF_STRING | chk(win::autostart_enabled()), C_AUTO, w("Запускати з Windows").as_ptr());
        AppendMenuW(m, MF_SEPARATOR, 0, std::ptr::null());
        AppendMenuW(m, MF_STRING, C_SETTINGS, w("Налаштування…").as_ptr());
        AppendMenuW(m, MF_STRING, C_WORDS, w("Вивчені слова…").as_ptr());
        AppendMenuW(m, MF_STRING, C_RELOAD, w("Перечитати налаштування").as_ptr());
        AppendMenuW(m, MF_STRING, C_LOG, w("Журнал").as_ptr());
        AppendMenuW(m, MF_SEPARATOR, 0, std::ptr::null());
        AppendMenuW(m, MF_STRING, C_EXIT, w("Вийти").as_ptr());

        let mut pt = POINT { x: 0, y: 0 };
        GetCursorPos(&mut pt);
        SetForegroundWindow(hwnd()); // інакше меню не закривається кліком повз нього
        let cmd = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY, pt.x, pt.y, 0, hwnd(),
                                 std::ptr::null()) as usize;
        PostMessageW(hwnd(), WM_NULL, 0, 0);
        DestroyMenu(m);
        match cmd {
            C_ENABLE => toggle_enabled(),
            C_LLM => {
                let on = !LLM_ON.load(Ordering::Relaxed);
                LLM_ON.store(on, Ordering::Relaxed);
                config::save_key("llm_cleanup", serde_json::json!(on));
            }
            C_AUTO => {
                let on = !win::autostart_enabled();
                win::set_autostart(on);
                win::log(if on { "Автозапуск увімкнено" } else { "Автозапуск вимкнено" });
            }
            C_LEARN => {
                let on = !LEARN_ON.load(Ordering::Relaxed);
                LEARN_ON.store(on, Ordering::Relaxed);
                config::save_key("learning", serde_json::json!(on));
            }
            C_WORDS => {
                let p = win::data_dir().join("learned.json");
                if !p.exists() {
                    crate::learn::Learner::load().save(); // створити порожній файл з поясненням
                }
                open(&p, true);
            }
            C_SETTINGS => open(&config::path(), true),
            C_LOG => open(&win::log_path(), true),
            C_RELOAD => send(Ev::Reload),
            C_EXIT => {
                win::log("Вихід (трей)");
                Shell_NotifyIconW(NIM_DELETE, &nid());
                std::process::exit(0);
            }
            _ => {}
        }
    }
}

unsafe extern "system" fn wndproc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_TRAY => {
            match lp as u32 {
                WM_LBUTTONUP => toggle_enabled(),
                WM_RBUTTONUP => show_menu(),
                _ => {}
            }
            0
        }
        WM_STATE => {
            update_icon(NIM_MODIFY);
            0
        }
        m if Some(&m) == TASKBAR_CREATED.get() => {
            update_icon(NIM_ADD); // Провідник перезапустився — іконку треба додати знову
            0
        }
        _ => unsafe { DefWindowProcW(h, msg, wp, lp) },
    }
}

/// Запускає UI-потік (вікно трея + хук клавіатури + цикл повідомлень).
pub fn spawn(hook: HOOKPROC) {
    let (ready_tx, ready_rx) = std::sync::mpsc::channel::<()>();
    std::thread::spawn(move || unsafe {
        let n = GetSystemMetrics(SM_CXSMICON).max(16) as u32;
        let _ = ICONS.set([icon::ON, icon::OFF, icon::REC, icon::BUSY].map(|s| make_icon(n, s)));
        let _ = TASKBAR_CREATED.set(RegisterWindowMessageW(w("TaskbarCreated").as_ptr()));

        let inst = GetModuleHandleW(std::ptr::null());
        let class = w("VoiceInputTray");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: inst,
            lpszClassName: class.as_ptr(),
            ..std::mem::zeroed()
        };
        RegisterClassW(&wc);
        let h = CreateWindowExW(0, class.as_ptr(), w("Voice Input").as_ptr(), WS_OVERLAPPED, 0, 0, 0, 0,
                                std::ptr::null_mut(), std::ptr::null_mut(), inst, std::ptr::null());
        HWND_TRAY.store(h as isize, Ordering::Relaxed);
        update_icon(NIM_ADD);
        let _ = ready_tx.send(()); // далі робочий потік може слати стани й сповіщення

        if SetWindowsHookExW(WH_KEYBOARD_LL, hook, inst, 0).is_null() {
            win::log("Не вдалося встановити хук клавіатури");
            notify("Голосовий ввід", "Не вдалося встановити хук клавіатури", true);
        }
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    });
    let _ = ready_rx.recv_timeout(std::time::Duration::from_secs(5));
}
