//! aiscouter login gateway: runs the vendors' official login CLIs under a
//! pseudo-terminal on the account volumes and bridges them to the hub, so an
//! account can be logged in from the dashboard. The CLI runs in a private temp
//! directory; the gateway copies only the credential file, as opaque bytes (never
//! parsed, logged or forwarded), into the account volume.

#[cfg(not(unix))]
compile_error!("aiscouter-gateway needs a Unix pty");

pub mod hub;
pub mod launch;
pub mod pty;
pub mod redact;
pub mod runner;
pub mod session;
pub mod terminal;
pub mod text;
