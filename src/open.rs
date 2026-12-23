//! Opening a file that may be anything: a FIFO's open waits for a writer and a link leads elsewhere,
//! so `open(2)` is told not to. What was opened is the caller's to check, on the handle.

use std::fs::File;
use std::io;
use std::path::Path;

/// macOS and the BSDs, which share the values of `open(2)`'s flags.
const BSD: bool = cfg!(any(
    target_os = "macos",
    target_os = "ios",
    target_os = "freebsd",
    target_os = "openbsd",
    target_os = "netbsd",
    target_os = "dragonfly"
));
const LINUX: bool = cfg!(any(target_os = "linux", target_os = "android"));

/// `O_NONBLOCK` of `open(2)`: std does not name it and the program has no `libc` crate. Its value
/// is fixed by each system's ABI: 4 on macOS and the BSDs (macOS's checked by compiling
/// `O_NONBLOCK` against the macOS 27.2 SDK's `fcntl.h`), 0o4000 on Linux but on MIPS and SPARC
/// (checked by the FIFO test, which fails with the flag off). Spec 0001 §3b, "The walk". 0, no
/// flag, elsewhere: the check of the file's type before it is opened is all there is.
const O_NONBLOCK: i32 = if BSD {
    0x0004
} else if LINUX
    && !cfg!(any(
        target_arch = "mips",
        target_arch = "mips64",
        target_arch = "sparc",
        target_arch = "sparc64"
    ))
{
    0o4000
} else {
    0
};

/// `O_NOFOLLOW` of `open(2)`, as `O_NONBLOCK` above: 0x100 on macOS and the BSDs (macOS 27.2's
/// `fcntl.h`), and on Linux by processor (glibc's `bits/fcntl.h` of each; the link test fails with the
/// wrong one). 0, no flag, elsewhere: a caller looks the name up without following a link first.
const O_NOFOLLOW: i32 = if BSD {
    0x0100
} else if LINUX && cfg!(any(target_arch = "aarch64", target_arch = "arm")) {
    0o100_000
} else if LINUX
    && cfg!(any(
        target_arch = "x86_64",
        target_arch = "x86",
        target_arch = "riscv64"
    ))
{
    0o400_000
} else {
    0
};

/// `path` opened for reading, on unix with `O_NONBLOCK`.
pub(crate) fn open_without_waiting(path: &Path) -> io::Result<File> {
    open(path, O_NONBLOCK)
}

/// As [`open_without_waiting`], and a link at `path` itself is an error, not followed.
pub(crate) fn open_without_following(path: &Path) -> io::Result<File> {
    open(path, O_NONBLOCK | O_NOFOLLOW)
}

#[cfg(unix)]
fn open(path: &Path, flags: i32) -> io::Result<File> {
    use std::os::unix::fs::OpenOptionsExt;
    File::options().read(true).custom_flags(flags).open(path)
}

/// Elsewhere there are no such flags: `path` is opened as std opens it.
#[cfg(not(unix))]
fn open(path: &Path, _: i32) -> io::Result<File> {
    File::open(path)
}

#[cfg(all(test, unix))]
#[allow(clippy::unwrap_used)] // a test
mod tests {
    use super::*;

    /// The open alone, without a look-up before it: a name may become a link or a FIFO in between.
    #[test]
    fn a_link_is_not_opened_and_a_fifo_is_not_waited_for() {
        let dir = std::env::temp_dir().join(format!("mdi-open-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (file, link, fifo) = (dir.join("file"), dir.join("link"), dir.join("fifo"));
        std::fs::write(&file, b"x").unwrap();
        std::os::unix::fs::symlink(&file, &link).unwrap();
        let made = std::process::Command::new("mkfifo").arg(&fifo).status();
        assert!(made.unwrap().success());

        assert!(open_without_following(&file).is_ok());
        assert!(open_without_following(&link).is_err());
        assert!(open_without_waiting(&link).is_ok());
        let (tell, told) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let opened = open_without_following(&fifo).unwrap();
            tell.send(opened.metadata().unwrap().is_file()).unwrap();
        });
        let is_file = told.recv_timeout(std::time::Duration::from_secs(30));
        assert_eq!(is_file, Ok(false), "the open waited for a writer");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
