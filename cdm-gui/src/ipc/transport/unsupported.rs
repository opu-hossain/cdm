//! Endpoint placeholder for targets without a local transport yet.
//!
//! Windows will gain a same-user named-pipe or loopback implementation here.
//! Until it does, connecting fails with an explicit `Unsupported` error so the
//! UI shows the offline state instead of pretending the daemon is present.
//! Keeping the stub in this module means the protocol codecs and UI compile
//! unchanged on a future Windows build.

use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use super::Stream;

const MESSAGE: &str = "the cdm daemon transport is not implemented on this platform";

pub(crate) fn connect(_path: &Path, _timeout: Duration) -> io::Result<Stream> {
    Err(io::Error::new(io::ErrorKind::Unsupported, MESSAGE))
}

pub(crate) fn socket_path() -> io::Result<PathBuf> {
    Err(io::Error::new(io::ErrorKind::Unsupported, MESSAGE))
}
