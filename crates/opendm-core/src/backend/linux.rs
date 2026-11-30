//! Linux backend: the kernel's `i2c-dev` interface.
//!
//! Every DRM connector with a DDC channel has an I2C bus, reachable as
//! `/dev/i2c-N` once the `i2c-dev` module is loaded. The user needs read and
//! write access to those nodes (usually membership of the `i2c` group).

use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Read, Write};
use std::os::fd::AsRawFd;
use std::path::Path;

use super::Transport;
use crate::display::{Display, DisplayInfo};
use crate::edid::Edid;
use crate::proto::{HOST_ADDRESS, I2C_ADDRESS};
use crate::{Error, Result};

/// `ioctl` request that sets the peer address for later reads and writes.
const I2C_SLAVE: libc::c_ulong = 0x0703;
const DRM: &str = "/sys/class/drm";
/// Built-in panels have no DDC/CI.
const INTERNAL: [&str; 3] = ["eDP", "LVDS", "DSI"];

struct I2cDev(File);

impl Transport for I2cDev {
    fn write(&mut self, data: &[u8]) -> Result<()> {
        // One write() is one I2C transaction, so the message must go whole.
        let mut message = Vec::with_capacity(data.len() + 1);
        message.push(HOST_ADDRESS);
        message.extend_from_slice(data);
        match self.0.write(&message) {
            Ok(n) if n == message.len() => Ok(()),
            Ok(_) => Err(Error::Io("short I2C write".into())),
            Err(e) => Err(Error::Io(format!("I2C write failed: {e}"))),
        }
    }

    fn read(&mut self, buf: &mut [u8]) -> Result<()> {
        match self.0.read(buf) {
            Ok(n) if n == buf.len() => Ok(()),
            Ok(_) => Err(Error::Io("short I2C read".into())),
            Err(e) => Err(Error::Io(format!("I2C read failed: {e}"))),
        }
    }
}

/// The I2C bus number behind a DRM connector, if it has one.
fn bus_number(connector: &Path) -> Option<u32> {
    let number = |name: &str| name.strip_prefix("i2c-")?.parse().ok();
    // HDMI/DVI: a `ddc` symlink to the adapter. DisplayPort: the AUX
    // channel's adapter is a child directory named `i2c-N`.
    if let Ok(target) = fs::read_link(connector.join("ddc")) {
        if let Some(n) = target.file_name().and_then(|f| f.to_str()).and_then(number) {
            return Some(n);
        }
    }
    fs::read_dir(connector)
        .ok()?
        .flatten()
        .find_map(|entry| entry.file_name().to_str().and_then(number))
}

fn open(bus: u32) -> std::io::Result<I2cDev> {
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .open(format!("/dev/i2c-{bus}"))?;
    // SAFETY: `file` is an open descriptor, and I2C_SLAVE takes the address
    // by value.
    let status = unsafe {
        libc::ioctl(
            file.as_raw_fd(),
            I2C_SLAVE as _,
            libc::c_ulong::from(I2C_ADDRESS),
        )
    };
    if status < 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(I2cDev(file))
}

pub fn enumerate() -> Result<Vec<Display>> {
    let mut connectors: Vec<_> = fs::read_dir(DRM)
        .map_err(|e| Error::Io(format!("can't read {DRM}: {e}")))?
        .flatten()
        .map(|entry| entry.path())
        .collect();
    connectors.sort();

    let mut displays = Vec::new();
    let mut blocked = None;
    for connector in connectors {
        // Connector directories are named like `card0-DP-1`.
        let Some(port) = connector
            .file_name()
            .and_then(|n| n.to_str())
            .and_then(|n| n.split_once('-'))
            .map(|(_, port)| port.to_string())
        else {
            continue;
        };
        if INTERNAL.iter().any(|kind| port.starts_with(kind)) {
            continue;
        }
        let connected =
            fs::read_to_string(connector.join("status")).is_ok_and(|s| s.trim() == "connected");
        if !connected {
            continue;
        }
        let Some(bus) = bus_number(&connector) else {
            continue;
        };
        let device = match open(bus) {
            Ok(device) => device,
            Err(e) => {
                blocked = Some((bus, e));
                continue;
            }
        };

        let edid = fs::read(connector.join("edid"))
            .ok()
            .and_then(|bytes| Edid::parse(&bytes));
        let info = match edid {
            Some(edid) => DisplayInfo::from_edid(edid, &port),
            None => DisplayInfo {
                id: port.clone(),
                name: format!("Display on {port}"),
                manufacturer: None,
                serial: None,
            },
        };
        displays.push(Display::from_transport(info, device));
    }

    // Finding nothing because of permissions deserves a better message
    // than "no displays".
    match blocked {
        Some((bus, e)) if displays.is_empty() => Err(Error::Io(match e.kind() {
            ErrorKind::NotFound => {
                format!("/dev/i2c-{bus} doesn't exist; load the i2c-dev kernel module (sudo modprobe i2c-dev)")
            }
            ErrorKind::PermissionDenied => {
                format!("no permission to open /dev/i2c-{bus}; add your user to the i2c group")
            }
            _ => format!("can't open /dev/i2c-{bus}: {e}"),
        })),
        _ => Ok(displays),
    }
}
