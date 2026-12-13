#[cfg(windows)]
pub fn write_text(text: &str) -> Result<(), String> {
    use std::{ffi::c_void, ptr, thread::sleep, time::Duration};

    type Handle = isize;
    type Bool = i32;
    type Uint = u32;

    const CF_UNICODETEXT: Uint = 13;
    const GMEM_MOVEABLE: Uint = 0x0002;

    #[link(name = "user32")]
    unsafe extern "system" {
        fn OpenClipboard(hwnd_new_owner: Handle) -> Bool;
        fn EmptyClipboard() -> Bool;
        fn SetClipboardData(format: Uint, mem: Handle) -> Handle;
        fn CloseClipboard() -> Bool;
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GlobalAlloc(flags: Uint, bytes: usize) -> Handle;
        fn GlobalLock(mem: Handle) -> *mut c_void;
        fn GlobalUnlock(mem: Handle) -> Bool;
        fn GlobalFree(mem: Handle) -> Handle;
    }

    let utf16: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let byte_len = utf16.len().saturating_mul(std::mem::size_of::<u16>());

    let mut opened = false;
    for _ in 0..5 {
        if unsafe { OpenClipboard(0) } != 0 {
            opened = true;
            break;
        }
        sleep(Duration::from_millis(15));
    }
    if !opened {
        return Err("剪贴板正被其他程序占用，请稍后重试".into());
    }

    struct ClipboardGuard;
    impl Drop for ClipboardGuard {
        fn drop(&mut self) {
            unsafe {
                CloseClipboard();
            }
        }
    }
    let _guard = ClipboardGuard;

    if unsafe { EmptyClipboard() } == 0 {
        return Err("清空系统剪贴板失败".into());
    }

    let hmem = unsafe { GlobalAlloc(GMEM_MOVEABLE, byte_len) };
    if hmem == 0 {
        return Err("分配剪贴板内存失败".into());
    }

    let locked = unsafe { GlobalLock(hmem) };
    if locked.is_null() {
        unsafe {
            GlobalFree(hmem);
        }
        return Err("锁定剪贴板内存失败".into());
    }

    // SAFETY: `hmem` was allocated with `byte_len` bytes, which equals `utf16.len() * 2`.
    unsafe {
        ptr::copy_nonoverlapping(utf16.as_ptr(), locked.cast::<u16>(), utf16.len());
        GlobalUnlock(hmem);
    }

    if unsafe { SetClipboardData(CF_UNICODETEXT, hmem) } == 0 {
        unsafe {
            GlobalFree(hmem);
        }
        return Err("写入系统剪贴板失败".into());
    }

    Ok(())
}

#[cfg(not(windows))]
pub fn write_text(_text: &str) -> Result<(), String> {
    Err("当前平台不支持系统剪贴板".into())
}
