//! Parser for the MCCS capability string, e.g.
//! `(prot(monitor)type(lcd)model(U3224KB)vcp(10 12 60(0F 11 1B))mccs_ver(2.1))`.

use std::collections::BTreeMap;

use crate::{Error, Result};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Capabilities {
    pub model: Option<String>,
    pub mccs_version: Option<String>,
    /// Supported VCP codes. Non-continuous features list their allowed
    /// values; the list is empty when the display doesn't enumerate them.
    pub vcp: BTreeMap<u8, Vec<u8>>,
    pub raw: String,
}

impl Capabilities {
    pub fn supports(&self, code: u8) -> bool {
        self.vcp.contains_key(&code)
    }

    pub fn values(&self, code: u8) -> &[u8] {
        self.vcp.get(&code).map(Vec::as_slice).unwrap_or(&[])
    }

    pub fn parse(raw: &str) -> Result<Self> {
        let raw = raw.trim_matches(|c: char| c == '\0' || c.is_whitespace());
        let inner = raw
            .strip_prefix('(')
            .and_then(|s| s.strip_suffix(')'))
            .unwrap_or(raw);

        let mut caps = Capabilities {
            raw: raw.to_string(),
            ..Default::default()
        };
        for (key, value) in groups(inner)? {
            match key {
                "model" => caps.model = Some(value.trim().to_string()),
                "mccs_ver" => caps.mccs_version = Some(value.trim().to_string()),
                "vcp" => caps.vcp = parse_vcp(value)?,
                _ => {}
            }
        }
        Ok(caps)
    }
}

/// Split `key(value)key(value)...` at the top nesting level.
fn groups(s: &str) -> Result<Vec<(&str, &str)>> {
    let mut out = Vec::new();
    let mut rest = s;
    while let Some(open) = rest.find('(') {
        let key = rest[..open].trim();
        let close = matching_paren(rest, open)?;
        out.push((key, &rest[open + 1..close]));
        rest = &rest[close + 1..];
    }
    Ok(out)
}

fn matching_paren(s: &str, open: usize) -> Result<usize> {
    let mut depth = 0usize;
    for (i, c) in s.char_indices().skip(open) {
        match c {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return Ok(i);
                }
            }
            _ => {}
        }
    }
    Err(Error::Capabilities("unbalanced parentheses"))
}

fn parse_vcp(s: &str) -> Result<BTreeMap<u8, Vec<u8>>> {
    let mut map = BTreeMap::new();
    let mut rest = s.trim_start();
    while !rest.is_empty() {
        let end = rest
            .find(|c: char| c == '(' || c.is_whitespace())
            .unwrap_or(rest.len());
        let code = hex(&rest[..end])?;
        rest = rest[end..].trim_start();

        let mut values = Vec::new();
        if rest.starts_with('(') {
            let close = matching_paren(rest, 0)?;
            for token in rest[1..close].split_whitespace() {
                // Some displays nest further detail here; keep what parses.
                if let Ok(v) = hex(token) {
                    values.push(v);
                }
            }
            rest = rest[close + 1..].trim_start();
        }
        map.insert(code, values);
    }
    Ok(map)
}

fn hex(token: &str) -> Result<u8> {
    u8::from_str_radix(token, 16).map_err(|_| Error::Capabilities("expected a hex byte"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const DELL: &str = "(prot(monitor)type(lcd)model(U2720Q)cmds(01 02 03 07 0C E3 F3)\
        vcp(02 04 05 08 10 12 14(01 04 05 06 08 09 0B 0C) 16 18 1A 52 60(1B 0F 11 ) \
        AA(01 02 04) AC AE B2 B6 C6 C8 C9 D6(01 04 05) DC(00 02 03 05 ) DF E0 E1 E2(00 1D 01 02 04 0E 12 14) \
        F0(0C ) F1 F2 FD)mswhql(1)asset_eep(40)mccs_ver(2.1))";

    #[test]
    fn parses_real_dell_string() {
        let caps = Capabilities::parse(DELL).unwrap();
        assert_eq!(caps.model.as_deref(), Some("U2720Q"));
        assert_eq!(caps.mccs_version.as_deref(), Some("2.1"));
        assert_eq!(caps.values(0x60), [0x1B, 0x0F, 0x11]);
        assert_eq!(caps.values(0xD6), [0x01, 0x04, 0x05]);
        assert!(caps.supports(0x10));
        assert!(caps.values(0x10).is_empty());
        assert!(caps.supports(0xFD));
        assert!(!caps.supports(0x62));
    }

    #[test]
    fn tolerates_missing_outer_parens_and_trailing_nul() {
        let caps = Capabilities::parse("model(X)vcp(10 60(0F 11))\0").unwrap();
        assert_eq!(caps.model.as_deref(), Some("X"));
        assert_eq!(caps.values(0x60), [0x0F, 0x11]);
    }

    #[test]
    fn value_list_directly_after_code_without_space() {
        let caps = Capabilities::parse("(vcp(14(05 08)60(0F)))").unwrap();
        assert_eq!(caps.values(0x14), [0x05, 0x08]);
        assert_eq!(caps.values(0x60), [0x0F]);
    }

    #[test]
    fn rejects_unbalanced_and_garbage() {
        assert!(Capabilities::parse("(vcp(10 60(0F)").is_err());
        assert!(Capabilities::parse("(vcp(10 ZZ))").is_err());
    }
}
