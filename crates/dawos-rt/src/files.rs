//! Files of the kernel that are read without ever waiting for them.

use std::fs::{File, OpenOptions};
use std::io;
use std::os::fd::AsRawFd;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

/// Open `path` for reading so that a read with nothing to give returns
/// at once (`io::ErrorKind::WouldBlock`) instead of sleeping. For the
/// streams the kernel serves under `/sys/kernel/tracing`, read by a
/// thread that has other things to do.
pub fn open_without_waiting(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK)
        .open(path)
}

/// Take the lock of the kernel on the whole of `file`, without
/// waiting: `Ok(false)` when somebody else holds it. The lock lasts as
/// long as `file` is open, and the kernel lets go of it when the
/// process dies, however it dies: nothing is left to clean up.
pub fn lock_exclusive(file: &File) -> io::Result<bool> {
    crate::sys::lock_exclusive(file.as_raw_fd())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lock_is_held_by_one_open_file_until_it_is_closed() {
        let path = std::env::temp_dir().join(format!("dawos-rt-lock-{}", std::process::id()));
        let first = File::create(&path).expect("a file");
        let second = File::open(&path).expect("the same file");
        assert!(lock_exclusive(&first).expect("a lock"));
        // The one that holds it may ask again; another may not have it.
        assert!(lock_exclusive(&first).expect("a lock"));
        assert!(!lock_exclusive(&second).expect("an answer"));
        drop(first);
        assert!(lock_exclusive(&second).expect("a lock"));
        std::fs::remove_file(&path).expect("removed");
    }
}
