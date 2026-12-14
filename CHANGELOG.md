# ORBIT 0.1.0

The first Linux x86-64 release includes a red desktop and terminal theme, a two-pane file manager, verified file transfers, package management, device snapshots, manual performance sampling, PNG and silent MP4 capture, and an interactive ADB shell.

Download `orbit` and `SHA256SUMS` to the same folder. Install Android Platform Tools separately. Mirroring needs scrcpy. The desktop needs OpenGL and X11 or Wayland. CI uses Ubuntu 22.04 with glibc 2.35.

```sh
sha256sum -c SHA256SUMS && chmod +x orbit
./orbit
```

Press `q` to exit. Use `./orbit -gui` for the desktop or `./orbit --help` for CLI commands. To update, close ORBIT and replace the executable, then verify it and restore execute permission.

Transfers operate on regular files. Directory deletion requires an empty directory. Android permissions and OEM restrictions affect telemetry, recording and reboot targets. See the [guide](https://github.com/ditzabcd/orbit/blob/main/docs/guide.md).
