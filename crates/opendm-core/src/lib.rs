//! Monitor control over DDC/CI.
//!
//! The protocol, capability-string and EDID code is platform independent.
//! Each operating system supplies a [`Transport`] that moves raw DDC/CI
//! bytes to and from one display; everything else is shared.

pub mod backend;
pub mod caps;
pub mod ddc;
pub mod display;
pub mod edid;
pub mod proto;
pub mod vcp;

pub use backend::{enumerate, Control, Transport};
pub use caps::Capabilities;
pub use display::{Display, DisplayInfo};
pub use proto::VcpValue;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("monitor control is not implemented on this platform yet")]
    UnsupportedPlatform,
    #[error("I/O error talking to the display: {0}")]
    Io(String),
    #[error("malformed reply from the display: {0}")]
    Protocol(&'static str),
    #[error("the display does not support VCP feature 0x{0:02X}")]
    UnsupportedFeature(u8),
    #[error("could not parse the capability string: {0}")]
    Capabilities(&'static str),
}

pub type Result<T> = std::result::Result<T, Error>;
