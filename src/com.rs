//! فراخوانی مستقیم توابع COM از روی vtable، بدون کتابخانه‌ی اضافه.
use std::ffi::c_void;
use windows_sys::core::GUID;

/// یک شیء COM که هنگام رها شدن خودش Release می‌شود.
pub struct Com(pub *mut c_void);

impl Com {
    /// تابع شماره‌ی `index` در vtable. نوع `T` باید دقیقاً امضای همان تابع باشد.
    pub unsafe fn method<T: Copy>(&self, index: usize) -> T {
        unsafe {
            let table = *(self.0 as *const *const *const c_void);
            std::mem::transmute_copy(&*table.add(index))
        }
    }

    /// `IShellItem::BindToHandler`
    pub unsafe fn bind(&self, handler: u128, iid: u128) -> Option<Com> {
        type Bind = unsafe extern "system" fn(*mut c_void, *mut c_void, *const GUID, *const GUID, *mut *mut c_void) -> i32;
        let mut out = std::ptr::null_mut();
        let code = unsafe { self.method::<Bind>(3)(self.0, std::ptr::null_mut(), &GUID::from_u128(handler), &GUID::from_u128(iid), &mut out) };
        (code >= 0 && !out.is_null()).then(|| Com(out))
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        type Release = unsafe extern "system" fn(*mut c_void) -> u32;
        unsafe { self.method::<Release>(2)(self.0) };
    }
}
