//! Per-OS access to displays.
//!
//! macOS and Linux expose the raw I2C bus, so they implement [`Transport`]
//! and share the protocol code in [`crate::ddc`]. Windows only offers
//! whole DDC/CI operations, so it implements [`Control`] directly.

use crate::display::Display;
use crate::proto::VcpValue;
use crate::Result;

mod demo;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;

/// Moves raw DDC/CI bytes to and from one display.
pub trait Transport: Send {
    /// Send a framed message. `data` starts at the length byte; the
    /// transport supplies the I2C address and the `0x51` source byte.
    fn write(&mut self, data: &[u8]) -> Result<()>;
    /// Fill `buf` with the display's reply, starting at its `0x6E` byte.
    fn read(&mut self, buf: &mut [u8]) -> Result<()>;
}

/// The DDC/CI operations everything above the backends is built on.
pub trait Control: Send {
    fn get_vcp(&mut self, code: u8) -> Result<VcpValue>;
    fn set_vcp(&mut self, code: u8, value: u16) -> Result<()>;
    fn capabilities_string(&mut self) -> Result<String>;
}

/// Find every connected display that can be reached over DDC/CI.
pub fn enumerate() -> Result<Vec<Display>> {
    if demo::enabled() {
        return Ok(demo::enumerate());
    }
    #[cfg(target_os = "macos")]
    return macos::enumerate();
    #[cfg(target_os = "linux")]
    return linux::enumerate();
    #[cfg(windows)]
    return windows::enumerate();

    #[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
    Err(crate::Error::UnsupportedPlatform)
}
