//! Just enough EDID parsing to identify a display.

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Edid {
    /// Three-letter PNP manufacturer ID, e.g. `DEL`.
    pub manufacturer: String,
    pub product_id: u16,
    pub name: Option<String>,
    pub serial: Option<String>,
}

const HEADER: [u8; 8] = [0x00, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x00];
const DESCRIPTOR_OFFSETS: [usize; 4] = [54, 72, 90, 108];
const TAG_SERIAL: u8 = 0xFF;
const TAG_NAME: u8 = 0xFC;

impl Edid {
    pub fn parse(data: &[u8]) -> Option<Self> {
        if data.len() < 128 || data[..8] != HEADER {
            return None;
        }
        let id = u16::from_be_bytes([data[8], data[9]]);
        let letter = |shift: u16| (b'A' - 1 + ((id >> shift) & 0x1F) as u8) as char;
        let mut edid = Edid {
            manufacturer: [letter(10), letter(5), letter(0)].iter().collect(),
            product_id: u16::from_le_bytes([data[10], data[11]]),
            ..Default::default()
        };
        for offset in DESCRIPTOR_OFFSETS {
            let d = &data[offset..offset + 18];
            if d[..3] != [0, 0, 0] {
                continue; // a timing descriptor, not text
            }
            let text = String::from_utf8_lossy(&d[5..])
                .split('\n')
                .next()
                .unwrap_or("")
                .trim()
                .to_string();
            if text.is_empty() {
                continue;
            }
            match d[3] {
                TAG_NAME => edid.name = Some(text),
                TAG_SERIAL => edid.serial = Some(text),
                _ => {}
            }
        }
        Some(edid)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Vec<u8> {
        let mut e = vec![0u8; 128];
        e[..8].copy_from_slice(&HEADER);
        e[8..10].copy_from_slice(&[0x10, 0xAC]); // DEL
        e[10..12].copy_from_slice(&[0xB0, 0x42]);
        e[54] = 0x4D; // first descriptor is a timing block
        e[72..77].copy_from_slice(&[0, 0, 0, TAG_SERIAL, 0]);
        e[77..90].copy_from_slice(b"ABC1234\n     ");
        e[90..95].copy_from_slice(&[0, 0, 0, TAG_NAME, 0]);
        e[95..108].copy_from_slice(b"DELL U3224KB\n");
        e
    }

    #[test]
    fn parses_identity() {
        let edid = Edid::parse(&sample()).unwrap();
        assert_eq!(edid.manufacturer, "DEL");
        assert_eq!(edid.product_id, 0x42B0);
        assert_eq!(edid.name.as_deref(), Some("DELL U3224KB"));
        assert_eq!(edid.serial.as_deref(), Some("ABC1234"));
    }

    #[test]
    fn rejects_short_or_headerless_data() {
        assert!(Edid::parse(&[0u8; 64]).is_none());
        assert!(Edid::parse(&[0u8; 128]).is_none());
    }
}
