//! Windows backend: the Monitor Configuration API (Dxva2).
//!
//! Windows does not expose the I2C bus; it offers whole DDC/CI operations
//! and does the framing and timing itself.

use std::mem::{size_of, zeroed};
use std::ptr;

use windows_sys::Win32::Devices::Display::{
    CapabilitiesRequestAndCapabilitiesReply, DestroyPhysicalMonitor, GetCapabilitiesStringLength,
    GetNumberOfPhysicalMonitorsFromHMONITOR, GetPhysicalMonitorsFromHMONITOR,
    GetVCPFeatureAndVCPFeatureReply, SetVCPFeature, PHYSICAL_MONITOR,
};
use windows_sys::Win32::Foundation::{BOOL, HANDLE, LPARAM, RECT, TRUE};
use windows_sys::Win32::Graphics::Gdi::{
    EnumDisplayDevicesW, EnumDisplayMonitors, GetMonitorInfoW, DISPLAY_DEVICEW, HDC, HMONITOR,
    MONITORINFO, MONITORINFOEXW,
};

use super::Control;
use crate::display::{Display, DisplayInfo};
use crate::proto::VcpValue;
use crate::{Error, Result};

const ATTEMPTS: usize = 3;

struct PhysicalMonitor(HANDLE);

// A physical monitor handle may be used from any thread; `Control` methods
// take `&mut self`, so access is already exclusive.
unsafe impl Send for PhysicalMonitor {}

impl Drop for PhysicalMonitor {
    fn drop(&mut self) {
        unsafe { DestroyPhysicalMonitor(self.0) };
    }
}

fn failed(what: &str) -> Error {
    Error::Io(format!(
        "{what} failed: {}",
        std::io::Error::last_os_error()
    ))
}

impl Control for PhysicalMonitor {
    fn get_vcp(&mut self, code: u8) -> Result<VcpValue> {
        let (mut current, mut max) = (0u32, 0u32);
        for _ in 0..ATTEMPTS {
            let ok = unsafe {
                GetVCPFeatureAndVCPFeatureReply(
                    self.0,
                    code,
                    ptr::null_mut(),
                    &mut current,
                    &mut max,
                )
            };
            if ok != 0 {
                return Ok(VcpValue {
                    current: current as u16,
                    max: max as u16,
                });
            }
        }
        // The API doesn't distinguish "unsupported" from a bus error.
        Err(failed("reading the VCP feature"))
    }

    fn set_vcp(&mut self, code: u8, value: u16) -> Result<()> {
        for _ in 0..ATTEMPTS {
            if unsafe { SetVCPFeature(self.0, code, u32::from(value)) } != 0 {
                return Ok(());
            }
        }
        Err(failed("writing the VCP feature"))
    }

    fn capabilities_string(&mut self) -> Result<String> {
        let mut len = 0u32;
        if unsafe { GetCapabilitiesStringLength(self.0, &mut len) } == 0 || len == 0 {
            return Err(failed("reading the capability string length"));
        }
        let mut buf = vec![0u8; len as usize];
        if unsafe { CapabilitiesRequestAndCapabilitiesReply(self.0, buf.as_mut_ptr(), len) } == 0 {
            return Err(failed("reading the capability string"));
        }
        Ok(String::from_utf8_lossy(&buf)
            .trim_end_matches('\0')
            .to_string())
    }
}

fn wide_to_string(wide: &[u16]) -> String {
    let end = wide.iter().position(|&c| c == 0).unwrap_or(wide.len());
    String::from_utf16_lossy(&wide[..end])
}

/// PnP hardware IDs of the monitors on one adapter output, e.g. `DELA0F2`,
/// in device order. The first three letters are the EDID manufacturer.
fn pnp_ids(monitor: HMONITOR) -> Vec<String> {
    let mut ids = Vec::new();
    unsafe {
        let mut info: MONITORINFOEXW = zeroed();
        info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        if GetMonitorInfoW(
            monitor,
            &mut info as *mut MONITORINFOEXW as *mut MONITORINFO,
        ) == 0
        {
            return ids;
        }
        for index in 0.. {
            let mut device: DISPLAY_DEVICEW = zeroed();
            device.cb = size_of::<DISPLAY_DEVICEW>() as u32;
            if EnumDisplayDevicesW(info.szDevice.as_ptr(), index, &mut device, 0) == 0 {
                break;
            }
            // DeviceID looks like `MONITOR\DELA0F2\{guid}\0001`.
            let device_id = wide_to_string(&device.DeviceID);
            ids.push(device_id.split('\\').nth(1).unwrap_or_default().to_string());
        }
    }
    ids
}

unsafe extern "system" fn collect(monitor: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> BOOL {
    let displays = &mut *(data as *mut Vec<Display>);

    let mut count = 0u32;
    if GetNumberOfPhysicalMonitorsFromHMONITOR(monitor, &mut count) == 0 || count == 0 {
        return TRUE;
    }
    let mut physical: Vec<PHYSICAL_MONITOR> = vec![zeroed(); count as usize];
    if GetPhysicalMonitorsFromHMONITOR(monitor, count, physical.as_mut_ptr()) == 0 {
        return TRUE;
    }
    let ids = pnp_ids(monitor);

    for (i, entry) in physical.iter().enumerate() {
        // PHYSICAL_MONITOR is packed; copy fields out before using them.
        let handle = entry.hPhysicalMonitor;
        let description = entry.szPhysicalMonitorDescription;
        let description = wide_to_string(&description);

        let index = displays.len() + 1;
        let pnp = ids.get(i).filter(|id| id.len() >= 3);
        let info = DisplayInfo {
            id: match pnp {
                Some(pnp) => format!("{pnp}-{index}"),
                None => format!("display-{index}"),
            },
            name: if description.is_empty() {
                format!("Display {index}")
            } else {
                description
            },
            manufacturer: pnp.map(|id| id[..3].to_uppercase()),
            serial: None,
        };
        displays.push(Display::new(info, Box::new(PhysicalMonitor(handle))));
    }
    TRUE
}

pub fn enumerate() -> Result<Vec<Display>> {
    let mut displays: Vec<Display> = Vec::new();
    let ok = unsafe {
        EnumDisplayMonitors(
            ptr::null_mut(),
            ptr::null(),
            Some(collect),
            &mut displays as *mut Vec<Display> as LPARAM,
        )
    };
    if ok == 0 {
        return Err(failed("listing monitors"));
    }
    Ok(displays)
}
