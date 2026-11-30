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
const I2C_DEVICES: &str = "/sys/bus/i2c/devices";
/// I2C address of the EDID EEPROM on every DDC bus.
const EDID_ADDRESS: u8 = 0x50;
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

/// Open a bus with reads and writes addressed to `address`.
fn open_at(bus: u32, address: u8) -> std::io::Result<File> {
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
            libc::c_ulong::from(address),
        )
    };
    if status < 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(file)
}

fn open(bus: u32) -> std::io::Result<I2cDev> {
    open_at(bus, I2C_ADDRESS).map(I2cDev)
}

/// Whether a bus with this adapter name could be a display's DDC channel.
/// SMBus and SoC-internal buses never are, and poking at them risks
/// disturbing whatever does live there. The list is ddcutil's.
fn could_be_display_bus(adapter_name: &str) -> bool {
    const NOT_DISPLAYS: [&str; 5] = ["SMBus", "soc:i2cdsi", "smu", "mac-io", "u4"];
    let name = adapter_name.trim();
    !NOT_DISPLAYS.iter().any(|prefix| name.starts_with(prefix))
}

/// Read a display's EDID straight off its DDC bus (the EEPROM at 0x50).
fn read_edid(bus: u32) -> std::io::Result<Option<Edid>> {
    let mut eeprom = open_at(bus, EDID_ADDRESS)?;
    let mut block = [0u8; 128];
    // Set the read offset to 0, then read the base block.
    let found = eeprom.write(&[0]).is_ok() && eeprom.read(&mut block).is_ok_and(|n| n == 128);
    Ok(if found { Edid::parse(&block) } else { None })
}

/// Every I2C bus the kernel knows, as (number, adapter name).
fn all_buses() -> Vec<(u32, String)> {
    let mut buses: Vec<(u32, String)> = fs::read_dir(I2C_DEVICES)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let number = entry
                .file_name()
                .to_str()?
                .strip_prefix("i2c-")?
                .parse()
                .ok()?;
            let name = fs::read_to_string(entry.path().join("name")).unwrap_or_default();
            Some((number, name))
        })
        .collect();
    buses.sort();
    buses
}

pub fn enumerate() -> Result<Vec<Display>> {
    let mut connectors: Vec<_> = fs::read_dir(DRM)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .collect();
    connectors.sort();

    let mut displays: Vec<Display> = Vec::new();
    let mut used = Vec::new();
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
        used.push(bus);
        displays.push(Display::from_transport(info, device));
    }

    // Some drivers (NVIDIA's proprietary one in particular) don't link
    // their connectors to an I2C bus in sysfs. Find those displays the way
    // ddcutil does: look for an EDID on each remaining bus.
    for (bus, name) in all_buses() {
        if used.contains(&bus) || !could_be_display_bus(&name) {
            continue;
        }
        let edid = match read_edid(bus) {
            Ok(Some(edid)) => edid,
            Ok(None) => continue,
            Err(e) => {
                if e.kind() == ErrorKind::PermissionDenied || e.kind() == ErrorKind::NotFound {
                    blocked = Some((bus, e));
                }
                continue;
            }
        };
        let info = DisplayInfo::from_edid(edid, &format!("i2c-{bus}"));
        // A display can be reachable on more than one bus.
        if displays.iter().any(|d| d.info.id == info.id) {
            continue;
        }
        if let Ok(device) = open(bus) {
            displays.push(Display::from_transport(info, device));
        }
    }

    // Finding nothing because of permissions deserves a better message
    // than "no displays".
    match blocked {
        Some((bus, e)) if displays.is_empty() => Err(Error::Io(match e.kind() {
            ErrorKind::NotFound => {
                format!("/dev/i2c-{bus} doesn't exist; load the i2c-dev kernel module (sudo modprobe i2c-dev)")
            }
            ErrorKind::PermissionDenied => {
                format!("no permission to open /dev/i2c-{bus}; add your user to the i2c group (sudo usermod -aG i2c $USER), then log out and back in")
            }
            _ => format!("can't open /dev/i2c-{bus}: {e}"),
        })),
        _ => Ok(displays),
    }
}

#[cfg(test)]
mod tests {
    use super::could_be_display_bus;

    #[test]
    fn skips_buses_that_are_never_displays() {
        assert!(!could_be_display_bus("SMBus I801 adapter at efa0\n"));
        assert!(!could_be_display_bus("soc:i2cdsi"));
        assert!(could_be_display_bus("NVIDIA i2c adapter 4 at 1:00.0\n"));
        assert!(could_be_display_bus("AUX C/DDI C/PHY C"));
        assert!(could_be_display_bus("i915 gmbus dpd"));
    }
}
