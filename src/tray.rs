//! آیکون‌های کنار ساعت (v2rayN و بقیه).
//!
//! برنامه‌ها آیکونشان را با پیام به پنجره‌ای از کلاس `Shell_TrayWnd` می‌فرستند. Dock پنجره‌ای
//! با همین نام بالاتر از پنجره‌ی Explorer می‌سازد، پیام‌ها را می‌خواند و عیناً به Explorer
//! می‌فرستد؛ پس Taskbar خود ویندوز هم سالم می‌ماند.
use eframe::egui::{self, ColorImage};
use std::sync::{Arc, Mutex};

#[derive(Clone)]
pub struct TrayIcon {
    pub id: Id,
    pub window: u32,
    pub uid: u32,
    pub callback: u32,
    pub version: u32,
    pub tip: String,
    pub image: Option<Arc<ColorImage>>,
    pub hidden: bool,
    /// با هر تغییر تصویر عوض می‌شود
    pub serial: u64,
}

#[derive(Clone, PartialEq, Debug)]
pub enum Id {
    Guid([u8; 16]),
    Window(u32, u32),
}

#[derive(Debug, PartialEq)]
pub struct Message {
    pub action: u32,
    pub window: u32,
    pub uid: u32,
    pub flags: u32,
    pub callback: u32,
    pub icon: u32,
    pub tip: String,
    pub state: u32,
    pub state_mask: u32,
    pub version: u32,
    pub guid: [u8; 16],
}

const NIM_ADD: u32 = 0;
const NIM_MODIFY: u32 = 1;
const NIM_DELETE: u32 = 2;
const NIM_SETVERSION: u32 = 4;
const NIF_MESSAGE: u32 = 1;
const NIF_ICON: u32 = 2;
const NIF_TIP: u32 = 4;
const NIF_STATE: u32 = 8;
const NIF_GUID: u32 = 0x20;

/// داده‌ی `WM_COPYDATA`: امضا، نوع کار و `NOTIFYICONDATA` با دسته‌های ۳۲ بیتی.
pub fn parse(data: &[u8]) -> Option<Message> {
    let at = |i: usize| data.get(i..i + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
    if at(0)? != 0x3475_3423 {
        return None;
    }
    let tip: Vec<u16> = data.get(32..)?.chunks_exact(2).take(128).map(|b| u16::from_le_bytes([b[0], b[1]])).take_while(|&c| c != 0).collect();
    let mut guid = [0; 16];
    if let Some(bytes) = data.get(944..960) {
        guid.copy_from_slice(bytes);
    }
    Some(Message {
        action: at(4)?,
        window: at(12)?,
        uid: at(16)?,
        flags: at(20)?,
        callback: at(24)?,
        icon: at(28)?,
        tip: String::from_utf16_lossy(&tip),
        state: at(288).unwrap_or(0),
        state_mask: at(292).unwrap_or(0),
        version: at(808).unwrap_or(0),
        guid,
    })
}

/// فهرست آیکون‌ها را با یک پیام به‌روز می‌کند. `true` اگر چیزی عوض شد.
pub fn update(list: &mut Vec<TrayIcon>, m: &Message, image: Option<ColorImage>, serial: u64) -> bool {
    let id = if m.flags & NIF_GUID != 0 { Id::Guid(m.guid) } else { Id::Window(m.window, m.uid) };
    let found = list.iter().position(|i| i.id == id || (i.window == m.window && i.uid == m.uid && m.flags & NIF_GUID == 0));
    let index = match (m.action, found) {
        (NIM_DELETE, Some(i)) => {
            list.remove(i);
            return true;
        }
        (NIM_ADD | NIM_MODIFY, Some(i)) => i,
        (NIM_ADD, None) => {
            list.push(TrayIcon { id, window: m.window, uid: m.uid, callback: 0, version: 0, tip: String::new(), image: None, hidden: false, serial });
            list.len() - 1
        }
        (NIM_SETVERSION, Some(i)) => {
            list[i].version = m.version;
            return false;
        }
        _ => return false,
    };
    let icon = &mut list[index];
    icon.window = m.window;
    icon.uid = m.uid;
    if m.flags & NIF_MESSAGE != 0 {
        icon.callback = m.callback;
    }
    if m.flags & NIF_TIP != 0 {
        icon.tip = m.tip.clone();
    }
    if m.flags & NIF_STATE != 0 && m.state_mask & 1 != 0 {
        icon.hidden = m.state & 1 != 0;
    }
    if m.flags & NIF_ICON != 0 && let Some(image) = image {
        icon.image = Some(Arc::new(image));
        icon.serial = serial;
    }
    true
}

static ICONS: Mutex<Vec<TrayIcon>> = Mutex::new(Vec::new());

#[cfg(windows)]
mod host {
    use super::*;
    use std::sync::atomic::{AtomicIsize, AtomicU64, Ordering::Relaxed};
    use windows_sys::Win32::{
        Foundation::*,
        System::{DataExchange::COPYDATASTRUCT, LibraryLoader::GetModuleHandleW},
        UI::WindowsAndMessaging::*,
    };

    static WINDOW: AtomicIsize = AtomicIsize::new(0);
    static SERIAL: AtomicU64 = AtomicU64::new(1);
    static REPAINT: Mutex<Option<egui::Context>> = Mutex::new(None);

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain([0]).collect()
    }

    fn announce() {
        unsafe { SendNotifyMessageW(HWND_BROADCAST, RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()), 0, 0) };
    }

    unsafe extern "system" fn procedure(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        unsafe {
            if message == WM_TIMER {
                // باید بالاتر از پنجره‌ی Explorer بماند
                SetWindowPos(window, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                return 0;
            }
            if message != WM_COPYDATA && message != WM_ACTIVATEAPP && message < WM_USER {
                return DefWindowProcW(window, message, wparam, lparam);
            }
            let mut ours = false;
            if message == WM_COPYDATA {
                let data = &*(lparam as *const COPYDATASTRUCT);
                if data.dwData == 1 && !data.lpData.is_null() {
                    let bytes = std::slice::from_raw_parts(data.lpData as *const u8, data.cbData as usize);
                    if let Some(m) = parse(bytes) {
                        ours = matches!(m.action, NIM_ADD | NIM_MODIFY | NIM_SETVERSION);
                        let image = (m.flags & NIF_ICON != 0).then(|| crate::win::handle_image(m.icon as i32 as isize)).flatten();
                        let changed = ICONS.lock().is_ok_and(|mut list| update(&mut list, &m, image, SERIAL.fetch_add(1, Relaxed)));
                        if changed && let Ok(ctx) = REPAINT.lock() && let Some(ctx) = ctx.as_ref() {
                            ctx.request_repaint();
                        }
                    }
                }
            }
            let explorer = crate::win::explorer_window("Shell_TrayWnd") as HWND;
            let mut result = 0usize;
            if !explorer.is_null() {
                SendMessageTimeoutW(explorer, message, wparam, lparam, SMTO_ABORTIFHUNG, 3000, &mut result);
            }
            // برنامه‌ای که دوباره آیکونش را ثبت می‌کند نباید «ناموفق» بشنود
            if ours { 1 } else { result as LRESULT }
        }
    }

    pub fn start(ctx: egui::Context) {
        if let Ok(mut repaint) = REPAINT.lock() {
            *repaint = Some(ctx);
        }
        if WINDOW.load(Relaxed) != 0 {
            return;
        }
        let (ready, wait) = std::sync::mpsc::channel();
        std::thread::spawn(move || unsafe {
            let class = wide("Shell_TrayWnd");
            let instance = GetModuleHandleW(std::ptr::null());
            let definition = WNDCLASSEXW { cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32, lpfnWndProc: Some(procedure), hInstance: instance, lpszClassName: class.as_ptr(), ..std::mem::zeroed() };
            RegisterClassExW(&definition);
            let (width, height) = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
            let window = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW, class.as_ptr(), std::ptr::null(), WS_POPUP, 0, height - 48, width, 48, std::ptr::null_mut(), std::ptr::null_mut(), instance, std::ptr::null());
            WINDOW.store(window as isize, Relaxed);
            let _ = ready.send(());
            if window.is_null() {
                return;
            }
            // برنامه‌هایی که با دسترسی بالاتر اجرا شده‌اند هم بتوانند پیام بدهند
            ChangeWindowMessageFilterEx(window, WM_COPYDATA, MSGFLT_ALLOW, std::ptr::null_mut());
            SetTimer(window, 1, 250, None);
            announce();
            let mut message: MSG = std::mem::zeroed();
            while GetMessageW(&mut message, std::ptr::null_mut(), 0, 0) > 0 {
                if message.message == WM_APP && message.hwnd == window {
                    break;
                }
                DispatchMessageW(&message);
            }
            DestroyWindow(window);
            WINDOW.store(0, Relaxed);
        });
        let _ = wait.recv_timeout(std::time::Duration::from_secs(1));
    }

    /// پنجره‌ی میزبان بسته می‌شود و برنامه‌ها دوباره در Taskbar ویندوز ثبت می‌شوند.
    pub fn stop() {
        let window = WINDOW.load(Relaxed);
        if window == 0 {
            return;
        }
        unsafe { PostMessageW(window as HWND, WM_APP, 0, 0) };
        for _ in 0..50 {
            if WINDOW.load(Relaxed) == 0 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        announce();
        if let Ok(mut list) = ICONS.lock() {
            list.clear();
        }
    }

    pub fn icons() -> Vec<TrayIcon> {
        let Ok(mut list) = ICONS.lock() else { return vec![] };
        // برنامه‌ی بسته‌شده آیکونش را برنمی‌دارد
        list.retain(|i| unsafe { IsWindow(i.window as i32 as isize as HWND) } != 0);
        list.iter().filter(|i| !i.hidden && i.image.is_some()).cloned().collect()
    }

    /// کلیک کاربر را به همان شکلی که Explorer می‌فرستد به برنامه می‌رساند.
    pub fn click(icon: &TrayIcon, right: bool, double: bool) {
        if icon.callback == 0 {
            return;
        }
        let window = icon.window as i32 as isize as HWND;
        unsafe {
            let mut pid = 0;
            GetWindowThreadProcessId(window, &mut pid);
            AllowSetForegroundWindow(pid);
            let mut p = POINT { x: 0, y: 0 };
            GetCursorPos(&mut p);
            let send = |event: u32| {
                let (w, l) = if icon.version >= 4 {
                    (((p.x as u16 as u32) | ((p.y as u16 as u32) << 16)) as usize, ((event & 0xFFFF) | (icon.uid << 16)) as i32 as isize)
                } else {
                    (icon.uid as usize, event as isize)
                };
                SendNotifyMessageW(window, icon.callback, w, l);
            };
            if double {
                send(WM_LBUTTONDBLCLK);
                send(WM_LBUTTONUP);
            } else if right {
                send(WM_RBUTTONDOWN);
                send(WM_RBUTTONUP);
                if icon.version >= 3 {
                    send(WM_CONTEXTMENU);
                }
            } else {
                send(WM_LBUTTONDOWN);
                send(WM_LBUTTONUP);
                if icon.version >= 3 {
                    send(WM_USER); // NIN_SELECT
                }
            }
        }
    }
}

#[cfg(not(windows))]
mod host {
    use super::*;
    pub fn start(_: egui::Context) {}
    pub fn stop() {}
    pub fn icons() -> Vec<TrayIcon> {
        let _ = &ICONS;
        vec![]
    }
    pub fn click(_: &TrayIcon, _: bool, _: bool) {}
}

pub use host::*;

#[cfg(test)]
mod tests {
    use super::*;

    fn packet(action: u32, flags: u32, tip: &str) -> Vec<u8> {
        let mut d = vec![0u8; 964];
        let mut put = |at: usize, v: u32| d[at..at + 4].copy_from_slice(&v.to_le_bytes());
        for (at, v) in [(0, 0x3475_3423), (4, action), (8, 956), (12, 77), (16, 5), (20, flags), (24, 1025), (28, 9)] {
            put(at, v);
        }
        for (i, c) in tip.encode_utf16().enumerate() {
            d[32 + i * 2..34 + i * 2].copy_from_slice(&c.to_le_bytes());
        }
        d
    }

    #[test]
    fn add_modify_delete() {
        let mut list = vec![];
        let add = parse(&packet(NIM_ADD, NIF_MESSAGE | NIF_TIP, "v2rayN")).unwrap();
        assert_eq!((add.window, add.uid, add.callback, add.tip.as_str()), (77, 5, 1025, "v2rayN"));
        assert!(update(&mut list, &add, None, 1));
        let change = parse(&packet(NIM_MODIFY, NIF_TIP, "v2rayN: on")).unwrap();
        assert!(update(&mut list, &change, None, 2));
        assert_eq!((list.len(), list[0].callback, list[0].tip.as_str()), (1, 1025, "v2rayN: on"));
        assert!(update(&mut list, &parse(&packet(NIM_DELETE, 0, "")).unwrap(), None, 3));
        assert!(list.is_empty());
        assert!(parse(&[0; 40]).is_none());
        assert!(parse(&[1, 2]).is_none());
    }
}
