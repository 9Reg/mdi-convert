//! Opening a file that may be anything: a FIFO's open waits for a writer, so `open(2)` is told not
//! to. What was opened is the caller's to check, on the handle.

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

/// `path` opened for reading, on unix with `O_NONBLOCK`.
pub(crate) fn open_without_waiting(path: &Path) -> io::Result<File> {
    open(path, O_NONBLOCK)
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
