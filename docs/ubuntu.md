# OpenDM on Ubuntu

On Ubuntu the supported piece today is the `opendm` command. Bound to a
GNOME keyboard shortcut it does the job of the menu-bar app's shortcuts,
and it works on both Wayland and X11. The menu-bar app itself has not been
tried on Linux.

**The Linux backend compiles and its tests pass, but it has not yet been run
against a real monitor.** If something below doesn't work, please open an
issue with the output of `OPENDM_TRACE=1 opendm status`.

## 1. Install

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
4. Set the shortcut, for example Ctrl+Shift+A, to match the other computer.

If the picture moves but the keyboard and mouse don't, make the command

```
sh -c '/home/YOUR_USER/.local/bin/opendm do usb-next; /home/YOUR_USER/.local/bin/opendm toggle input "hdmi 1" thunderbolt'
```

## Notes

- Displays are found through `/sys/class/drm`, and failing that by looking
  for an EDID on each I2C bus (needed for NVIDIA's proprietary driver).
- With more than one monitor, pick one with `-d`, e.g. `opendm -d dell ...`.
