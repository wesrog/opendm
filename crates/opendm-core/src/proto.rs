//! DDC/CI message framing.
//!
//! A host message on the wire is `0x6E 0x51 (0x80|len) payload.. checksum`.
//! The first byte is the I2C address, which every platform supplies itself.
//! Platforms differ on who supplies the `0x51` source byte, so [`frame`]
//! returns the bytes *after* it and each [`crate::Transport`] adds it the
//! way its OS wants.
//!
//! A display reply is `0x6E (0x80|len) payload.. checksum`.

use crate::{Error, Result};

/// 7-bit I2C address every DDC/CI display answers on.
pub const I2C_ADDRESS: u8 = 0x37;
/// Source address the host announces in each message.
pub const HOST_ADDRESS: u8 = 0x51;
const DISPLAY_WRITE_ADDRESS: u8 = 0x6E;
/// Replies are checksummed as if sent to this virtual host address.
const REPLY_CHECKSUM_SEED: u8 = 0x50;

const OP_GET_VCP: u8 = 0x01;
const OP_GET_VCP_REPLY: u8 = 0x02;
const OP_SET_VCP: u8 = 0x03;
const OP_CAPS: u8 = 0xF3;
const OP_CAPS_REPLY: u8 = 0xE3;

/// Bytes to read for a Get VCP reply.
pub const VCP_REPLY_LEN: usize = 11;
/// Bytes to read for a capabilities fragment (32 data bytes + framing).
pub const CAPS_REPLY_LEN: usize = 38;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VcpValue {
    pub current: u16,
    pub max: u16,
}

impl VcpValue {
    /// Non-continuous features (input source, presets) carry their value in
    /// the low byte; many displays put unrelated data in the high byte.
    pub fn low(&self) -> u8 {
        (self.current & 0xFF) as u8
    }
}

/// Frame a payload: length byte, payload, checksum. Excludes the `0x51`
/// source byte (see module docs), which is still part of the checksum.
pub fn frame(payload: &[u8]) -> Vec<u8> {
    debug_assert!(payload.len() < 0x80);
    let mut out = Vec::with_capacity(payload.len() + 2);
    out.push(0x80 | payload.len() as u8);
    out.extend_from_slice(payload);
    let checksum = out
        .iter()
        .fold(DISPLAY_WRITE_ADDRESS ^ HOST_ADDRESS, |acc, b| acc ^ b);
    out.push(checksum);
    out
}

pub fn get_vcp_request(code: u8) -> Vec<u8> {
    frame(&[OP_GET_VCP, code])
}

pub fn set_vcp_request(code: u8, value: u16) -> Vec<u8> {
    frame(&[OP_SET_VCP, code, (value >> 8) as u8, value as u8])
}

pub fn caps_request(offset: u16) -> Vec<u8> {
    frame(&[OP_CAPS, (offset >> 8) as u8, offset as u8])
}

/// Validate a raw reply and return its payload. `raw` may be longer than the
/// message; trailing bytes are ignored.
pub fn reply_payload(raw: &[u8]) -> Result<&[u8]> {
    if raw.len() < 3 {
        return Err(Error::Protocol("reply too short"));
    }
    if raw.iter().all(|&b| b == 0) || raw.iter().all(|&b| b == 0xFF) {
        return Err(Error::Protocol("no reply"));
    }
    if raw[1] & 0x80 == 0 {
        return Err(Error::Protocol("missing length marker"));
    }
    let len = (raw[1] & 0x7F) as usize;
    let end = 2 + len;
    if raw.len() <= end {
        return Err(Error::Protocol("reply truncated"));
    }
    let checksum = raw[..end]
        .iter()
        .fold(REPLY_CHECKSUM_SEED, |acc, b| acc ^ b);
    if checksum != raw[end] {
        return Err(Error::Protocol("bad checksum"));
    }
    Ok(&raw[2..end])
}

pub fn parse_vcp_reply(raw: &[u8], code: u8) -> Result<VcpValue> {
    let p = reply_payload(raw)?;
    if p.is_empty() {
        // A "null message". Displays send it both for codes they don't know
        // and when they simply weren't ready, so callers should retry.
        return Err(Error::Protocol("null reply"));
    }
    if p.len() != 8 || p[0] != OP_GET_VCP_REPLY {
        return Err(Error::Protocol("not a VCP reply"));
    }
    if p[2] != code {
        return Err(Error::Protocol("reply is for a different VCP code"));
    }
    if p[1] != 0 {
        return Err(Error::UnsupportedFeature(code));
    }
    Ok(VcpValue {
        max: u16::from_be_bytes([p[4], p[5]]),
        current: u16::from_be_bytes([p[6], p[7]]),
    })
}

/// Returns the data bytes of one capabilities fragment. An empty slice means
/// the whole string has been read.
pub fn parse_caps_reply(raw: &[u8], offset: u16) -> Result<&[u8]> {
    let p = reply_payload(raw)?;
    if p.len() < 3 || p[0] != OP_CAPS_REPLY {
        return Err(Error::Protocol("not a capabilities reply"));
    }
    if u16::from_be_bytes([p[1], p[2]]) != offset {
        return Err(Error::Protocol("capabilities fragment at wrong offset"));
    }
    Ok(&p[3..])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Build a display reply with a valid checksum.
    fn reply(payload: &[u8]) -> Vec<u8> {
        let mut raw = vec![0x6E, 0x80 | payload.len() as u8];
        raw.extend_from_slice(payload);
        let chk = raw.iter().fold(0x50, |acc, b| acc ^ b);
        raw.push(chk);
        raw
    }

    #[test]
    fn get_request_matches_spec_example() {
        // Get brightness: 6E 51 82 01 10 AC
        assert_eq!(get_vcp_request(0x10), [0x82, 0x01, 0x10, 0xAC]);
    }

    #[test]
    fn set_request_matches_spec_example() {
        // Set brightness to 50: 6E 51 84 03 10 00 32 9A
        assert_eq!(
            set_vcp_request(0x10, 50),
            [0x84, 0x03, 0x10, 0x00, 0x32, 0x9A]
        );
    }

    #[test]
    fn parses_vcp_reply() {
        let raw = reply(&[0x02, 0x00, 0x10, 0x00, 0x00, 0x64, 0x00, 0x4B]);
        assert_eq!(
            parse_vcp_reply(&raw, 0x10).unwrap(),
            VcpValue {
                current: 75,
                max: 100
            }
        );
    }

    #[test]
    fn ignores_trailing_bytes() {
        let mut raw = reply(&[0x02, 0x00, 0x10, 0x00, 0x00, 0x64, 0x00, 0x4B]);
        raw.extend_from_slice(&[0, 0, 0]);
        assert!(parse_vcp_reply(&raw, 0x10).is_ok());
    }

    #[test]
    fn rejects_bad_checksum() {
        let mut raw = reply(&[0x02, 0x00, 0x10, 0x00, 0x00, 0x64, 0x00, 0x4B]);
        *raw.last_mut().unwrap() ^= 0xFF;
        assert!(matches!(
            parse_vcp_reply(&raw, 0x10),
            Err(Error::Protocol(_))
        ));
    }

    #[test]
    fn rejects_reply_for_other_code() {
        let raw = reply(&[0x02, 0x00, 0x12, 0x00, 0x00, 0x64, 0x00, 0x4B]);
        assert!(matches!(
            parse_vcp_reply(&raw, 0x10),
            Err(Error::Protocol(_))
        ));
    }

    #[test]
    fn unsupported_result_code_is_definite_but_null_message_is_not() {
        let raw = reply(&[0x02, 0x01, 0x10, 0x00, 0x00, 0x00, 0x00, 0x00]);
        assert!(matches!(
            parse_vcp_reply(&raw, 0x10),
            Err(Error::UnsupportedFeature(0x10))
        ));
        assert!(matches!(
            parse_vcp_reply(&reply(&[]), 0x10),
            Err(Error::Protocol("null reply"))
        ));
    }

    #[test]
    fn silent_bus_is_an_error() {
        assert!(parse_vcp_reply(&[0u8; 11], 0x10).is_err());
        assert!(parse_vcp_reply(&[0xFFu8; 11], 0x10).is_err());
    }

    #[test]
    fn parses_caps_fragments() {
        let raw = reply(&[0xE3, 0x00, 0x20, b'(', b'v', b'c', b'p']);
        assert_eq!(parse_caps_reply(&raw, 0x20).unwrap(), b"(vcp");
        assert!(parse_caps_reply(&raw, 0x00).is_err());
        let end = reply(&[0xE3, 0x00, 0x24]);
        assert!(parse_caps_reply(&end, 0x24).unwrap().is_empty());
    }
}
