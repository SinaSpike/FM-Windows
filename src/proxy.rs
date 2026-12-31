//! روشن و خاموش کردن «System proxy» ویندوز از خود Dock (برای v2rayN و مانند آن).
use crate::shared;

#[cfg(windows)]
mod sys {
    use crate::sys::reg::{self, Hive};
    use std::ffi::c_void;

    const KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Internet Settings";

    #[repr(C)]
    union Value {
        number: u32,
        text: *mut u16,
        time: [u32; 2],
    }
    #[repr(C)]
    struct Entry {
        option: u32,
        value: Value,
    }
    #[repr(C)]
    struct List {
        size: u32,
        connection: *mut u16,
        count: u32,
        error: u32,
        options: *mut Entry,
    }

    #[link(name = "wininet")]
    unsafe extern "system" {
        fn InternetSetOptionW(handle: *const c_void, option: u32, buffer: *const c_void, length: u32) -> i32;
    }

    pub fn enabled() -> bool {
        reg::number(Hive::User, KEY, "ProxyEnable") == Some(1)
    }
    pub fn server() -> Option<String> {
        reg::get(Hive::User, KEY, "ProxyServer")
    }

    /// همان راهی که v2rayN و تنظیمات ویندوز می‌روند؛ برنامه‌های باز هم خبردار می‌شوند.
    pub fn apply(server: Option<&str>) -> bool {
        let wide = |s: &str| -> Vec<u16> { s.encode_utf16().chain([0]).collect() };
        let bypass = reg::get(Hive::User, KEY, "ProxyOverride").filter(|b| !b.is_empty());
        let mut bypass = wide(bypass.as_deref().unwrap_or("localhost;127.*;10.*;172.16.*;192.168.*;<local>"));
        let mut server_text = wide(server.unwrap_or_default());
        // ۱ = مستقیم، ۲ = پراکسی
        let mut entries = vec![Entry { option: 1, value: Value { number: if server.is_some() { 3 } else { 1 } } }];
        if server.is_some() {
            entries.push(Entry { option: 2, value: Value { text: server_text.as_mut_ptr() } });
            entries.push(Entry { option: 3, value: Value { text: bypass.as_mut_ptr() } });
        }
        let list = List { size: size_of::<List>() as u32, connection: std::ptr::null_mut(), count: entries.len() as u32, error: 0, options: entries.as_mut_ptr() };
        unsafe {
            let done = InternetSetOptionW(std::ptr::null(), 75, (&list as *const List).cast(), size_of::<List>() as u32) != 0;
            InternetSetOptionW(std::ptr::null(), 39, std::ptr::null(), 0);
            InternetSetOptionW(std::ptr::null(), 37, std::ptr::null(), 0);
            done
        }
    }
}

#[cfg(not(windows))]
mod sys {
    pub fn enabled() -> bool {
        false
    }
    pub fn server() -> Option<String> {
        None
    }
    pub fn apply(_: Option<&str>) -> bool {
        false
    }
}

pub use sys::enabled;

/// `127.0.0.1:10809` از شکل‌های `http=...;https=...` هم
fn address(server: &str) -> &str {
    let first = server.split(';').next().unwrap_or_default();
    first.rsplit(['=', '/']).next().unwrap_or_default()
}

fn listening(server: &str) -> bool {
    use std::net::ToSocketAddrs;
    let wait = std::time::Duration::from_millis(200);
    address(server).to_socket_addrs().is_ok_and(|mut a| a.any(|a| std::net::TcpStream::connect_timeout(&a, wait).is_ok()))
}

/// پراکسی محلی‌ای که روشن است به خاطر سپرده می‌شود تا بعداً همان برگردد.
pub fn remember() {
    if let (true, Some(server), Some(file)) = (sys::enabled(), sys::server(), shared::config_file("proxy.txt")) {
        if server.contains("127.0.0.1") && std::fs::read_to_string(&file).ok().as_deref() != Some(&server) {
            let _ = shared::save_text(&file, &server);
        }
    }
}

/// خروجی خطا: چیزی روی پورت پراکسی گوش نمی‌دهد (برنامه‌ی VPN بسته است).
pub fn toggle() -> Result<(), ()> {
    remember();
    if sys::enabled() {
        return sys::apply(None).then_some(()).ok_or(());
    }
    let remembered = shared::config_file("proxy.txt").and_then(|f| std::fs::read_to_string(f).ok());
    // v2rayN قدیمی: HTTP روی ۱۰۸۰۹؛ تازه: ترکیبی روی ۱۰۸۰۸
    let candidates = [remembered, sys::server(), Some("127.0.0.1:10809".into()), Some("127.0.0.1:10808".into())];
    let server = candidates.into_iter().flatten().find(|s| !s.is_empty() && listening(s)).ok_or(())?;
    sys::apply(Some(&server)).then_some(()).ok_or(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn proxy_address() {
        assert_eq!(super::address("127.0.0.1:10808"), "127.0.0.1:10808");
        assert_eq!(super::address("http=127.0.0.1:10809;https=127.0.0.1:10809"), "127.0.0.1:10809");
        assert_eq!(super::address("socks=127.0.0.1:1"), "127.0.0.1:1");
    }
}
