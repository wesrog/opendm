# OpenDM

An open-source monitor manager: brightness, contrast, volume, input switching
and color presets for external displays, from the menu bar or the command
line. It talks standard DDC/CI, so it works with most monitors, not one
vendor's.

Not affiliated with or endorsed by Dell.

<p>
  <img src="docs/panel.png" width="340" alt="The OpenDM menu-bar panel for a Dell U3224KB: brightness, contrast and volume sliders, input, color preset and PiP/PbP buttons, and buttons to switch USB to the other computer and swap PiP pictures.">
  <img src="docs/shortcuts.png" width="340" align="top" alt="The Shortcuts &amp; settings screen: collapsible shortcut groups for Brightness &amp; sound, Inputs &amp; KVM (3 set), Color and PiP/PbP, plus options to move USB with the input and to open at login.">
</p>

## Status

Early. Developed and tested against a Dell U3224KB on an Apple Silicon Mac.

| Platform | Command line | Menu-bar app |
| --- | --- | --- |
| macOS, Apple Silicon | Works | Works |
| macOS, Intel | Not implemented | Not implemented |
| Linux | Written, compiles, **never run against a real monitor** | Builds and starts; **never run on a real desktop** |
| Windows | Written, compiles, **never run at all** | Not tried |

Known macOS limits: the built-in HDMI port on some Macs, and most DisplayLink
docks, don't pass DDC/CI through.

On Linux, see [docs/ubuntu.md](docs/ubuntu.md) for the tray app, setup,
and binding the `opendm` command to a desktop keyboard shortcut.

## Features

- Brightness, contrast, volume, input, color preset, power
- Global keyboard shortcuts for any of them (switch to an input, brightness
  up/down, ...)
- Launch at login
- Follow the laptop's brightness: monitors get brighter and dimmer with the
  built-in screen (brightness keys and automatic adjustment included), with
  an offset because two panels at the same setting are rarely equally bright
- Dell extras, on Dell monitors that advertise them: built-in KVM (move the
  USB ports to the other computer), PiP/PbP mode and sub-picture input,
  PiP position, swap PiP pictures. Dell doesn't document these; the commands come from
  community reverse engineering of sibling models and are **experimental**.

### PiP position

A Dell monitor can only be told "move the PiP window to the next corner",
and never says where the window is. OpenDM's four corner buttons therefore
keep count: they assume the order of the monitor's own menu (top right, top
left, bottom right, bottom left) and step round to the corner you pick. If
the highlighted corner doesn't match the screen (after using the monitor's
buttons, say), click "Wrong corner?" and then the corner the window is
really in.

### Switching computers with a monitor's KVM

In *Shortcuts & settings*, bind a shortcut to "Switch between <this
computer's input> and <the other's>" (one key that flips back and forth), or
to "Switch to <input>" for a fixed destination. Many monitors move their USB ports along with the
input by themselves. If your keyboard and mouse stay behind, turn on
"Move USB with the input (KVM)", or bind "Switch USB to other computer"
separately.

A shortcut only works on the computer whose keyboard is typing it, so
switching *back* needs OpenDM (or the monitor's own buttons) on the other
computer too.

## Install

Downloads are on the [releases page](https://github.com/wesrog/opendm/releases).

**macOS (Apple Silicon).** Download `OpenDM-…-macos-arm64.zip`, unzip it and
move `OpenDM.app` to Applications. The app is not signed with an Apple
Developer ID, so macOS will refuse the first launch: Control-click the app,
choose Open, then Open again (or run
`xattr -dr com.apple.quarantine /Applications/OpenDM.app`).

**Ubuntu / Debian.** Download `opendm_…_amd64.deb` (or `arm64`) and install
it with `sudo apt install ./opendm_*.deb`: the tray app, the `opendm`
command and the device permissions in one go. See
[docs/ubuntu.md](docs/ubuntu.md).

**Other Linux.** `opendm-cli-…-linux-x86_64.tar.gz` (or `aarch64`) is the
command alone, as a single static binary.

**From a checkout on macOS:** `./scripts/install-macos.sh` builds the app
and installs it into /Applications.

## Build and run

Needs Rust 1.88 or newer.

```sh
cargo run -p opendm-app          # menu-bar app
cargo run -p opendm-cli -- list  # command line
cargo test
./scripts/bundle-macos.sh        # release build: target/OpenDM.app
```

Left-click the menu-bar icon for the panel; right-click to quit. Settings
are stored in `~/Library/Application Support/org.opendm.app/config.json`.

## Command line

```sh
opendm list                    # displays that answer DDC/CI
opendm status                  # current settings and supported values
opendm get brightness
opendm set brightness 60
opendm set brightness +10      # relative, clamped to the display's range
opendm set input "hdmi 1"      # by name, or by value: opendm set input 0x11
opendm toggle input thunderbolt "hdmi 1"   # flip between two inputs
opendm set pip pbp             # Dell: off, "pip small", "pip large", pbp
opendm do usb-next             # Dell KVM: USB ports to the next computer
opendm do pip-swap             # Dell: swap main and sub picture
opendm do pip-move             # Dell: move the PiP window to the next corner
opendm get 0xDC                # any VCP code, in hex
opendm caps                    # the display's raw capability string
opendm -d u3224 set volume 20  # pick a display by number, name or ID
```

Set `OPENDM_TRACE=1` to print the raw DDC/CI bytes, which is what to attach
when reporting a monitor that misbehaves.

## Layout

- `crates/opendm-core`: the DDC/CI protocol, capability-string and EDID
  parsing (platform independent and unit tested), the feature tables in
  `vcp.rs`, and one backend per OS in `src/backend/`. macOS and Linux
  implement `Transport` (write bytes, read bytes); Windows, which hides the
  bus, implements the higher-level `Control`.
- `crates/opendm-cli`: the `opendm` command.
- `app`: the menu-bar app (Tauri; the panel is plain HTML/JS in `app/ui`).

## Roadmap

- Test and fix the Linux and Windows backends on real hardware; tray app on
  Windows
- Intel Macs
- More Dell extras (the remaining preset modes and unidentified codes)
- Window layouts (the "Easy Arrange" idea)
- Webcam, keyboard and mouse settings
- On-screen feedback when a shortcut fires

## License

MIT or Apache-2.0, at your option.
