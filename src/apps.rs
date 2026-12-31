//! همه‌ی برنامه‌های نصب‌شده، همان فهرست Start ویندوز (شامل برنامه‌های Store که میانبر ندارند).

/// (نام، مقصدی که با `sys::open` اجرا می‌شود)
#[cfg(windows)]
pub fn installed() -> Vec<(String, String)> {
    use crate::com::Com;
    use std::ffi::c_void;
    use windows_sys::{
        Win32::{System::Com::*, UI::Shell::SHGetKnownFolderItem},
        core::GUID,
    };
    type Next = unsafe extern "system" fn(*mut c_void, u32, *mut *mut c_void, *mut u32) -> i32;
    type Name = unsafe extern "system" fn(*mut c_void, u32, *mut *mut u16) -> i32;

    unsafe fn name(item: &Com, kind: u32) -> Option<String> {
        unsafe {
            let mut text: *mut u16 = std::ptr::null_mut();
            if item.method::<Name>(5)(item.0, kind, &mut text) < 0 || text.is_null() {
                return None;
            }
            let length = (0..).take_while(|&i| *text.add(i) != 0).count();
            let out = String::from_utf16_lossy(std::slice::from_raw_parts(text, length));
            CoTaskMemFree(text.cast());
            Some(out)
        }
    }

    let mut out = vec![];
    unsafe {
        CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED as u32);
        let apps_folder = GUID::from_u128(0x1e87508d_89c2_42f0_8a7e_645a0f50ca58);
        let shell_item = GUID::from_u128(0x43826d1e_e718_42ee_bc55_a1e261c37bfe);
        let mut raw = std::ptr::null_mut();
        if SHGetKnownFolderItem(&apps_folder, 0, std::ptr::null_mut(), &shell_item, &mut raw) < 0 {
            return out;
        }
        let folder = Com(raw);
        // BHID_EnumItems ،IEnumShellItems
        let Some(list) = folder.bind(0x94f60519_2850_4924_aa5a_d15e84868039, 0x70629033_e363_4a28_a567_0db78006e6d7) else { return out };
        while out.len() < 2000 {
            let (mut raw, mut got) = (std::ptr::null_mut(), 0u32);
            if list.method::<Next>(3)(list.0, 1, &mut raw, &mut got) != 0 || got == 0 {
                break;
            }
            let item = Com(raw);
            // SIGDN_NORMALDISPLAY و SIGDN_PARENTRELATIVEPARSING
            if let (Some(title), Some(id)) = (name(&item, 0), name(&item, 0x8001_8001)) {
                out.push((title, format!(r"shell:AppsFolder\{id}")));
            }
        }
    }
    out
}

#[cfg(not(windows))]
pub fn installed() -> Vec<(String, String)> {
    vec![]
}
