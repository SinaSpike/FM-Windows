//! کار با پنجره‌ها و Taskbar ویندوز (برای Dock).
use eframe::egui::ColorImage;
use std::path::{Path, PathBuf};

#[derive(Clone)]
pub struct Win {
    pub hwnd: isize,
    pub title: String,
    pub exe: PathBuf,
}

#[cfg(windows)]
mod imp {
    use super::*;
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use windows_sys::Win32::{
        Foundation::*,
        Graphics::{Dwm::*, Gdi::*},
        System::{Power::*, Threading::*},
        UI::{Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
    };

    fn wide(s: &std::ffi::OsStr) -> Vec<u16> {
        s.encode_wide().chain([0]).collect()
    }
    fn w(s: &str) -> Vec<u16> {
        wide(std::ffi::OsStr::new(s))
    }
    fn h(v: isize) -> HWND {
        v as HWND
    }

    fn exe_of(pid: u32) -> PathBuf {
        unsafe {
            let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if process.is_null() {
                return PathBuf::new();
            }
            let mut buffer = [0u16; 1024];
            let mut len = buffer.len() as u32;
            let ok = QueryFullProcessImageNameW(process, 0, buffer.as_mut_ptr(), &mut len);
            CloseHandle(process);
            if ok == 0 { PathBuf::new() } else { std::ffi::OsString::from_wide(&buffer[..len as usize]).into() }
        }
    }

    unsafe extern "system" fn collect(window: HWND, out: LPARAM) -> i32 {
        unsafe {
            let ex = GetWindowLongPtrW(window, GWL_EXSTYLE) as u32;
            if IsWindowVisible(window) == 0 || ex & WS_EX_TOOLWINDOW != 0 || (!GetWindow(window, GW_OWNER).is_null() && ex & WS_EX_APPWINDOW == 0) {
                return 1;
            }
            // پنجره‌های پنهان UWP
            let mut cloaked = 0u32;
            DwmGetWindowAttribute(window, DWMWA_CLOAKED as u32, (&mut cloaked as *mut u32).cast(), 4);
            let mut title = [0u16; 512];
            let len = GetWindowTextW(window, title.as_mut_ptr(), title.len() as i32);
            let mut pid = 0;
            GetWindowThreadProcessId(window, &mut pid);
            if cloaked == 0 && len > 0 && pid != std::process::id() {
                let list = &mut *(out as *mut Vec<Win>);
                list.push(Win { hwnd: window as isize, title: String::from_utf16_lossy(&title[..len as usize]), exe: exe_of(pid) });
            }
            1
        }
    }

    pub fn windows() -> Vec<Win> {
        let mut list: Vec<Win> = vec![];
        unsafe { EnumWindows(Some(collect), &mut list as *mut _ as LPARAM) };
        list
    }

    pub fn foreground() -> isize {
        unsafe { GetForegroundWindow() as isize }
    }

    /// ویندوز گاهی SetForegroundWindow را نادیده می‌گیرد (فقط در Taskbar چشمک می‌زند)؛
    /// با وصل شدن موقت به نخ پنجره‌ی جلویی مطمئن بالا می‌آید.
    pub fn activate(window: isize) {
        unsafe {
            let mut target = h(window);
            if IsIconic(target) != 0 {
                ShowWindow(target, SW_RESTORE);
            }
            // اگر برنامه پنجره‌ی گفت‌وگوی باز دارد، همان باید جلو بیاید
            let popup = GetLastActivePopup(target);
            if !popup.is_null() && IsWindowVisible(popup) != 0 {
                target = popup;
            }
            let front = GetForegroundWindow();
            let (me, other) = (GetCurrentThreadId(), GetWindowThreadProcessId(front, std::ptr::null_mut()));
            let attached = other != 0 && other != me && IsHungAppWindow(front) == 0 && AttachThreadInput(me, other, 1) != 0;
            BringWindowToTop(target);
            SetForegroundWindow(target);
            if attached {
                AttachThreadInput(me, other, 0);
            }
            if GetForegroundWindow() != target {
                SwitchToThisWindow(target, 1);
            }
        }
    }

    /// برنامه‌ای که الان اجرا می‌کنیم اجازه داشته باشد خودش را جلو بیاورد
    pub fn is_open(title: &str) -> bool {
        !unsafe { FindWindowW(std::ptr::null(), w(title).as_ptr()) }.is_null()
    }

    pub fn allow_any_foreground() {
        unsafe { AllowSetForegroundWindow(u32::MAX) };
    }

    /// چند پیکسل از پایین پنجره زیر `limit` (یا بیرون ناحیه‌ی کاری) رفته است
    pub fn hidden_below(title: &str, limit: Option<i32>) -> f32 {
        let window = own_window(title);
        if window.is_null() {
            return 0.0;
        }
        unsafe {
            let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
            let mut info: MONITORINFO = std::mem::zeroed();
            info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
            if GetWindowRect(window, &mut r) == 0 || GetMonitorInfoW(MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST), &mut info) == 0 {
                return 0.0;
            }
            let mut bottom = info.rcWork.bottom;
            if let Some(top) = limit {
                bottom = bottom.min(top);
            }
            // پنجره‌ی بیشینه چند پیکسل بیرون‌تر از صفحه است
            let frame = if IsZoomed(window) != 0 { 8 } else { 0 };
            (r.bottom - frame - bottom).max(0) as f32
        }
    }

    pub fn minimize(window: isize) {
        unsafe { ShowWindow(h(window), SW_MINIMIZE) };
    }

    pub fn close(window: isize) {
        unsafe { PostMessageW(h(window), WM_CLOSE, 0, 0) };
    }

    pub fn cursor() -> Option<(f32, f32)> {
        let mut p = POINT { x: 0, y: 0 };
        (unsafe { GetCursorPos(&mut p) } != 0).then_some((p.x as f32, p.y as f32))
    }

    /// فقط مخفی کردن کافی نیست: ویندوز جای Taskbar را خالی نگه می‌دارد و زیر پنجره‌ها
    /// فاصله می‌افتد. پس حالت «خودپنهان» هم روشن می‌شود و هنگام نمایش، حالت قبلی برمی‌گردد.
    fn taskbar_space(show: bool) {
        let Some(saved) = crate::shared::config_file("taskbar.state") else { return };
        unsafe {
            let mut data: APPBARDATA = std::mem::zeroed();
            data.cbSize = std::mem::size_of::<APPBARDATA>() as u32;
            data.hWnd = explorer_window("Shell_TrayWnd") as HWND;
            if data.hWnd.is_null() {
                return;
            }
            if show {
                if let Some(old) = std::fs::read_to_string(&saved).ok().and_then(|s| s.trim().parse::<isize>().ok()) {
                    data.lParam = old;
                    SHAppBarMessage(ABM_SETSTATE, &mut data);
                    let _ = std::fs::remove_file(&saved);
                }
                return;
            }
            let state = SHAppBarMessage(ABM_GETSTATE, &mut data);
            if !saved.exists() {
                // اگر حالت قبلی را نتوان ذخیره کرد، چیزی را عوض نمی‌کنیم
                if crate::shared::save_text(&saved, &state.to_string()).is_err() {
                    return;
                }
            }
            if state & ABS_AUTOHIDE as usize == 0 {
                data.lParam = (state | ABS_AUTOHIDE as usize) as isize;
                SHAppBarMessage(ABM_SETSTATE, &mut data);
            }
        }
    }

    unsafe fn of_explorer(window: HWND) -> bool {
        let mut pid = 0;
        unsafe { GetWindowThreadProcessId(window, &mut pid) };
        exe_of(pid).file_name().is_some_and(|n| n.eq_ignore_ascii_case("explorer.exe"))
    }

    /// پنجره‌ی خود Explorer با این کلاس (نه پنجره‌ی همنامی که Dock ساخته)
    pub fn explorer_window(class: &str) -> isize {
        let class = w(class);
        let mut window = std::ptr::null_mut();
        unsafe {
            loop {
                window = FindWindowExW(std::ptr::null_mut(), window, class.as_ptr(), std::ptr::null());
                if window.is_null() || of_explorer(window) {
                    return window as isize;
                }
            }
        }
    }

    /// تصویر یک HICON (از برنامه‌ی دیگر)
    pub fn handle_image(icon: isize) -> Option<ColorImage> {
        if icon == 0 {
            return None;
        }
        unsafe { pixels(icon as HICON, 32) }
    }

    pub fn taskbar(show: bool) {
        taskbar_space(show);
        unsafe {
            let cmd = if show { SW_SHOWNA } else { SW_HIDE };
            for class in ["Shell_TrayWnd", "Shell_SecondaryTrayWnd"] {
                let class = w(class);
                let mut window = std::ptr::null_mut();
                loop {
                    window = FindWindowExW(std::ptr::null_mut(), window, class.as_ptr(), std::ptr::null());
                    if window.is_null() {
                        break;
                    }
                    // پنجره‌ی میزبان آیکون‌ها هم همین نام را دارد
                    if of_explorer(window) {
                        ShowWindow(window, cmd);
                    }
                }
            }
        }
    }

    /// ضخامت Taskbar دیده‌شده روی هر لبه، به پیکسل: [پایین، بالا، چپ، راست]
    pub fn taskbar_insets() -> [f32; 4] {
        let mut out = [0.0; 4];
        unsafe {
            let window = explorer_window("Shell_TrayWnd") as HWND;
            let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
            if window.is_null() || IsWindowVisible(window) == 0 || GetWindowRect(window, &mut r) == 0 {
                return out;
            }
            let (sw, sh) = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
            // فقط بخشی که روی صفحه است (Taskbar خودپنهان تقریباً بیرون است)
            let width = r.right.min(sw) - r.left.max(0);
            let height = r.bottom.min(sh) - r.top.max(0);
            if width <= 0 || height <= 0 {
                return out;
            }
            if width >= height {
                out[if r.top > sh / 2 { 0 } else { 1 }] = height as f32;
            } else {
                out[if r.left > sw / 2 { 3 } else { 2 }] = width as f32;
            }
        }
        out
    }

    fn own_window(title: &str) -> HWND {
        unsafe {
            let window = FindWindowW(std::ptr::null(), w(title).as_ptr());
            let mut pid = 0;
            GetWindowThreadProcessId(window, &mut pid);
            if pid == std::process::id() { window } else { std::ptr::null_mut() }
        }
    }

    /// کلیک روی Dock فوکوس برنامه‌ی فعلی را نمی‌گیرد و خود Dock در Alt+Tab نیست.
    pub fn style_dock(title: &str) -> bool {
        let window = own_window(title);
        if window.is_null() {
            return false;
        }
        unsafe {
            let ex = GetWindowLongPtrW(window, GWL_EXSTYLE);
            let wanted = (WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW) as isize;
            // winit گاهی سبک پنجره را برمی‌گرداند؛ هر فریم بررسی می‌شود و فقط در صورت نیاز دوباره
            if ex & wanted == wanted && GetWindowLongPtrW(window, GWL_STYLE) as u32 & WS_CAPTION == 0 {
                return true;
            }
            SetWindowLongPtrW(window, GWL_EXSTYLE, ex | (WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW) as isize);
            // بدون قاب، سایه، گوشه‌ی گرد و خط دور ویندوز ۱۱
            SetWindowLongPtrW(window, GWL_STYLE, (WS_POPUP | WS_VISIBLE | WS_CLIPSIBLINGS | WS_CLIPCHILDREN) as isize);
            let corner: u32 = 1; // DWMWCP_DONOTROUND
            DwmSetWindowAttribute(window, 33, (&corner as *const u32).cast(), 4);
            let border: u32 = 0xFFFF_FFFE; // DWMWA_COLOR_NONE
            DwmSetWindowAttribute(window, 34, (&border as *const u32).cast(), 4);
            SetWindowPos(window, std::ptr::null_mut(), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED);
        }
        true
    }

    /// گوشه‌ی بالا-چپ ناحیه‌ی رسم پنجره روی صفحه، به پیکسل
    pub fn client_origin(title: &str) -> Option<(f32, f32)> {
        let window = own_window(title);
        let mut p = POINT { x: 0, y: 0 };
        (!window.is_null() && unsafe { ClientToScreen(window, &mut p) } != 0).then_some((p.x as f32, p.y as f32))
    }

    /// پنجره را دقیقاً به شکل‌های داده‌شده می‌بُرد: `[چپ، بالا، راست، پایین، گردی]` به پیکسل.
    /// بیرون این شکل‌ها نه چیزی دیده می‌شود و نه کلیکی گرفته می‌شود.
    pub fn set_shape(title: &str, shapes: &[[i32; 5]]) {
        let window = own_window(title);
        if window.is_null() {
            return;
        }
        unsafe {
            let (mut client, mut outer) = (POINT { x: 0, y: 0 }, RECT { left: 0, top: 0, right: 0, bottom: 0 });
            ClientToScreen(window, &mut client);
            GetWindowRect(window, &mut outer);
            let (dx, dy) = (client.x - outer.left, client.y - outer.top);
            let region = CreateRectRgn(0, 0, 0, 0);
            for [l, t, r, b, radius] in shapes {
                let part = CreateRoundRectRgn(l + dx, t + dy, r + dx + 1, b + dy + 1, radius * 2, radius * 2);
                CombineRgn(region, region, part, RGN_OR);
                DeleteObject(part);
            }
            // از این پس مالک region خود ویندوز است
            SetWindowRgn(window, region, 1);
        }
    }

    /// برنامه‌ی تمام‌صفحه (بازی یا فیلم) جلوی کاربر است
    pub fn fullscreen() -> bool {
        unsafe {
            let window = GetForegroundWindow();
            if window.is_null() || window == GetShellWindow() {
                return false;
            }
            let mut class = [0u16; 64];
            let n = GetClassNameW(window, class.as_mut_ptr(), 64).max(0) as usize;
            if ["Progman", "WorkerW"].contains(&String::from_utf16_lossy(&class[..n]).as_str()) {
                return false;
            }
            let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
            let captioned = GetWindowLongPtrW(window, GWL_STYLE) as u32 & WS_CAPTION == WS_CAPTION;
            GetWindowRect(window, &mut r) != 0 && !captioned && r.left <= 0 && r.top <= 0 && r.right >= GetSystemMetrics(SM_CXSCREEN) && r.bottom >= GetSystemMetrics(SM_CYSCREEN)
        }
    }

    pub fn mouse_down() -> bool {
        unsafe { GetAsyncKeyState(VK_LBUTTON as i32) < 0 || GetAsyncKeyState(VK_RBUTTON as i32) < 0 }
    }

    /// آیا نشانگر روی پنجره‌ی برنامه‌ی دیگری (یا دسکتاپ) است؟
    pub fn outside_app() -> bool {
        unsafe {
            let mut p = POINT { x: 0, y: 0 };
            if GetCursorPos(&mut p) == 0 {
                return false;
            }
            let under = WindowFromPoint(p);
            if under.is_null() {
                return false;
            }
            let mut pid = 0;
            GetWindowThreadProcessId(GetAncestor(under, GA_ROOT), &mut pid);
            pid != std::process::id()
        }
    }

    /// کشیدن فایل‌ها به بیرون با همان شیء داده‌ای که Explorer می‌سازد.
    /// تا رها شدن دکمه برنمی‌گردد. خروجی: آیا جایی رها شد.
    pub fn drag_out(title: &str, paths: &[PathBuf]) -> bool {
        use std::ffi::c_void;
        use windows_sys::Win32::System::Ole::{DROPEFFECT_COPY, DROPEFFECT_LINK, DROPEFFECT_MOVE, DROPEFFECT_NONE};
        type Bind = unsafe extern "system" fn(*mut c_void, *mut c_void, *const windows_sys::core::GUID, *const windows_sys::core::GUID, *mut *mut c_void) -> i32;
        type Release = unsafe extern "system" fn(*mut c_void) -> u32;
        const BHID_DATA_OBJECT: windows_sys::core::GUID = windows_sys::core::GUID::from_u128(0xB8C0BD9F_ED24_455C_83E6_D5390C4FE8C4);
        const IID_DATA_OBJECT: windows_sys::core::GUID = windows_sys::core::GUID::from_u128(0x0000010E_0000_0000_C000_000000000046);
        unsafe fn method(object: *mut c_void, index: usize) -> *const c_void {
            unsafe { *(*(object as *const *const *const c_void)).add(index) }
        }
        let window = own_window(title);
        if window.is_null() {
            return false;
        }
        unsafe {
            let ids: Vec<_> = paths.iter().map(|p| ILCreateFromPathW(wide(p.as_os_str()).as_ptr())).filter(|i| !i.is_null()).collect();
            let mut dropped = false;
            let mut array: *mut c_void = std::ptr::null_mut();
            if !ids.is_empty() && SHCreateShellItemArrayFromIDLists(ids.len() as u32, ids.as_ptr() as *const *const _, &mut array) >= 0 {
                let mut data: *mut c_void = std::ptr::null_mut();
                let bind: Bind = std::mem::transmute(method(array, 3));
                if bind(array, std::ptr::null_mut(), &BHID_DATA_OBJECT, &IID_DATA_OBJECT, &mut data) >= 0 && !data.is_null() {
                    let mut effect = DROPEFFECT_NONE;
                    let result = SHDoDragDrop(window, data, std::ptr::null_mut(), DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK, &mut effect);
                    // DRAGDROP_S_DROP
                    dropped = result == 0x0004_0100;
                    let release: Release = std::mem::transmute(method(data, 2));
                    release(data);
                }
                let release: Release = std::mem::transmute(method(array, 2));
                release(array);
            }
            for id in ids {
                ILFree(id);
            }
            // رها شدن دکمه را حلقه‌ی کشیدن خورده؛ به پنجره خبر می‌دهیم که گیر نکند
            PostMessageW(window, WM_MOUSEMOVE, 1, 0x0001_0001);
            PostMessageW(window, WM_LBUTTONUP, 0, 0x0001_0001);
            dropped
        }
    }

    /// تصویر زنده‌ی یک پنجره که DWM داخل پنجره‌ی ما می‌کشد.
    pub fn thumbnail(title: &str, source: isize) -> Option<isize> {
        let window = own_window(title);
        let mut handle = 0isize;
        (!window.is_null() && unsafe { DwmRegisterThumbnail(window, h(source), &mut handle) } >= 0).then_some(handle)
    }

    /// تصویر را با حفظ نسبت وسط کادر `[چپ، بالا، راست، پایین]` می‌گذارد.
    pub fn place_thumbnail(handle: isize, area: [i32; 4]) {
        unsafe {
            let mut size = SIZE { cx: 0, cy: 0 };
            if DwmQueryThumbnailSourceSize(handle, &mut size) < 0 || size.cx <= 0 || size.cy <= 0 {
                return;
            }
            let (w, h) = ((area[2] - area[0]) as f32, (area[3] - area[1]) as f32);
            let scale = (w / size.cx as f32).min(h / size.cy as f32);
            let (tw, th) = ((size.cx as f32 * scale) as i32, (size.cy as f32 * scale) as i32);
            let left = area[0] + (area[2] - area[0] - tw) / 2;
            let top = area[1] + (area[3] - area[1] - th) / 2;
            let mut p: DWM_THUMBNAIL_PROPERTIES = std::mem::zeroed();
            p.dwFlags = DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE | DWM_TNP_OPACITY;
            p.rcDestination = RECT { left, top, right: left + tw, bottom: top + th };
            p.opacity = 255;
            p.fVisible = 1;
            DwmUpdateThumbnailProperties(handle, &p);
        }
    }

    pub fn remove_thumbnail(handle: isize) {
        unsafe { DwmUnregisterThumbnail(handle) };
    }

    /// آیکون‌های خود ویندوز با کیفیت بالا (۳ = پوشه، ۳۱ = سطل زباله)
    /// آیکون نوع فایل فقط از روی پسوند (بدون خواندن خود فایل)
    pub fn type_icon(ext: &str) -> Option<ColorImage> {
        unsafe {
            let name = w(&format!("x.{ext}"));
            let mut info: SHFILEINFOW = std::mem::zeroed();
            SHGetFileInfoW(name.as_ptr(), windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_NORMAL, &mut info, std::mem::size_of::<SHFILEINFOW>() as u32, SHGFI_ICON | SHGFI_LARGEICON | SHGFI_USEFILEATTRIBUTES);
            if info.hIcon.is_null() {
                return None;
            }
            let image = pixels(info.hIcon, 32);
            DestroyIcon(info.hIcon);
            image
        }
    }

    pub fn stock_icon(id: i32) -> Option<ColorImage> {
        unsafe {
            let mut info: SHSTOCKICONINFO = std::mem::zeroed();
            info.cbSize = std::mem::size_of::<SHSTOCKICONINFO>() as u32;
            if SHGetStockIconInfo(id, SHGSI_ICONLOCATION, &mut info) < 0 {
                return None;
            }
            let mut icon: HICON = std::ptr::null_mut();
            let mut found = 0u32;
            PrivateExtractIconsW(info.szPath.as_ptr(), info.iIcon, 96, 96, &mut icon, &mut found, 1, 0);
            if icon.is_null() {
                return None;
            }
            let image = pixels(icon, 96);
            DestroyIcon(icon);
            image
        }
    }

    fn appbar(title: &str) -> APPBARDATA {
        let mut data: APPBARDATA = unsafe { std::mem::zeroed() };
        data.cbSize = std::mem::size_of::<APPBARDATA>() as u32;
        data.hWnd = own_window(title);
        data.uCallbackMessage = WM_APP + 1;
        data
    }

    /// جای Dock را از محیط کار کم می‌کند تا پنجره‌های تمام‌صفحه زیرش نروند.
    pub fn reserve(title: &str, edge: u8, thickness: i32, registered: &mut bool) {
        let mut data = appbar(title);
        if data.hWnd.is_null() {
            return;
        }
        unsafe {
            if thickness <= 0 {
                if *registered {
                    SHAppBarMessage(ABM_REMOVE, &mut data);
                    *registered = false;
                }
                return;
            }
            if !*registered {
                SHAppBarMessage(ABM_NEW, &mut data);
                *registered = true;
            }
            let (sw, sh) = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
            data.uEdge = match edge { 1 => ABE_TOP, 2 => ABE_LEFT, 3 => ABE_RIGHT, _ => ABE_BOTTOM };
            data.rc = match edge {
                1 => RECT { left: 0, top: 0, right: sw, bottom: thickness },
                2 => RECT { left: 0, top: 0, right: thickness, bottom: sh },
                3 => RECT { left: sw - thickness, top: 0, right: sw, bottom: sh },
                _ => RECT { left: 0, top: sh - thickness, right: sw, bottom: sh },
            };
            // ویندوز جای خالی کنار Taskbar را پیشنهاد می‌دهد
            SHAppBarMessage(ABM_QUERYPOS, &mut data);
            match edge {
                1 => data.rc.bottom = data.rc.top + thickness,
                2 => data.rc.right = data.rc.left + thickness,
                3 => data.rc.left = data.rc.right - thickness,
                _ => data.rc.top = data.rc.bottom - thickness,
            }
            SHAppBarMessage(ABM_SETPOS, &mut data);
        }
    }

    fn key(vk: u16, up: bool) -> INPUT {
        INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, wScan: 0, dwFlags: if up { KEYEVENTF_KEYUP } else { 0 }, time: 0, dwExtraInfo: 0 } } }
    }

    /// کلیدهای پخش و صدای صفحه‌کلید
    pub fn tap(vk: u16) {
        let keys = [key(vk, false), key(vk, true)];
        unsafe { SendInput(2, keys.as_ptr(), std::mem::size_of::<INPUT>() as i32) };
    }

    /// کلید Win (با حرف دلخواه) را می‌زند.
    pub fn win_key(with: Option<u8>) {
        let mut keys = vec![key(VK_LWIN, false)];
        if let Some(c) = with {
            keys.extend([key(c as u16, false), key(c as u16, true)]);
        }
        keys.push(key(VK_LWIN, true));
        unsafe { SendInput(keys.len() as u32, keys.as_ptr(), std::mem::size_of::<INPUT>() as i32) };
    }

    /// (درصد، وصل به برق)
    pub fn battery() -> Option<(u8, bool)> {
        let mut s: SYSTEM_POWER_STATUS = unsafe { std::mem::zeroed() };
        (unsafe { GetSystemPowerStatus(&mut s) } != 0 && s.BatteryLifePercent <= 100 && s.BatteryFlag & 128 == 0).then_some((s.BatteryLifePercent, s.ACLineStatus == 1))
    }

    pub fn icon(path: &Path) -> Option<ColorImage> {
        const SIZE: i32 = 96;
        unsafe {
            let name = wide(path.as_os_str());
            let mut icon: HICON = std::ptr::null_mut();
            let mut id = 0u32;
            let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase());
            if matches!(ext.as_deref(), Some("exe" | "dll" | "ico")) {
                PrivateExtractIconsW(name.as_ptr(), 0, SIZE, SIZE, &mut icon, &mut id, 1, 0);
            }
            // برنامه‌های Store مسیر فایل ندارند
            if icon.is_null() && path.to_string_lossy().starts_with("shell:") {
                let mut id_list = std::ptr::null_mut();
                if SHParseDisplayName(name.as_ptr(), std::ptr::null_mut(), &mut id_list, 0, std::ptr::null_mut()) >= 0 && !id_list.is_null() {
                    let mut info: SHFILEINFOW = std::mem::zeroed();
                    SHGetFileInfoW(id_list as *const u16, 0, &mut info, std::mem::size_of::<SHFILEINFOW>() as u32, SHGFI_PIDL | SHGFI_ICON | SHGFI_LARGEICON);
                    icon = info.hIcon;
                    ILFree(id_list);
                }
            }
            if icon.is_null() {
                let mut info: SHFILEINFOW = std::mem::zeroed();
                SHGetFileInfoW(name.as_ptr(), 0, &mut info, std::mem::size_of::<SHFILEINFOW>() as u32, SHGFI_ICON | SHGFI_LARGEICON);
                icon = info.hIcon;
            }
            if icon.is_null() {
                return None;
            }
            let image = pixels(icon, SIZE);
            DestroyIcon(icon);
            image
        }
    }

    unsafe fn pixels(icon: HICON, size: i32) -> Option<ColorImage> {
        unsafe {
            let screen = GetDC(std::ptr::null_mut());
            let dc = CreateCompatibleDC(screen);
            let mut info: BITMAPINFO = std::mem::zeroed();
            info.bmiHeader = BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: size, biHeight: -size, biPlanes: 1, biBitCount: 32, ..std::mem::zeroed() };
            let mut bits = std::ptr::null_mut();
            let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
            let mut image = None;
            if !bitmap.is_null() {
                let old = SelectObject(dc, bitmap);
                if DrawIconEx(dc, 0, 0, icon, size, size, 0, std::ptr::null_mut(), DI_NORMAL) != 0 {
                    GdiFlush();
                    let data = std::slice::from_raw_parts(bits as *const u8, (size * size * 4) as usize);
                    let opaque = data.chunks_exact(4).all(|p| p[3] == 0);
                    let rgba: Vec<u8> = data.chunks_exact(4).flat_map(|p| {
                        let a = if opaque && (p[0] | p[1] | p[2]) != 0 { 255 } else { p[3] };
                        [p[2], p[1], p[0], a]
                    }).collect();
                    image = Some(ColorImage::from_rgba_premultiplied([size as usize; 2], &rgba));
                }
                SelectObject(dc, old);
                DeleteObject(bitmap);
            }
            DeleteDC(dc);
            ReleaseDC(std::ptr::null_mut(), screen);
            image
        }
    }

    /// `false` اگر Dock دیگری باز باشد. دسته‌ی mutex تا پایان برنامه باز می‌ماند.
    pub fn single_instance(name: &str) -> bool {
        unsafe {
            let handle = CreateMutexW(std::ptr::null(), 0, w(name).as_ptr());
            !handle.is_null() && GetLastError() != ERROR_ALREADY_EXISTS
        }
    }

    /// صبر می‌کند تا Dock تمام شود (حتی با کرش) و Taskbar را برمی‌گرداند.
    pub fn watch(pid: u32) {
        unsafe {
            let process = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
            if !process.is_null() {
                WaitForSingleObject(process, INFINITE);
                CloseHandle(process);
            }
        }
        taskbar(true);
    }
}

#[cfg(not(windows))]
mod imp {
    use super::*;
    /// برای آزمودن ظاهر روی لینوکس: `FM_FAKE_WINDOWS=مسیر1,مسیر2`
    pub fn windows() -> Vec<Win> {
        let fake = if cfg!(debug_assertions) { std::env::var("FM_FAKE_WINDOWS").unwrap_or_default() } else { String::new() };
        fake.split(',').filter(|s| !s.is_empty()).enumerate().map(|(i, s)| Win { hwnd: i as isize + 1, title: format!("{s} - window"), exe: s.into() }).collect()
    }
    pub fn client_origin(_: &str) -> Option<(f32, f32)> {
        None
    }
    pub fn set_shape(_: &str, _: &[[i32; 5]]) {}
    pub fn fullscreen() -> bool {
        false
    }
    pub fn mouse_down() -> bool {
        false
    }
    pub fn is_open(_: &str) -> bool {
        false
    }
    pub fn allow_any_foreground() {}
    pub fn hidden_below(_: &str, _: Option<i32>) -> f32 {
        0.0
    }
    pub fn outside_app() -> bool {
        false
    }
    pub fn drag_out(_: &str, _: &[PathBuf]) -> bool {
        false
    }
    pub fn thumbnail(_: &str, _: isize) -> Option<isize> {
        None
    }
    pub fn place_thumbnail(_: isize, _: [i32; 4]) {}
    pub fn remove_thumbnail(_: isize) {}
    pub fn type_icon(_: &str) -> Option<ColorImage> {
        None
    }
    pub fn stock_icon(_: i32) -> Option<ColorImage> {
        None
    }
    pub fn foreground() -> isize {
        0
    }
    pub fn activate(_: isize) {}
    pub fn minimize(_: isize) {}
    pub fn close(_: isize) {}
    pub fn cursor() -> Option<(f32, f32)> {
        None
    }
    pub fn taskbar(_: bool) {}
    pub fn taskbar_insets() -> [f32; 4] {
        [0.0; 4]
    }
    pub fn style_dock(_: &str) -> bool {
        true
    }
    pub fn reserve(_: &str, _: u8, _: i32, _: &mut bool) {}
    pub fn tap(_: u16) {}
    pub fn win_key(_: Option<u8>) {}
    pub fn battery() -> Option<(u8, bool)> {
        None
    }
    pub fn icon(_: &Path) -> Option<ColorImage> {
        None
    }
    pub fn single_instance(_: &str) -> bool {
        true
    }
    pub fn watch(_: u32) {}
}

pub use imp::*;

/// مقصد یک میانبر ‎.lnk‎ (برای تشخیص این‌که برنامه‌اش باز است).
pub fn lnk_target(data: &[u8]) -> Option<PathBuf> {
    let u16_at = |i: usize| Some(u16::from_le_bytes(data.get(i..i + 2)?.try_into().ok()?) as usize);
    let u32_at = |i: usize| Some(u32::from_le_bytes(data.get(i..i + 4)?.try_into().ok()?) as usize);
    if u32_at(0)? != 0x4c {
        return None;
    }
    let flags = u32_at(0x14)?;
    let mut at = 0x4c;
    if flags & 1 != 0 {
        at += 2 + u16_at(at)?;
    }
    if flags & 2 == 0 || u32_at(at + 8)? & 1 == 0 {
        return None;
    }
    let text = data.get(at + u32_at(at + 16)?..)?;
    let end = text.iter().position(|b| *b == 0)?;
    (end > 0).then(|| PathBuf::from(String::from_utf8_lossy(&text[..end]).into_owned()))
}

#[cfg(test)]
mod tests {
    #[test]
    fn reads_shortcut_target() {
        let mut d = vec![0u8; 0x4c];
        d[0] = 0x4c;
        d[0x14] = 2;
        for v in [0u32, 28, 1, 0, 28, 0, 0] {
            d.extend(v.to_le_bytes());
        }
        d.extend(b"C:\\a\\app.exe\0");
        assert_eq!(super::lnk_target(&d), Some("C:\\a\\app.exe".into()));
        assert_eq!(super::lnk_target(&d[..50]), None);
    }
}
