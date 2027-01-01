//! صدای اصلی ویندوز (Core Audio)، برای کنترل از خود Dock.
#[cfg(windows)]
mod imp {
    use crate::com::Com;
    use std::ffi::c_void;
    use windows_sys::{Win32::System::Com::*, core::GUID};

    type Get<T> = unsafe extern "system" fn(*mut c_void, *mut T) -> i32;

    fn endpoint() -> Option<Com> {
        const CLSID_ENUMERATOR: GUID = GUID::from_u128(0xBCDE0395_E52F_467C_8E3D_C4579291692E);
        const IID_ENUMERATOR: GUID = GUID::from_u128(0xA95664D2_9614_4F35_A746_DE8DB63617E6);
        const IID_VOLUME: GUID = GUID::from_u128(0x5CDF2C82_841E_4546_9722_0CF74078229A);
        type Default = unsafe extern "system" fn(*mut c_void, i32, i32, *mut *mut c_void) -> i32;
        type Activate = unsafe extern "system" fn(*mut c_void, *const GUID, u32, *const c_void, *mut *mut c_void) -> i32;
        unsafe {
            let mut raw = std::ptr::null_mut();
            if CoCreateInstance(&CLSID_ENUMERATOR, std::ptr::null_mut(), CLSCTX_ALL, &IID_ENUMERATOR, &mut raw) < 0 {
                return None;
            }
            let list = Com(raw);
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
    pub fn get() -> Option<(f32, bool)> {
        Some((0.6, false))
    }
    pub fn set(_: f32) {}
    pub fn set_mute(_: bool) {}
}

pub use imp::*;
