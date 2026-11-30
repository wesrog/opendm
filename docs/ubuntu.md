# OpenDM on Ubuntu

There are two pieces: a tray app with the same panel as the macOS menu-bar
app, and the `opendm` command. Keyboard shortcuts go through the command,
bound to a GNOME shortcut, because apps can't claim global shortcuts on
Wayland.

**None of this has been run on a real Linux desktop or against a real
monitor yet.** The tray app builds and starts in a container; the Linux
backend compiles and its tests pass. If something below doesn't work,
please open an issue with the output of `OPENDM_TRACE=1 opendm status`.

## The quick way: the .deb

Download `opendm_…_amd64.deb` from the
[releases page](https://github.com/wesrog/opendm/releases) and install it:

```sh
sudo apt install ./opendm_*_amd64.deb
```

That installs the tray app (`opendm-app`, "OpenDM" in the app grid), the
`opendm` command in `/usr/bin`, loads the `i2c-dev` module now and on every
boot, and adds a device rule that lets the logged-in user reach the
monitors. Steps 1 and 2 below are then already done; log out and back in if
`opendm list` reports a permission problem.

How the tray app differs from the Mac one:

- Clicking the tray icon opens a menu with **Show OpenDM**, rather than the
  panel directly (Linux trays don't tell apps about clicks).
- On Wayland the panel opens wherever the desktop puts it, not under the
  icon (apps can't position their own windows there).
- On a desktop with no tray, start OpenDM again from the app grid: that
  opens the running copy's panel.
- Shortcuts set in the panel only work on X11. On Wayland use step 4.

## 1. Install the command by hand

Download the static binary from the
[releases page](https://github.com/wesrog/opendm/releases) (`x86_64` for
most PCs; `uname -m` tells you) and put it on your path:

```sh
tar -xzf opendm-cli-*-linux-x86_64.tar.gz
mkdir -p ~/.local/bin && mv opendm ~/.local/bin/
```

This puts the program at `~/.local/bin/opendm`.

<details>
<summary>Or build from source</summary>

Ubuntu's packaged Rust is too old (OpenDM needs 1.88 or newer), so use
rustup:

```sh
sudo apt install build-essential curl
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
. "$HOME/.cargo/env"
cargo install --locked --git https://github.com/wesrog/opendm opendm-cli
```

The program is then at `~/.cargo/bin/opendm`; use that path below.

</details>

## 2. Allow access to the monitor

OpenDM talks to the monitor over the kernel's I2C interface.

```sh
sudo modprobe i2c-dev                                   # now
echo i2c-dev | sudo tee /etc/modules-load.d/i2c-dev.conf   # and on every boot
sudo apt install i2c-tools                              # provides the i2c group's device rules
sudo usermod -aG i2c "$USER"
```

Log out and back in so the group change takes effect.

## 3. Check it works

```sh
opendm list      # should show your monitor
opendm status    # current settings and what it supports
```

If `list` finds nothing, the error says whether the module or the
permission is missing. Also check that DDC/CI is enabled in the monitor's
on-screen menu.

## 4. Bind a shortcut to switch computers

`opendm toggle input A B` goes to `B` if the monitor is on `A`, and to `A`
otherwise. `opendm status` lists the input names your monitor has.

1. Open **Settings → Keyboard → View and Customize Shortcuts → Custom
   Shortcuts** and add one.
2. Name: `Switch computer`
3. Command, with the full path (GNOME may not search `~/.local/bin`) and the
   two inputs your computers are on:

   ```
   /home/YOUR_USER/.local/bin/opendm toggle input "hdmi 1" thunderbolt
   ```
   With the .deb the command is simply `opendm toggle input "hdmi 1" thunderbolt`.
4. Set the shortcut, for example Ctrl+Shift+A, to match the other computer.

If the picture moves but the keyboard and mouse don't, make the command

```
sh -c '/home/YOUR_USER/.local/bin/opendm do usb-next; /home/YOUR_USER/.local/bin/opendm toggle input "hdmi 1" thunderbolt'
```

## Notes

- Displays are found through `/sys/class/drm`, and failing that by looking
  for an EDID on each I2C bus (needed for NVIDIA's proprietary driver).
- With more than one monitor, pick one with `-d`, e.g. `opendm -d dell ...`.
