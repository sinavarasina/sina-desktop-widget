//! Volatile memory zeroization and redacted secret wrappers.

use std::fmt;
use std::sync::atomic::{Ordering, compiler_fence};

/// Overwrites every byte of `s` with `0u8` via volatile writes so the compiler cannot elide
/// clearing sensitive strings (passwords, passphrases, API tokens), then releases capacity.
pub fn zeroize_string(s: &mut String) {
    // SAFETY: Overwriting UTF-8 bytes with ASCII NUL (`0u8`) maintains valid UTF-8 invariants.
    let bytes = unsafe { s.as_bytes_mut() };
    zeroize_slice(bytes);
    s.clear();
    s.shrink_to(0);
}

/// Overwrites every byte of `buf` via volatile writes and releases capacity.
pub fn zeroize_bytes(buf: &mut Vec<u8>) {
    zeroize_slice(buf.as_mut_slice());
    buf.clear();
    buf.shrink_to(0);
}

fn zeroize_slice(bytes: &mut [u8]) {
    for byte in bytes {
        // SAFETY: `byte` is a valid, aligned, uniquely borrowed mutable reference.
        unsafe { std::ptr::write_volatile(byte, 0) };
    }
    compiler_fence(Ordering::SeqCst);
}

/// Owned sensitive string that redacts itself in `Debug` and volatile-zeroizes on `Drop`.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct SecretString(String);

impl SecretString {
    #[must_use]
    pub fn new(inner: String) -> Self {
        Self(inner)
    }

    #[must_use]
    pub fn expose(&self) -> &str {
        &self.0
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn clear(&mut self) {
        zeroize_string(&mut self.0);
    }
}

impl fmt::Debug for SecretString {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SecretString(<redacted>)")
    }
}

impl Drop for SecretString {
    fn drop(&mut self) {
        zeroize_string(&mut self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secret_string_redacts_debug_and_zeroizes() {
        let mut s = String::from("super-secret-token");
        zeroize_string(&mut s);
        assert!(s.is_empty());
        assert_eq!(s.capacity(), 0);

        let secret = SecretString::new(String::from("hunter2"));
        assert_eq!(format!("{secret:?}"), "SecretString(<redacted>)");
        assert_eq!(secret.expose(), "hunter2");
    }
}
