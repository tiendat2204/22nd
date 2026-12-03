//! A fixed-capacity byte buffer that is overwritten with zeros when dropped. It never
//! reallocates (so no stale copies are left behind by growth) and has no `Debug`/`Display`.

use std::io::Read;
use std::sync::atomic::{compiler_fence, Ordering};

pub(crate) struct SecretBuf {
    buf: Vec<u8>,
    len: usize,
}

impl SecretBuf {
    /// Allocates `cap` zeroed bytes up front.
    pub(crate) fn with_capacity(cap: usize) -> SecretBuf {
        SecretBuf {
            buf: vec![0; cap],
            len: 0,
        }
    }

    pub(crate) fn as_bytes(&self) -> &[u8] {
        &self.buf[..self.len]
    }

    /// Appends `bytes`; `Err` (nothing appended) when it would exceed the capacity.
    pub(crate) fn push(&mut self, bytes: &[u8]) -> Result<(), ()> {
        let end = self.len.checked_add(bytes.len()).ok_or(())?;
        if end > self.buf.len() {
            return Err(());
        }
        self.buf[self.len..end].copy_from_slice(bytes);
        self.len = end;
        Ok(())
    }

    /// Reads `r` to EOF straight into the buffer. Returns `false` when the input did not fit
    /// (the rest is left unread).
    pub(crate) fn read_from(&mut self, r: &mut impl Read) -> bool {
        loop {
            if self.len == self.buf.len() {
                let mut probe = [0u8; 1];
                return matches!(r.read(&mut probe), Ok(0));
            }
            match r.read(&mut self.buf[self.len..]) {
                Ok(0) => return true,
                Ok(n) => self.len += n,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(_) => return true,
            }
        }
    }
}

impl SecretBuf {
    /// Overwrites the whole allocation with zeros (volatile, so it is not optimised away).
    fn wipe(&mut self) {
        for b in self.buf.iter_mut() {
            // SAFETY: `b` is a valid, exclusive reference into our own allocation.
            unsafe { std::ptr::write_volatile(b, 0) };
        }
        compiler_fence(Ordering::SeqCst);
        self.len = 0;
    }
}

impl Drop for SecretBuf {
    fn drop(&mut self) {
        self.wipe();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn push_respects_capacity() {
        let mut s = SecretBuf::with_capacity(4);
        assert!(s.push(b"ab").is_ok());
        assert!(s.push(b"cde").is_err());
        assert_eq!(s.as_bytes(), b"ab");
        assert!(s.push(b"cd").is_ok());
        assert_eq!(s.as_bytes(), b"abcd");
    }

    #[test]
    fn read_from_detects_overflow() {
        let mut s = SecretBuf::with_capacity(3);
        assert!(s.read_from(&mut &b"abc"[..]));
        assert_eq!(s.as_bytes(), b"abc");
        let mut s = SecretBuf::with_capacity(3);
        assert!(!s.read_from(&mut &b"abcd"[..]));
    }

    #[test]
    fn wipe_zeroes_the_allocation() {
        let mut s = SecretBuf::with_capacity(8);
        s.push(b"secret!!").unwrap();
        s.wipe();
        assert_eq!(s.as_bytes(), b"");
        assert_eq!(s.buf, vec![0u8; 8]);
    }
}
