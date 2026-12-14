# ORBIT

Copy files between Linux and Android, manage apps, and check your phone from a desktop window, a terminal dashboard, or a script.

[![CI](https://github.com/ditzabcd/orbit/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/ditzabcd/orbit/actions/workflows/ci.yml) [![Release](https://img.shields.io/github/v/release/ditzabcd/orbit)](https://github.com/ditzabcd/orbit/releases/latest) [![Stars](https://img.shields.io/github/stars/ditzabcd/orbit)](https://github.com/ditzabcd/orbit/stargazers)

[Download orbit for Linux x86-64](https://github.com/ditzabcd/orbit/releases/latest/download/orbit) · [SHA256SUMS](https://github.com/ditzabcd/orbit/releases/latest/download/SHA256SUMS)

![ORBIT Files on Linux showing a synthetic USB device and two directories](docs/files.png)

## Connect your phone

Install [Android Platform Tools](https://developer.android.com/tools/releases/platform-tools) and put `adb` on PATH. Enable Developer options and USB debugging, connect a data cable, unlock your phone and approve the computer. ORBIT runs as one executable. Rust, root and a phone app are unnecessary.

## Run ORBIT on Linux

Download `orbit` and `SHA256SUMS` into the same directory. Verify the file and allow execution once.

```sh
sha256sum --check SHA256SUMS && chmod +x orbit
./orbit
```

Press `q` to quit the terminal dashboard. Use `./orbit -gui` for the desktop, `./orbit -tui` to request the dashboard explicitly or `./orbit --help` for the CLI.

```sh
./orbit doctor
./orbit devices --json
```

## Copy a file

Open Files, choose the source pane, mark files and press **F5** in the terminal or click the copy button in the window. Drop local files on the window to send them to the current Android folder. Use **Cancel** or press **x** in the terminal. In the CLI, press **Ctrl+C**.

```sh
./orbit files list /sdcard/Download
./orbit push ./photo.jpg /sdcard/Download/ --verify
./orbit pull /sdcard/Download/photo.jpg ./copy.jpg --verify
./orbit apps list --user
./orbit info --json
./orbit battery
./orbit screenshot ./screen.png
```

Use `--serial SERIAL` when two devices appear. Transfers copy regular files and refuse conflicts by default. A move requires verification. See [commands and recovery](docs/guide.md) before replacing or removing data.

## Terminal shortcuts

| Task | Keys |
| --- | --- |
| Switch pane, open, go up | Tab, Enter, Backspace or `h` |
| Navigate and mark | Arrows or `hjkl`, Space |
| Copy, move, rename, delete | F5, `m`, F2, Delete |
| Filter, sort, jump to path, create folder | `/`, `s`, `g`, `n` |
| Back, forward, save or open bookmark | `[`, `]`, `b`, `B` |
| Choose device, refresh, choose page | `d`, `r`, `1` through `0` |
| Command, help, back, quit | Ctrl+K, `?`, Esc, `q` |
| Start or stop 3-second sampling, cancel, retry | `p`, `x`, `t` |

Use Ctrl+K in either UI to run an ORBIT command without the executable name. With no arguments, ORBIT opens the dashboard in an interactive terminal and prints help in a pipeline.

## Troubleshooting

- **Unauthorized or offline** — unlock the phone, approve debugging and refresh. Try a different data cable or reconnect wireless debugging.
- **No permissions** — follow the [Linux udev instructions](https://developer.android.com/studio/run/device). Run `./orbit doctor` to check ADB and optional [scrcpy](https://github.com/Genymobile/scrcpy).
- **No display** — use CLI or TUI. The GUI needs OpenGL and X11 or Wayland. Install `libxkbcommon-x11-0` on Ubuntu for X11.
- **Configuration** — edit `$XDG_CONFIG_HOME/orbit/config.toml` (default `~/.config/orbit/config.toml`). Set `--adb PATH` to override the saved executable.
- **Update or uninstall** — restore any brightness change, close ORBIT, then replace or remove the executable. Delete the configuration directory to remove settings and bookmarks.

The build baseline is Ubuntu 22.04 x86-64 (glibc 2.35). Other Linux distributions may require additional graphics libraries. Android vendors can restrict individual operations. See [test coverage](docs/testing.md), [changes](CHANGELOG.md), [contributing](CONTRIBUTING.md) and [license status](LICENSE.md).
