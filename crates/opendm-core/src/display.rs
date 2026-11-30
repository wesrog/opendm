use crate::backend::{Control, Transport};
use crate::caps::Capabilities;
use crate::ddc::RawDdc;
use crate::edid::Edid;
use crate::proto::VcpValue;
use crate::Result;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DisplayInfo {
    /// Stable across reconnects where the display reports a serial number.
    pub id: String,
    pub name: String,
    /// Three-letter EDID manufacturer ID, e.g. `DEL`, when known.
    pub manufacturer: Option<String>,
    pub serial: Option<String>,
}

impl DisplayInfo {
    /// Identity from a display's EDID. `fallback` (a port name or index)
    /// tells apart displays that report no serial number.
    ///
    /// The ID deliberately leaves out the EDID product code when there is a
    /// serial: monitors (Dell among them) report a different product code
    /// per input or connection mode, and saved settings must survive that.
    pub fn from_edid(edid: Edid, fallback: &str) -> Self {
        Self {
            id: match &edid.serial {
                Some(serial) => format!("{}-{serial}", edid.manufacturer),
                None => format!("{}-{:04X}-{fallback}", edid.manufacturer, edid.product_id),
            },
            name: edid
                .name
                .unwrap_or_else(|| format!("{} display", edid.manufacturer)),
            manufacturer: Some(edid.manufacturer),
            serial: edid.serial,
        }
    }
}

pub struct Display {
    pub info: DisplayInfo,
    control: Box<dyn Control>,
}

impl Display {
    pub fn new(info: DisplayInfo, control: Box<dyn Control>) -> Self {
        Self { info, control }
    }

    /// For platforms that expose the raw I2C bus.
    pub fn from_transport(info: DisplayInfo, transport: impl Transport + 'static) -> Self {
        Self::new(info, Box::new(RawDdc::new(transport)))
    }

    pub fn get_vcp(&mut self, code: u8) -> Result<VcpValue> {
        self.control.get_vcp(code)
    }

    pub fn set_vcp(&mut self, code: u8, value: u16) -> Result<()> {
        self.control.set_vcp(code, value)
    }

    /// Reads and parses the capability string. Slow (seconds).
    pub fn capabilities(&mut self) -> Result<Capabilities> {
        Capabilities::parse(&self.control.capabilities_string()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edid(product_id: u16, serial: Option<&str>) -> Edid {
        Edid {
            manufacturer: "DEL".into(),
            product_id,
            name: Some("DELL U3224KB".into()),
            serial: serial.map(str::to_string),
        }
    }

    #[test]
    fn id_survives_a_product_code_change_when_there_is_a_serial() {
        let a = DisplayInfo::from_edid(edid(0x42B0, Some("ABC1234")), "1");
        let b = DisplayInfo::from_edid(edid(0x42B3, Some("ABC1234")), "2");
        assert_eq!(a.id, "DEL-ABC1234");
        assert_eq!(a.id, b.id);
    }

    #[test]
    fn displays_without_a_serial_are_told_apart_by_the_fallback() {
        let a = DisplayInfo::from_edid(edid(0x42B0, None), "DP-1");
        let b = DisplayInfo::from_edid(edid(0x42B0, None), "DP-2");
        assert_eq!(a.id, "DEL-42B0-DP-1");
        assert_ne!(a.id, b.id);
    }
}
