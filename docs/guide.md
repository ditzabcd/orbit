# Work with a device

Run `./orbit --help` or `./orbit files list --help` for exact arguments. Examples below assume `orbit` is on PATH. Use `./orbit` when running from the download folder. Inside Ctrl+K, quote paths with spaces using single quotes.

## Select a device

```sh
orbit devices --json
orbit --serial emulator-5554 info --json
orbit --adb /opt/platform-tools/adb doctor
```

For wireless debugging, open **Pair device with pairing code** on the phone. Run `orbit pair HOST:PAIR_PORT`, enter the code on standard input, then use `orbit connect HOST:CONNECT_PORT` with the port on the main Wireless debugging screen. Use `orbit disconnect HOST:CONNECT_PORT` to end the connection. Refresh the picker after connecting. Pairing codes are never saved. The standard ADB server may stay running.

## Manage files and conflicts

```sh
orbit files mkdir /sdcard/Download/Trip
orbit push './summer photo.jpg' /sdcard/Download/Trip/ --verify
orbit files rename '/sdcard/Download/Trip/summer photo.jpg' /sdcard/Download/Trip/day.jpg
orbit pull /sdcard/Download/Trip/day.jpg ./day.jpg --verify
```

Use a trailing slash for an Android destination folder. Local folders must already exist. Prefix names starting with `-` with `./`. The Files view skips links and names it cannot represent. Mark up to 256 regular files per batch. Directory deletion requires an empty folder.

- To replace an existing regular file, add `--overwrite --yes`. To delete the source after a verified transfer, add `--move --yes`. To delete one item, use `orbit files delete PATH --yes`.
- Enter `YES` at a UI confirmation after reviewing the serial, paths and effect. A failed batch stops at the first error. Completed items remain in place. Check both folders and select the remaining items before restarting.
- ORBIT streams to a temporary file in the destination directory and checks length before committing. SHA-256 needs `sha256sum` on Android. A disconnect may prevent removal of a remote temporary file. Reconnect to the same serial and inspect the reported temporary path before deleting it. Avoid concurrent edits during a move.

## Manage apps

```sh
orbit apps list --system settings
orbit apps details com.android.settings
orbit apps open com.android.settings
orbit install ./app.apk
orbit install ./base.apk ./config.en.apk --update --yes
```

`apps stop PACKAGE` force-stops an app. `apps clear PACKAGE --yes` erases its data. `apps uninstall PACKAGE --yes` removes it. Package details show APK disk usage when readable. App-private data size may be unavailable.

## Inspect and adjust the phone

```sh
orbit performance
orbit performance --watch 3
orbit battery --json
orbit network
orbit display --brightness 120
orbit display --brightness 120 --yes
orbit display --restore --yes
```

Sampling runs only on request. Ctrl+C stops a watch. `display` previews the change before `--yes` and stores the first original value per serial in `brightness.json`. Adaptive brightness can override manual changes. Resolution, density, refresh and network are read-only.

Battery output includes the Android service report. Compare `level` to `scale`. Android reports temperature in tenths of a degree Celsius and voltage in mV. Linux power-supply attributes conventionally report current in µA and charge in µAh. OEM sign conventions differ, so the raw current has no inferred direction. No health estimate is calculated. Thermal zone units vary by driver.

## Capture and interact

```sh
orbit screenshot ./screen.png
orbit record ./demo.mp4 --seconds 45 --bitrate 8000000
orbit mirror
orbit shell
```

Recording uses Android `screenrecord` for silent MP4 up to 180 seconds, subject to encoder limits. Stop early with Ctrl+C or the UI stop control. `mirror` launches a separately installed scrcpy. `shell` needs a terminal attached to ORBIT. Type `exit` to return. `orbit reboot TARGET --yes` requests `system`, `recovery`, `bootloader` or `fastbootd`. Availability depends on the device.

## Configure ORBIT

Use `orbit settings` to inspect the effective configuration. The desktop and terminal start with the dark red theme. Switch with `orbit settings theme light` or restore it with `orbit settings theme red`. Choose `terminal` for terminal defaults or set `NO_COLOR`. Enable verification with `orbit settings verify true`. The extra single-character copy shortcut should be an unused key.

```toml
adb = "adb"
scrcpy = "scrcpy"
theme = "red"
verify = false
shortcut = "c"
bookmarks = ["1:/sdcard/Download"]
```

Set `folder` to an existing local directory. ADB lookup uses `--adb`, then configuration, then the platform executable on PATH.

## Script against the CLI

`--json` returns one UTF-8 document on stdout. Diagnostics and transfer progress use stderr. Interactive sessions require a terminal. Use `--json` on a watch to return up to the last 60 samples when stopped between samples.

```json
{"ok":true,"data":[{"serial":"DEMO","state":"device","model":"Pixel 8","connection":"USB"}]}
```

```json
{"ok":false,"code":3,"error":"Connect one device or choose --serial from orbit devices"}
```

`data` is a list for devices, files and packages, an object for snapshots, a string for a path or command output, or null for an action without output. Unavailable snapshot fields can be null. Treat diagnostic strings as human-readable.

| Exit | Meaning |
| --- | --- |
| 0 | Completed, including help and diagnostic reports |
| 2 | CLI syntax or incompatible modes |
| 3 | Missing, ambiguous or unavailable target |
| 4 | Operation, confirmation, configuration or environment error |
| 130 | Cancelled operation |
