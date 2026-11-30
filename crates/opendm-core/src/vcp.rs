//! VCP feature codes (VESA MCCS) and human-readable names for their values.
//!
//! Codes `0xE0..=0xFF` are manufacturer specific: the same code means
//! different things on different brands. Those entries carry the EDID
//! manufacturer ID they apply to and must only be used on matching displays.

pub const BRIGHTNESS: u8 = 0x10;
pub const CONTRAST: u8 = 0x12;
pub const COLOR_PRESET: u8 = 0x14;
pub const INPUT_SOURCE: u8 = 0x60;
pub const VOLUME: u8 = 0x62;
pub const MUTE: u8 = 0x8D;
pub const POWER_MODE: u8 = 0xD6;

/// Dell's EDID manufacturer ID.
pub const DELL: &str = "DEL";

// Dell-specific. Dell publishes none of this; the meanings come from
// community reverse engineering (ddcutil issue tracker and users' notes on
// U2723QE, U3818DW, U4919DW, S3422DWG) and from what Dell's own software
// tracks. Reads were checked on a U3224KB.
/// Swap main and sub picture while PiP/PbP is on (write [`DELL_PXP_SWAP_VALUE`]).
pub const DELL_PXP_SWAP: u8 = 0xE5;
/// Built-in KVM: which upstream computer the monitor's USB ports go to.
pub const DELL_USB_SWITCH: u8 = 0xE7;
/// Input shown in the PiP/PbP sub picture (same values as [`INPUT_SOURCE`]).
pub const DELL_PXP_SUB_INPUT: u8 = 0xE8;
pub const DELL_PXP_MODE: u8 = 0xE9;

pub const DELL_USB_SWITCH_NEXT: u16 = 0xFF00;
pub const DELL_PXP_SWAP_VALUE: u16 = 0xF001;
/// Written to [`DELL_PXP_MODE`]: move the PiP window to the next corner.
/// The monitor only offers "next"; there is no way to name a corner.
pub const DELL_PXP_NEXT_CORNER: u16 = 0x02;
/// The order "next corner" is assumed to go round in: the order of the
/// "PIP Location" list in Dell's on-screen menu. The monitor never reports
/// where the window is, so software has to count steps from a known corner.
pub const DELL_PIP_CORNERS: [&str; 4] = ["top-right", "top-left", "bottom-right", "bottom-left"];

pub struct Feature {
    pub name: &'static str,
    pub code: u8,
    pub description: &'static str,
    /// Continuous features take any value from 0 to the reported maximum;
    /// the rest take one of a fixed list.
    pub continuous: bool,
    /// `Some(id)` when the code only has this meaning for one manufacturer.
    pub vendor: Option<&'static str>,
}

impl Feature {
    pub fn applies_to(&self, manufacturer: Option<&str>) -> bool {
        self.vendor.is_none() || self.vendor == manufacturer
    }
}

const fn standard(
    name: &'static str,
    code: u8,
    description: &'static str,
    continuous: bool,
) -> Feature {
    Feature {
        name,
        code,
        description,
        continuous,
        vendor: None,
    }
}

pub const FEATURES: &[Feature] = &[
    standard("brightness", BRIGHTNESS, "Backlight brightness", true),
    standard("contrast", CONTRAST, "Contrast", true),
    standard("volume", VOLUME, "Speaker volume", true),
    standard("input", INPUT_SOURCE, "Active video input", false),
    standard("preset", COLOR_PRESET, "Color preset", false),
    standard("mute", MUTE, "Speaker mute", false),
    standard("power", POWER_MODE, "Power mode", false),
    Feature {
        name: "pip",
        code: DELL_PXP_MODE,
        description: "Picture-in-picture / picture-by-picture mode",
        continuous: false,
        vendor: Some(DELL),
    },
    Feature {
        name: "pip-input",
        code: DELL_PXP_SUB_INPUT,
        description: "Input shown in the PiP/PbP sub picture",
        continuous: false,
        vendor: Some(DELL),
    },
];

/// One-shot commands: writing `value` to `code` makes something happen
/// rather than storing a setting.
pub struct Command {
    pub name: &'static str,
    /// Short label for a button.
    pub title: &'static str,
    pub code: u8,
    pub value: u16,
    pub description: &'static str,
    pub vendor: Option<&'static str>,
}

pub const COMMANDS: &[Command] = &[
    Command {
        name: "usb-next",
        title: "Switch USB to other computer",
        code: DELL_USB_SWITCH,
        value: DELL_USB_SWITCH_NEXT,
        description: "KVM: move the monitor's USB ports to the next computer",
        vendor: Some(DELL),
    },
    Command {
        name: "pip-swap",
        title: "Swap pictures",
        code: DELL_PXP_SWAP,
        value: DELL_PXP_SWAP_VALUE,
        description: "Swap the main and sub pictures in PiP/PbP",
        vendor: Some(DELL),
    },
    Command {
        name: "pip-move",
        title: "Move PiP to next corner",
        code: DELL_PXP_MODE,
        value: DELL_PXP_NEXT_CORNER,
        description: "Move the PiP window to the next corner of the screen",
        vendor: Some(DELL),
    },
];

impl Command {
    /// Whether a display with these capabilities takes this command. Where
    /// the display lists the values a code accepts, a one-byte command
    /// value has to be among them.
    pub fn supported_by(&self, caps: &crate::Capabilities) -> bool {
        let listed = caps.values(self.code);
        caps.supports(self.code)
            && (listed.is_empty() || self.value > 0xFF || listed.contains(&(self.value as u8)))
    }
}

pub fn feature_by_name(name: &str) -> Option<&'static Feature> {
    FEATURES.iter().find(|f| f.name.eq_ignore_ascii_case(name))
}

pub fn feature_by_code(code: u8) -> Option<&'static Feature> {
    FEATURES.iter().find(|f| f.code == code)
}

pub fn command_by_name(name: &str) -> Option<&'static Command> {
    COMMANDS.iter().find(|c| c.name.eq_ignore_ascii_case(name))
}

/// Name for a value of a non-continuous feature, where the standard (or
/// common vendor practice) defines one.
pub fn value_name(code: u8, value: u8) -> Option<&'static str> {
    Some(match (code, value) {
        (INPUT_SOURCE | DELL_PXP_SUB_INPUT, 0x01) => "VGA 1",
        (INPUT_SOURCE | DELL_PXP_SUB_INPUT, 0x02) => "VGA 2",
        (INPUT_SOURCE | DELL_PXP_SUB_INPUT, 0x03) => "DVI 1",
        (INPUT_SOURCE | DELL_PXP_SUB_INPUT, 0x04) => "DVI 2",
        (INPUT_SOURCE | DELL_PXP_SUB_INPUT, 0x0F) => "DisplayPort 1",
        (INPUT_SOURCE | DELL_PXP_SUB_INPUT, 0x10) => "DisplayPort 2",
        (INPUT_SOURCE | DELL_PXP_SUB_INPUT, 0x11) => "HDMI 1",
        (INPUT_SOURCE | DELL_PXP_SUB_INPUT, 0x12) => "HDMI 2",
        // Not in MCCS; used by Dell and others for USB-C / Thunderbolt ports.
        (INPUT_SOURCE | DELL_PXP_SUB_INPUT, 0x19) => "Thunderbolt / USB-C",
        (INPUT_SOURCE | DELL_PXP_SUB_INPUT, 0x1B) => "USB-C",

        (COLOR_PRESET, 0x01) => "sRGB",
        (COLOR_PRESET, 0x02) => "Native",
        (COLOR_PRESET, 0x03) => "4000 K",
        (COLOR_PRESET, 0x04) => "5000 K",
        (COLOR_PRESET, 0x05) => "6500 K",
        (COLOR_PRESET, 0x06) => "7500 K",
        (COLOR_PRESET, 0x07) => "8200 K",
        (COLOR_PRESET, 0x08) => "9300 K",
        (COLOR_PRESET, 0x09) => "10000 K",
        (COLOR_PRESET, 0x0A) => "11500 K",
        (COLOR_PRESET, 0x0B) => "User 1",
        (COLOR_PRESET, 0x0C) => "User 2",
        (COLOR_PRESET, 0x0D) => "User 3",

        (MUTE, 0x01) => "Muted",
        (MUTE, 0x02) => "Unmuted",

        (POWER_MODE, 0x01) => "On",
        (POWER_MODE, 0x02) => "Standby",
        (POWER_MODE, 0x03) => "Suspend",
        (POWER_MODE, 0x04) => "Off",
        (POWER_MODE, 0x05) => "Off (hard)",

        // 0x01 (toggle PiP size) and 0x02 (next corner) are commands, not
        // modes. 0x23, which some models list, is unidentified.
        (DELL_PXP_MODE, 0x00) => "Off",
        (DELL_PXP_MODE, 0x21) => "PiP small",
        (DELL_PXP_MODE, 0x22) => "PiP large",
        (DELL_PXP_MODE, 0x24) => "PbP",
        _ => return None,
    })
}

/// A label that is always printable: the known name, or the raw value.
pub fn value_label(code: u8, value: u8) -> String {
    match value_name(code, value) {
        Some(name) => name.to_string(),
        None => format!("0x{value:02X}"),
    }
}
