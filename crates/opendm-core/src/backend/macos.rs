//! Apple Silicon backend.
//!
//! macOS has no public DDC/CI API. On Apple Silicon every external display
//! is driven by a `DCPAVServiceProxy` IORegistry entry, and IOKit's private
//! `IOAVService*` functions do raw I2C on it. This is the same route
//! MonitorControl, m1ddc and BetterDisplay take.
//!
//! Intel Macs use a different (framebuffer I2C) interface and are not
//! supported here yet; the built-in HDMI port on some M1/M2 Macs is also
//! known not to pass DDC through.

use std::ffi::{c_char, c_void};
use std::ptr;
use std::thread::sleep;
use std::time::Duration;

use core_foundation::base::{CFAllocatorRef, CFRelease, CFType, CFTypeRef, TCFType};
use core_foundation::data::{CFData, CFDataRef};
use core_foundation::dictionary::CFDictionaryRef;
use core_foundation::string::{CFString, CFStringRef};

use super::Transport;
use crate::display::{Display, DisplayInfo};
use crate::edid::Edid;
use crate::proto::{HOST_ADDRESS, I2C_ADDRESS};
use crate::{Error, Result};

const WRITE_CYCLES: usize = 2;
const WRITE_GAP: Duration = Duration::from_millis(10);

type IoObject = u32;
type IoReturn = i32;

#[link(name = "IOKit", kind = "framework")]
extern "C" {
    fn IOServiceMatching(name: *const c_char) -> CFDictionaryRef;
    fn IOServiceGetMatchingServices(
        main_port: u32,
        matching: CFDictionaryRef,
        existing: *mut IoObject,
    ) -> IoReturn;
    fn IOIteratorNext(iterator: IoObject) -> IoObject;
    fn IOObjectRelease(object: IoObject) -> IoReturn;
    fn IORegistryEntryCreateCFProperty(
        entry: IoObject,
        key: CFStringRef,
        allocator: CFAllocatorRef,
        options: u32,
    ) -> CFTypeRef;

    // Private.
    fn IOAVServiceCreateWithService(allocator: CFAllocatorRef, service: IoObject) -> CFTypeRef;
    fn IOAVServiceCopyEDID(service: CFTypeRef, edid: *mut CFDataRef) -> IoReturn;
    fn IOAVServiceReadI2C(
        service: CFTypeRef,
        chip_address: u32,
        offset: u32,
        output: *mut c_void,
        size: u32,
    ) -> IoReturn;
    fn IOAVServiceWriteI2C(
        service: CFTypeRef,
        chip_address: u32,
        data_address: u32,
        input: *const c_void,
        size: u32,
    ) -> IoReturn;
}

struct AvService(CFTypeRef);

// An IOAVService is a handle to a kernel service; it has no thread affinity.
// `Transport` methods take `&mut self`, so access is already exclusive.
unsafe impl Send for AvService {}

impl Drop for AvService {
    fn drop(&mut self) {
        unsafe { CFRelease(self.0) }
    }
}

impl Transport for AvService {
    fn write(&mut self, data: &[u8]) -> Result<()> {
        // The first write after the bus has been idle is frequently dropped
        // by the DCP, leaving the display to answer with a null message.
        // Every DDC/CI request is idempotent, so send it twice.
        for _ in 0..WRITE_CYCLES {
            sleep(WRITE_GAP);
            let status = unsafe {
                IOAVServiceWriteI2C(
                    self.0,
                    I2C_ADDRESS as u32,
                    HOST_ADDRESS as u32,
                    data.as_ptr().cast(),
                    data.len() as u32,
                )
            };
            check(status, "I2C write")?;
        }
        Ok(())
    }

    fn read(&mut self, buf: &mut [u8]) -> Result<()> {
        let status = unsafe {
            IOAVServiceReadI2C(
                self.0,
                I2C_ADDRESS as u32,
                0,
                buf.as_mut_ptr().cast(),
                buf.len() as u32,
            )
        };
        check(status, "I2C read")
    }
}

fn check(status: IoReturn, what: &str) -> Result<()> {
    if status == 0 {
        Ok(())
    } else {
        Err(Error::Io(format!(
            "{what} failed (IOReturn 0x{status:08X})"
        )))
    }
}

impl AvService {
    fn edid(&self) -> Option<Edid> {
        let mut data: CFDataRef = ptr::null();
        let status = unsafe { IOAVServiceCopyEDID(self.0, &mut data) };
        if status != 0 || data.is_null() {
            return None;
        }
        let data = unsafe { CFData::wrap_under_create_rule(data) };
        Edid::parse(data.bytes())
    }
}

fn string_property(entry: IoObject, key: &str) -> Option<String> {
    let key = CFString::new(key);
    let value = unsafe {
        IORegistryEntryCreateCFProperty(entry, key.as_concrete_TypeRef(), ptr::null(), 0)
    };
    if value.is_null() {
        return None;
    }
    let value = unsafe { CFType::wrap_under_create_rule(value) };
    value.downcast::<CFString>().map(|s| s.to_string())
}

pub fn enumerate() -> Result<Vec<Display>> {
    let mut iterator: IoObject = 0;
    let status = unsafe {
        // Consumes the matching dictionary.
        let matching = IOServiceMatching(c"DCPAVServiceProxy".as_ptr());
        IOServiceGetMatchingServices(0, matching, &mut iterator)
    };
    check(status, "looking up display services")?;

    let mut displays = Vec::new();
    loop {
        let entry = unsafe { IOIteratorNext(iterator) };
        if entry == 0 {
            break;
        }
        // The built-in panel has a proxy too, marked "Embedded".
        let external = string_property(entry, "Location").as_deref() == Some("External");
        let service = if external {
            unsafe { IOAVServiceCreateWithService(ptr::null(), entry) }
        } else {
            ptr::null()
        };
        unsafe { IOObjectRelease(entry) };
        if service.is_null() {
            continue;
        }

        let service = AvService(service);
        let index = displays.len() + 1;
        let info = match service.edid() {
            Some(edid) => DisplayInfo::from_edid(edid, &index.to_string()),
            None => DisplayInfo {
                id: format!("display-{index}"),
                name: format!("External display {index}"),
                manufacturer: None,
                serial: None,
            },
        };
        displays.push(Display::from_transport(info, service));
    }
    unsafe { IOObjectRelease(iterator) };
    Ok(displays)
}
