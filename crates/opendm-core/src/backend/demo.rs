//! A simulated Dell monitor, for working on the apps without hardware.
//! Enabled by setting the `OPENDM_DEMO` environment variable.

use std::collections::HashMap;

use super::Control;
use crate::display::{Display, DisplayInfo};
use crate::proto::VcpValue;
use crate::{Error, Result};

const CAPABILITIES: &str = "(prot(monitor)type(lcd)model(DEMO)cmds(01 02 03 07 0C E3 F3)\
    vcp(10 12 14(01 04 05 06 08 0B) 60(19 10 11) 62 D6(01 04 05) E5 E7 E8 E9(00 01 02 21 22 24))\
    mccs_ver(2.1))";

struct Demo(HashMap<u8, VcpValue>);

impl Control for Demo {
    fn get_vcp(&mut self, code: u8) -> Result<VcpValue> {
        self.0
            .get(&code)
            .copied()
            .ok_or(Error::UnsupportedFeature(code))
    }

    fn set_vcp(&mut self, code: u8, value: u16) -> Result<()> {
        let entry = self
            .0
            .get_mut(&code)
            .ok_or(Error::UnsupportedFeature(code))?;
        // One-shot commands act on the display without becoming its state.
        let is_command = crate::vcp::COMMANDS
            .iter()
            .any(|c| c.code == code && c.value == value);
        if !is_command {
            entry.current = value;
        }
        Ok(())
    }

    fn capabilities_string(&mut self) -> Result<String> {
        Ok(CAPABILITIES.to_string())
    }
}

pub fn enabled() -> bool {
    std::env::var_os("OPENDM_DEMO").is_some()
}

pub fn enumerate() -> Vec<Display> {
    let values = [
        (0x10, 60, 100),
        (0x12, 75, 100),
        (0x14, 0x05, 0x0B),
        (0x60, 0x19, 0x19),
        (0x62, 20, 100),
        (0xD6, 0x01, 0x05),
        (0xE5, 0, 2),
        (0xE7, 0x4000, 0xFFFF),
        (0xE8, 0x11, 0xFFFF),
        (0xE9, 0x00, 0xFF),
    ];
    let info = DisplayInfo {
        id: "DEL-DEMO".into(),
        name: "Demo display".into(),
        manufacturer: Some(crate::vcp::DELL.into()),
        serial: Some("DEMO".into()),
    };
    let control = Demo(
        values
            .iter()
            .map(|&(code, current, max)| (code, VcpValue { current, max }))
            .collect(),
    );
    vec![Display::new(info, Box::new(control))]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn behaves_like_a_display() {
        let mut display = enumerate().remove(0);
        let caps = display.capabilities().unwrap();
        assert_eq!(caps.values(0x60), [0x19, 0x10, 0x11]);
        display.set_vcp(0x10, 42).unwrap();
        assert_eq!(display.get_vcp(0x10).unwrap().current, 42);
        assert!(matches!(
            display.get_vcp(0x8D),
            Err(Error::UnsupportedFeature(0x8D))
        ));
    }
}
