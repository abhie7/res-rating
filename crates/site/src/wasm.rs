//! The doorway between JavaScript and `save`: text is passed as a pointer and a length.

/// Reserves room for JavaScript to write a request into.
#[unsafe(no_mangle)]
pub extern "C" fn reserve(len: usize) -> *mut u8 {
    Box::into_raw(vec![0u8; len].into_boxed_slice()).cast()
}

/// Takes a request written into `reserve(len)` and returns the address of the reply: its
/// length as four little-endian bytes, then the text. The page is left right after a save,
/// so the reply is never freed.
///
/// # Safety
/// `ptr` must come from `reserve(len)` and be used only once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn save(ptr: *mut u8, len: usize) -> *const u8 {
    let request = unsafe { Box::from_raw(std::ptr::slice_from_raw_parts_mut(ptr, len)) };
    let reply = crate::save(&String::from_utf8_lossy(&request));
    let mut out = (reply.len() as u32).to_le_bytes().to_vec();
    out.extend(reply.bytes());
    Box::leak(out.into_boxed_slice()).as_ptr()
}
