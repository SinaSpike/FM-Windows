//! توابع مستقیم ویندوز: باز کردن با برنامه‌ی پیش‌فرض، رجیستری، آمار سیستم.
//! برنامه برای این کارها cmd یا reg را اجرا نمی‌کند.
use std::{ffi::OsStr, path::Path};

/// مثل دوبارکلیک در خود ویندوز (ShellExecute با فعل پیش‌فرض).
#[cfg(windows)]
pub fn open(target: impl AsRef<OsStr>) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};
    let target = target.as_ref();
    let wide = |s: &OsStr| s.encode_wide().chain([0]).collect::<Vec<u16>>();
    // برنامه باید از پوشه‌ی خودش اجرا شود، نه از پوشه‌ی FM
    let path = Path::new(target);
    let folder = path.parent().filter(|_| path.is_absolute() && path.is_file()).map(|p| wide(p.as_os_str()));
    let file = wide(target);
    let code = unsafe {
        ShellExecuteW(std::ptr::null_mut(), std::ptr::null(), file.as_ptr(), std::ptr::null(), folder.as_ref().map_or(std::ptr::null(), |f| f.as_ptr()), SW_SHOWNORMAL)
    } as isize;
    if code > 32 { Ok(()) } else { Err(std::io::Error::last_os_error()) }
}

#[cfg(not(windows))]
pub fn open(target: impl AsRef<OsStr>) -> std::io::Result<()> {
    let _: &Path = Path::new(target.as_ref());
    open::that_detached(target.as_ref())
}

/// رجیستری، فقط با توابع خود ویندوز.
#[cfg(windows)]
pub mod reg {
    use windows_sys::Win32::System::Registry::*;

    #[derive(Clone, Copy)]
    pub enum Hive {
        User,
        Machine,
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain([0]).collect()
    }
    fn root(h: Hive) -> HKEY {
        match h {
            Hive::User => HKEY_CURRENT_USER,
            Hive::Machine => HKEY_LOCAL_MACHINE,
        }
    }
    fn text(buffer: &[u16]) -> String {
        String::from_utf16_lossy(&buffer[..buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len())])
    }

    /// `name` خالی یعنی مقدار پیش‌فرض کلید. (فقط در HKCU نوشته می‌شود)
    pub fn set(key: &str, name: &str, value: &str) -> Result<(), String> {
        let data = wide(value);
        let code = unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, wide(key).as_ptr(), wide(name).as_ptr(), REG_SZ, data.as_ptr().cast(), (data.len() * 2) as u32) };
        if code == 0 { Ok(()) } else { Err(format!("registry error {code}")) }
    }

    pub fn get(hive: Hive, key: &str, name: &str) -> Option<String> {
        let mut buffer = vec![0u16; 4096];
        let mut size = (buffer.len() * 2) as u32;
        let code = unsafe { RegGetValueW(root(hive), wide(key).as_ptr(), wide(name).as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), buffer.as_mut_ptr().cast(), &mut size) };
        (code == 0).then(|| text(&buffer))
    }

    pub fn get_binary(hive: Hive, key: &str, name: &str) -> Option<Vec<u8>> {
        let mut buffer = vec![0u8; 64];
        let mut size = buffer.len() as u32;
        let code = unsafe { RegGetValueW(root(hive), wide(key).as_ptr(), wide(name).as_ptr(), RRF_RT_REG_BINARY, std::ptr::null_mut(), buffer.as_mut_ptr().cast(), &mut size) };
        (code == 0).then(|| {
            buffer.truncate(size as usize);
            buffer
        })
    }

    /// فقط در HKCU
    pub fn set_binary(key: &str, name: &str, value: &[u8]) -> Result<(), String> {
        let code = unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, wide(key).as_ptr(), wide(name).as_ptr(), REG_BINARY, value.as_ptr().cast(), value.len() as u32) };
        if code == 0 { Ok(()) } else { Err(format!("registry error {code}")) }
    }

    pub fn delete_value(key: &str, name: &str) {
        unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, wide(key).as_ptr(), wide(name).as_ptr()) };
    }

    pub fn delete_tree(key: &str) {
        unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, wide(key).as_ptr()) };
        unsafe { RegDeleteKeyW(HKEY_CURRENT_USER, wide(key).as_ptr()) };
    }

    fn open(hive: Hive, key: &str) -> Option<HKEY> {
        let mut handle: HKEY = std::ptr::null_mut();
        (unsafe { RegOpenKeyExW(root(hive), wide(key).as_ptr(), 0, KEY_READ, &mut handle) } == 0).then_some(handle)
    }

    pub fn subkeys(hive: Hive, key: &str) -> Vec<String> {
        let Some(handle) = open(hive, key) else { return vec![] };
        let mut out = vec![];
        for index in 0..256 {
            let mut name = [0u16; 256];
            let mut length = name.len() as u32;
            if unsafe { RegEnumKeyExW(handle, index, name.as_mut_ptr(), &mut length, std::ptr::null(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut()) } != 0 {
                break;
            }
            out.push(text(&name));
        }
        unsafe { RegCloseKey(handle) };
        out
    }

    /// همه‌ی مقدارهای متنی یک کلید
    pub fn values(hive: Hive, key: &str) -> Vec<(String, String)> {
        let Some(handle) = open(hive, key) else { return vec![] };
        let mut names = vec![];
        for index in 0..256 {
            let mut name = [0u16; 512];
            let mut length = name.len() as u32;
            if unsafe { RegEnumValueW(handle, index, name.as_mut_ptr(), &mut length, std::ptr::null(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut()) } != 0 {
                break;
            }
            names.push(text(&name));
        }
        unsafe { RegCloseKey(handle) };
        names.into_iter().filter_map(|n| get(hive, key, &n).map(|v| (n, v))).collect()
    }
}

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

/// اجرای خودکار با ویندوز (فقط برای کاربر فعلی). `name` مثل `FMDock`.
#[cfg(windows)]
pub fn autostart(name: &str, flag: &str, on: Option<bool>) -> bool {
    match (on, std::env::current_exe()) {
        (Some(true), Ok(exe)) => reg::set(RUN, name, &format!("\"{}\" {flag}", exe.display())).is_ok(),
        (Some(false), _) => {
            reg::delete_value(RUN, name);
            false
        }
        _ => reg::get(reg::Hive::User, RUN, name).is_some(),
    }
}

#[cfg(not(windows))]
pub fn autostart(_: &str, _: &str, _: Option<bool>) -> bool {
    let _ = RUN;
    false
}

/// پنجره‌های خود FM با این عنوان؛ پنجره‌ی برنامه‌ی دیگری با همان نام به حساب نمی‌آید.
#[cfg(windows)]
fn find(title: &str) -> Vec<windows_sys::Win32::Foundation::HWND> {
    use windows_sys::Win32::{
        Foundation::CloseHandle,
        System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW},
        UI::WindowsAndMessaging::{FindWindowExW, GetWindowThreadProcessId},
    };
    let title: Vec<u16> = title.encode_utf16().chain([0]).collect();
    let own = std::env::current_exe().ok().and_then(|e| e.file_name().map(|n| n.to_ascii_lowercase()));
    let (mut out, mut window) = (vec![], std::ptr::null_mut());
    for _ in 0..64 {
        unsafe {
            window = FindWindowExW(std::ptr::null_mut(), window, std::ptr::null(), title.as_ptr());
            if window.is_null() {
                break;
            }
            let mut pid = 0;
            GetWindowThreadProcessId(window, &mut pid);
            let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if process.is_null() {
                continue;
            }
            let mut path = [0u16; 1024];
            let mut length = path.len() as u32;
            if QueryFullProcessImageNameW(process, 0, path.as_mut_ptr(), &mut length) != 0 {
                let path = String::from_utf16_lossy(&path[..length as usize]);
                if Path::new(&path).file_name().map(|n| n.to_ascii_lowercase()) == own {
                    out.push(window);
                }
            }
            CloseHandle(process);
        }
    }
    out
}

pub fn is_running(title: &str) -> bool {
    #[cfg(windows)]
    {
        !find(title).is_empty()
    }
    #[cfg(not(windows))]
    {
        let _ = title;
        false
    }
}

/// مودبانه می‌خواهد پنجره بسته شود (تا خودش تمیزکاری کند).
pub fn close_window(title: &str) {
    #[cfg(windows)]
    for window in find(title) {
        use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_CLOSE};
        unsafe { PostMessageW(window, WM_CLOSE, 0, 0) };
    }
    #[cfg(not(windows))]
    let _ = title;
}

/// به برنامه‌ای که تازه اجرا کرده‌ایم اجازه می‌دهد جلوی بقیه بیاید.
pub fn allow_foreground(pid: u32) {
    #[cfg(windows)]
    unsafe {
        windows_sys::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow(pid);
    }
    #[cfg(not(windows))]
    let _ = pid;
}

/// مصرف CPU (بین دو فراخوانی) و حافظه، به درصد.
#[derive(Default)]
pub struct Meter {
    last: (u64, u64),
    pub cpu: u8,
    pub memory: u8,
}

impl Meter {
    pub fn update(&mut self) {
        #[cfg(windows)]
        unsafe {
            use windows_sys::Win32::{Foundation::FILETIME, System::{SystemInformation::*, Threading::GetSystemTimes}};
            let zero = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
            let (mut idle, mut kernel, mut user) = (zero, zero, zero);
            if GetSystemTimes(&mut idle, &mut kernel, &mut user) != 0 {
                let n = |t: FILETIME| (t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64;
                // زمان هسته، زمان بیکاری را هم در خود دارد
                let now = (n(idle), n(kernel) + n(user));
                let (idle, all) = (now.0.wrapping_sub(self.last.0), now.1.wrapping_sub(self.last.1));
                if all > 0 && self.last.1 > 0 {
                    self.cpu = (100 - (idle * 100 / all).min(100)) as u8;
                }
                self.last = now;
            }
            let mut status: MEMORYSTATUSEX = std::mem::zeroed();
            status.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
            if GlobalMemoryStatusEx(&mut status) != 0 {
                self.memory = status.dwMemoryLoad as u8;
            }
        }
        #[cfg(not(windows))]
        {
            let _ = self.last;
        }
    }
}
