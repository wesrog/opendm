use std::process::ExitCode;

use clap::{Parser, Subcommand};
use opendm_core::{vcp, Display};

#[derive(Parser)]
#[command(
    name = "opendm",
    version,
    about = "Control external monitors over DDC/CI"
)]
struct Cli {
    /// Which display to act on: its number from `opendm list`, or part of
    /// its name or ID. Optional when only one display is connected.
    #[arg(short, long, global = true)]
    display: Option<String>,

    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// List displays that respond to DDC/CI
    List,
    /// Show current settings and what the display supports
    Status,
    /// Read a feature (brightness, contrast, volume, input, preset, mute, power, pip, pip-input, or a hex VCP code like 0x10)
    Get { feature: String },
    /// Change a feature: a number, +N / -N for a relative change, or a name like "hdmi 1"
    #[command(allow_negative_numbers = true)]
    Set { feature: String, value: String },
    /// Flip a feature between two values, e.g. `toggle input thunderbolt "hdmi 1"`.
    /// Goes to the second if currently on the first, otherwise to the first.
    Toggle {
        feature: String,
        a: String,
        b: String,
    },
    /// Run a one-shot command: usb-next (Dell KVM: move USB to the next computer), pip-swap, pip-move
    Do { command: String },
    /// Print the display's raw capability string
    Caps,
}

fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("opendm: {message}");
            ExitCode::FAILURE
        }
    }
}

fn run(cli: Cli) -> Result<(), String> {
    let mut displays = opendm_core::enumerate().map_err(|e| e.to_string())?;
    if displays.is_empty() {
        return Err("no DDC/CI displays found".into());
    }

    if let Command::List = cli.command {
        for (i, d) in displays.iter().enumerate() {
            println!("{}  {}  ({})", i + 1, d.info.name, d.info.id);
        }
        return Ok(());
    }

    let display = select(&mut displays, cli.display.as_deref())?;
    match cli.command {
        Command::List => unreachable!(),
        Command::Status => status(display),
        Command::Caps => {
            let caps = display.capabilities().map_err(|e| e.to_string())?;
            println!("{}", caps.raw);
            Ok(())
        }
        Command::Get { feature } => {
            let code = feature_code(&feature)?;
            let value = display.get_vcp(code).map_err(|e| e.to_string())?;
            println!("{}", describe(code, value));
            Ok(())
        }
        Command::Set { feature, value } => {
            let code = feature_code(&feature)?;
            let target = resolve_value(display, code, &value)?;
            display.set_vcp(code, target).map_err(|e| e.to_string())
        }
        Command::Toggle { feature, a, b } => {
            let code = feature_code(&feature)?;
            let a = resolve_value(display, code, &a)?;
            let b = resolve_value(display, code, &b)?;
            let now = display.get_vcp(code).map_err(|e| e.to_string())?;
            // Compare the way the display reports it: enumerated features
            // only use the low byte.
            let on_a = now.current == a || (a <= 0xFF && u16::from(now.low()) == a);
            let target = if on_a { b } else { a };
            display.set_vcp(code, target).map_err(|e| e.to_string())
        }
        Command::Do { command } => {
            let Some(cmd) = vcp::command_by_name(&command) else {
                let names: Vec<_> = vcp::COMMANDS.iter().map(|c| c.name).collect();
                return Err(format!(
                    "unknown command \"{command}\" (try {})",
                    names.join(", ")
                ));
            };
            if cmd.vendor.is_some() && cmd.vendor != display.info.manufacturer.as_deref() {
                return Err(format!(
                    "\"{}\" is not known to work on {}",
                    cmd.name, display.info.name
                ));
            }
            display
                .set_vcp(cmd.code, cmd.value)
                .map_err(|e| e.to_string())
        }
    }
}

fn select<'a>(
    displays: &'a mut [Display],
    wanted: Option<&str>,
) -> Result<&'a mut Display, String> {
    let Some(wanted) = wanted else {
        return match displays {
            [only] => Ok(only),
            _ => Err(
                "several displays connected; pick one with --display (see `opendm list`)".into(),
            ),
        };
    };
    if let Ok(n) = wanted.parse::<usize>() {
        return displays
            .get_mut(n.wrapping_sub(1))
            .ok_or_else(|| format!("there is no display {n}"));
    }
    let needle = wanted.to_lowercase();
    let mut matches: Vec<_> = displays
        .iter_mut()
        .filter(|d| {
            d.info.name.to_lowercase().contains(&needle)
                || d.info.id.to_lowercase().contains(&needle)
        })
        .collect();
    match matches.len() {
        1 => Ok(matches.remove(0)),
        0 => Err(format!("no display matches \"{wanted}\"")),
        _ => Err(format!("\"{wanted}\" matches more than one display")),
    }
}

fn feature_code(feature: &str) -> Result<u8, String> {
    if let Some(f) = vcp::feature_by_name(feature) {
        return Ok(f.code);
    }
    let hex = feature.trim_start_matches("0x").trim_start_matches("0X");
    u8::from_str_radix(hex, 16).map_err(|_| {
        let names: Vec<_> = vcp::FEATURES.iter().map(|f| f.name).collect();
        format!(
            "unknown feature \"{feature}\" (try {}, or a hex VCP code)",
            names.join(", ")
        )
    })
}

fn is_continuous(code: u8) -> bool {
    vcp::feature_by_code(code).is_some_and(|f| f.continuous)
}

fn describe(code: u8, value: opendm_core::VcpValue) -> String {
    if is_continuous(code) {
        format!("{} / {}", value.current, value.max)
    } else if vcp::feature_by_code(code).is_some() {
        format!(
            "{} (0x{:02X})",
            vcp::value_label(code, value.low()),
            value.low()
        )
    } else {
        format!("current 0x{:04X}, max 0x{:04X}", value.current, value.max)
    }
}

fn resolve_value(display: &mut Display, code: u8, input: &str) -> Result<u16, String> {
    // Relative change, clamped to what the display accepts.
    if input.starts_with('+') || input.starts_with('-') {
        let delta: i32 = input
            .parse()
            .map_err(|_| format!("\"{input}\" is not a number"))?;
        let now = display.get_vcp(code).map_err(|e| e.to_string())?;
        return Ok((now.current as i32 + delta).clamp(0, now.max as i32) as u16);
    }
    if let Ok(n) = input.parse::<u16>() {
        return Ok(n);
    }
    if let Some(hex) = input
        .strip_prefix("0x")
        .or_else(|| input.strip_prefix("0X"))
    {
        return u16::from_str_radix(hex, 16)
            .map_err(|_| format!("\"{input}\" is not a hex number"));
    }
    // A value name such as "hdmi 1" or "sRGB". Ignore case, spaces and dashes.
    let squash = |s: &str| s.to_lowercase().replace([' ', '-', '_', '/'], "");
    let wanted = squash(input);
    let matches: Vec<u8> = (0..=u8::MAX)
        .filter(|&v| vcp::value_name(code, v).is_some_and(|n| squash(n).contains(&wanted)))
        .collect();
    match matches[..] {
        [value] => Ok(value as u16),
        [] => Err(format!("\"{input}\" is not a number or a known value name")),
        _ => {
            // "hdmi" could be HDMI 1 or 2 in general, but usually only one
            // exists on this display. Asking it is slow, so only do it now.
            if let Ok(caps) = display.capabilities() {
                let present: Vec<u8> = matches
                    .iter()
                    .copied()
                    .filter(|v| caps.values(code).contains(v))
                    .collect();
                if let [value] = present[..] {
                    return Ok(value as u16);
                }
            }
            let names: Vec<_> = matches.iter().map(|&v| vcp::value_label(code, v)).collect();
            Err(format!("\"{input}\" is ambiguous: {}", names.join(", ")))
        }
    }
}

fn status(display: &mut Display) -> Result<(), String> {
    println!("{}  ({})", display.info.name, display.info.id);
    let caps = display.capabilities().ok();
    let manufacturer = display.info.manufacturer.clone();
    for feature in vcp::FEATURES {
        if !feature.applies_to(manufacturer.as_deref()) {
            continue;
        }
        if caps.as_ref().is_some_and(|c| !c.supports(feature.code)) {
            continue;
        }
        let Ok(value) = display.get_vcp(feature.code) else {
            continue;
        };
        print!("  {:<11}{}", feature.name, describe(feature.code, value));
        let options = caps.as_ref().map(|c| c.values(feature.code)).unwrap_or(&[]);
        if !options.is_empty() {
            let labels: Vec<_> = options
                .iter()
                .map(|&v| vcp::value_label(feature.code, v))
                .collect();
            print!("   [{}]", labels.join(", "));
        }
        println!();
    }
    for cmd in vcp::COMMANDS {
        let known = cmd.vendor.is_none() || cmd.vendor == manufacturer.as_deref();
        if known && caps.as_ref().is_none_or(|c| cmd.supported_by(c)) {
            println!("  do {:<10}{}", cmd.name, cmd.description);
        }
    }
    Ok(())
}
