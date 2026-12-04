//! Local stream transport seam for the daemon IPC socket.
//!
//! The wire protocol in [`super`] is byte-oriented and identical on every
//! host; only the local endpoint differs. Unix targets (Linux, macOS, BSD) use
//! an `AF_UNIX` stream. A Windows build adds a same-user named-pipe or
//! loopback implementation in this module without changing the protocol
//! codecs, `daemon.rs`, the model, or the UI.
//!
//! Platform code stays here: the UI must never mention `UnixStream`, `$HOME`,
//! or `sockaddr_un`.

use std::io::{Read, Write};

#[cfg(unix)]
mod unix;
#[cfg(not(unix))]
mod unsupported;

#[cfg(unix)]
pub(crate) use unix::{connect, socket_path};
#[cfg(not(unix))]
pub(crate) use unsupported::{connect, socket_path};

/// A connected byte stream to the local daemon.
///
/// The trait keeps [`super::IpcClient`] generic over the endpoint: the client
/// only needs ordered reads/writes, and the platform module owns connection
/// setup, timeouts, and path rules.
pub(crate) trait Transport: Read + Write + Send {}

impl<T: Read + Write + Send> Transport for T {}

/// Boxed endpoint used by [`super::IpcClient`].
pub(crate) type Stream = Box<dyn Transport>;
