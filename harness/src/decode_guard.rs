//! Stand-in for the app's media limits, which need the GIF and WebP decoders
//! this harness leaves out. The real module has its own tests.

pub fn guarded<T>(decode: impl FnOnce() -> T) -> Option<T> {
    Some(decode())
}

pub fn picture_file_fits(_path: &std::path::Path) -> bool {
    true
}

pub fn picture<T>(decode: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    decode()
}
