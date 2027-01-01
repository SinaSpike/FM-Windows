//! صدای اصلی ویندوز (Core Audio)، برای کنترل از خود Dock.

/// یک خروجی صدا (بلندگو، هدفون، نمایشگر، …)
#[derive(Clone)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub current: bool,
}

#[cfg(windows)]
mod imp {
    use super::Device;
    use crate::com::Com;
    use std::ffi::c_void;
    use windows_sys::{Win32::System::Com::*, core::GUID};

    type Get<T> = unsafe extern "system" fn(*mut c_void, *mut T) -> i32;

    type Default = unsafe extern "system" fn(*mut c_void, i32, i32, *mut *mut c_void) -> i32;

    fn create(class: u128, iid: u128) -> Option<Com> {
        let mut raw = std::ptr::null_mut();
        let code = unsafe { CoCreateInstance(&GUID::from_u128(class), std::ptr::null_mut(), CLSCTX_ALL, &GUID::from_u128(iid), &mut raw) };
        (code >= 0 && !raw.is_null()).then(|| Com(raw))
    }

    fn enumerator() -> Option<Com> {
        create(0xBCDE0395_E52F_467C_8E3D_C4579291692E, 0xA95664D2_9614_4F35_A746_DE8DB63617E6)
    }

    /// رشته‌ای که COM داده را می‌خواند و حافظه‌اش را آزاد می‌کند.
    unsafe fn take(p: *mut u16) -> String {
        if p.is_null() {
            return String::new();
        }
        unsafe {
            let mut len = 0;
            while *p.add(len) != 0 {
                len += 1;
            }
            let text = String::from_utf16_lossy(std::slice::from_raw_parts(p, len));
            CoTaskMemFree(p.cast());
            text
        }
    }

    unsafe fn id_of(device: &Com) -> String {
        type Id = unsafe extern "system" fn(*mut c_void, *mut *mut u16) -> i32;
        let mut p = std::ptr::null_mut();
        unsafe {
            if device.method::<Id>(5)(device.0, &mut p) < 0 {
                return String::new();
            }
            take(p)
        }
    }

    /// نامی که خود ویندوز نشان می‌دهد (PKEY_Device_FriendlyName)
    unsafe fn name_of(device: &Com) -> Option<String> {
        #[repr(C)]
        struct Key {
            set: GUID,
            id: u32,
        }
        /// PROPVARIANT
        #[repr(C)]
        struct Value {
            kind: u16,
            reserved: [u16; 3],
            data: [usize; 2],
        }
        const LPWSTR: u16 = 31;
        type Open = unsafe extern "system" fn(*mut c_void, u32, *mut *mut c_void) -> i32;
        type Read = unsafe extern "system" fn(*mut c_void, *const Key, *mut Value) -> i32;
        let key = Key { set: GUID::from_u128(0xA45C254E_DF1C_4EFD_8020_67D146A850E0), id: 14 };
        let mut raw = std::ptr::null_mut();
        unsafe {
            if device.method::<Open>(4)(device.0, 0, &mut raw) < 0 {
                return None;
            }
            let store = Com(raw);
            let mut value = Value { kind: 0, reserved: [0; 3], data: [0; 2] };
            if store.method::<Read>(5)(store.0, &key, &mut value) < 0 || value.kind != LPWSTR {
                return None;
            }
            Some(take(value.data[0] as *mut u16))
        }
    }

    /// خروجی‌های فعال
    pub fn devices() -> Vec<Device> {
        type List = unsafe extern "system" fn(*mut c_void, i32, u32, *mut *mut c_void) -> i32;
        type Count = unsafe extern "system" fn(*mut c_void, *mut u32) -> i32;
        type Item = unsafe extern "system" fn(*mut c_void, u32, *mut *mut c_void) -> i32;
        const ACTIVE: u32 = 1;
        let mut found = vec![];
        let Some(list) = enumerator() else { return found };
        unsafe {
            let mut raw = std::ptr::null_mut();
            let current = if list.method::<Default>(4)(list.0, 0, 1, &mut raw) >= 0 { id_of(&Com(raw)) } else { String::new() };
            let mut raw = std::ptr::null_mut();
            if list.method::<List>(3)(list.0, 0, ACTIVE, &mut raw) < 0 {
                return found;
            }
            let all = Com(raw);
            let mut count = 0;
            if all.method::<Count>(3)(all.0, &mut count) < 0 {
                return found;
            }
            for i in 0..count {
                let mut raw = std::ptr::null_mut();
                if all.method::<Item>(4)(all.0, i, &mut raw) < 0 {
                    continue;
                }
                let device = Com(raw);
                let id = id_of(&device);
                if !id.is_empty() {
                    let name = name_of(&device).unwrap_or_else(|| format!("Output {}", i + 1));
                    found.push(Device { current: id == current, id, name });
                }
            }
        }
        found
    }

    /// خروجی پیش‌فرض ویندوز را عوض می‌کند. مایکروسافت برای این کار تابع رسمی ندارد؛
    /// از رابط IPolicyConfig استفاده می‌شود که برنامه‌های تعویض صدا هم به کار می‌برند.
    pub fn set_default(id: &str) {
        type Set = unsafe extern "system" fn(*mut c_void, *const u16, i32) -> i32;
        let Some(policy) = create(0x870AF99C_171D_4F9E_AF0D_E63DF40C2BC9, 0xF8679F50_850A_41CF_9C72_430F290290C8) else { return };
        let wide: Vec<u16> = id.encode_utf16().chain([0]).collect();
        // سه نقش: عمومی، چندرسانه‌ای، تماس
        for role in 0..3 {
            unsafe { policy.method::<Set>(13)(policy.0, wide.as_ptr(), role) };
        }
    }

    fn endpoint() -> Option<Com> {
        const IID_VOLUME: GUID = GUID::from_u128(0x5CDF2C82_841E_4546_9722_0CF74078229A);
        type Activate = unsafe extern "system" fn(*mut c_void, *const GUID, u32, *const c_void, *mut *mut c_void) -> i32;
        unsafe {
            let list = enumerator()?;
            let mut raw = std::ptr::null_mut();
            // خروجی، کاربرد چندرسانه‌ای
            if list.method::<Default>(4)(list.0, 0, 1, &mut raw) < 0 {
                return None;
            }
            let device = Com(raw);
            let mut raw = std::ptr::null_mut();
            if device.method::<Activate>(3)(device.0, &IID_VOLUME, CLSCTX_ALL, std::ptr::null(), &mut raw) < 0 {
                return None;
            }
            Some(Com(raw))
        }
    }

    /// (بلندی ۰ تا ۱، بی‌صدا)
    pub fn get() -> Option<(f32, bool)> {
        let v = endpoint()?;
        let (mut level, mut mute) = (0.0f32, 0i32);
        unsafe {
            if v.method::<Get<f32>>(9)(v.0, &mut level) < 0 || v.method::<Get<i32>>(15)(v.0, &mut mute) < 0 {
                return None;
            }
        }
        Some((level, mute != 0))
    }

    pub fn set(level: f32) {
        type Set = unsafe extern "system" fn(*mut c_void, f32, *const GUID) -> i32;
        if let Some(v) = endpoint() {
            unsafe { v.method::<Set>(7)(v.0, level.clamp(0.0, 1.0), std::ptr::null()) };
        }
    }

    pub fn set_mute(mute: bool) {
        type Set = unsafe extern "system" fn(*mut c_void, i32, *const GUID) -> i32;
        if let Some(v) = endpoint() {
            unsafe { v.method::<Set>(14)(v.0, mute as i32, std::ptr::null()) };
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use super::Device;
    pub fn devices() -> Vec<Device> {
        ["Speakers (Realtek High Definition Audio)", "Headphones (WH-1000XM4)"].iter().enumerate().map(|(i, n)| Device { id: i.to_string(), name: n.to_string(), current: i == 0 }).collect()
    }
    pub fn set_default(_: &str) {}
    pub fn get() -> Option<(f32, bool)> {
        Some((0.6, false))
    }
    pub fn set(_: f32) {}
    pub fn set_mute(_: bool) {}
}

pub use imp::*;
