use crate::{
    adb::{Adb, quote},
    config::{self, Config},
    files::{self, Policy},
};
use anyhow::{Context, Result, bail, ensure};
use clap::{Args, Subcommand};
use serde_json::{Value, json};
use std::{
    fs,
    io::{self, IsTerminal},
    path::Path,
    process::{Command, Stdio},
    sync::atomic::Ordering,
    time::Duration,
};

#[derive(Args, Clone, Debug)]
pub struct CopyArgs {
    pub source: String,
    pub destination: String,
    #[arg(long)]
    pub verify: bool,
    /// Remove the source after SHA-256 verification. Requires --yes.
    #[arg(long = "move")]
    pub remove: bool,
}
#[derive(Subcommand, Clone, Debug)]
pub enum Files {
    List { path: String },
    Mkdir { path: String },
    Rename { path: String, new_path: String },
    Delete { path: String },
}
#[derive(Subcommand, Clone, Debug)]
pub enum Apps {
    List {
        #[arg(long, conflicts_with = "system")]
        user: bool,
        #[arg(long)]
        system: bool,
        search: Option<String>,
    },
    Details {
        package: String,
    },
    Open {
        package: String,
    },
    Stop {
        package: String,
    },
    Uninstall {
        package: String,
    },
    Clear {
        package: String,
    },
}
#[derive(Subcommand, Clone, Debug)]
pub enum Action {
    /// List USB, wireless and emulator targets.
    Devices,
    Doctor,
    /// Read a six-digit pairing code from stdin.
    Pair {
        address: String,
    },
    Connect {
        address: String,
    },
    Disconnect {
        address: String,
    },
    Info,
    Battery,
    Network,
    /// Snapshot or explicitly sample at the given interval in seconds.
    Performance {
        #[arg(long,value_parser=clap::value_parser!(u64).range(1..=3600))]
        watch: Option<u64>,
    },
    /// Preview a brightness change. Apply with --yes.
    Display {
        #[arg(long, conflicts_with = "restore")]
        brightness: Option<u8>,
        #[arg(long)]
        restore: bool,
    },
    #[command(subcommand)]
    Files(Files),
    Push(CopyArgs),
    Pull(CopyArgs),
    #[command(subcommand)]
    Apps(Apps),
    /// Install one APK or a set of split APKs.
    Install {
        #[arg(required = true)]
        apk: Vec<String>,
        #[arg(long)]
        update: bool,
    },
    Screenshot {
        output: String,
    },
    /// Record a silent MP4. Stop early with Ctrl+C.
    Record {
        output: String,
        #[arg(long,default_value="30",value_parser=clap::value_parser!(u16).range(1..=180))]
        seconds: u16,
        #[arg(long, default_value = "8000000")]
        bitrate: u32,
    },
    Mirror,
    Shell,
    Reboot {
        #[arg(value_parser=["system","recovery","bootloader","fastbootd"])]
        target: String,
    },
    /// Show settings or save one preference.
    Settings {
        #[arg(requires = "value")]
        key: Option<String>,
        #[arg(requires = "key")]
        value: Option<String>,
    },
}
impl Action {
    pub fn needs_device(&self) -> bool {
        !matches!(
            self,
            Self::Devices
                | Self::Doctor
                | Self::Settings { .. }
                | Self::Connect { .. }
                | Self::Disconnect { .. }
                | Self::Pair { .. }
        )
    }
    pub fn destructive(&self) -> bool {
        matches!(
            self,
            Self::Apps(Apps::Uninstall { .. } | Apps::Clear { .. })
                | Self::Reboot { .. }
                | Self::Files(Files::Delete { .. })
                | Self::Push(CopyArgs { remove: true, .. })
                | Self::Pull(CopyArgs { remove: true, .. })
                | Self::Install { update: true, .. }
        )
    }
}
fn snapshot(a: &Adb, fields: &[(&str, &str)]) -> Result<Value> {
    let mut script = String::new();
    for (_, cmd) in fields {
        script.push_str(&format!("( {cmd} ) 2>/dev/null; printf '\\0'\n"));
    }
    let raw = a.shell(&script)?;
    let mut data = json!({});
    for ((key, _), s) in fields.iter().zip(raw.split('\0')) {
        let s = s.trim();
        data[*key] = if s.is_empty() || s == "null" {
            Value::Null
        } else {
            json!(s)
        };
    }
    Ok(data)
}
const BATTERY: &[(&str, &str)] = &[
    ("battery", "dumpsys battery"),
    (
        "current_now_uA_raw",
        "cat /sys/class/power_supply/battery/current_now",
    ),
    (
        "full_uAh",
        "cat /sys/class/power_supply/battery/charge_full",
    ),
];
fn battery(mut data: Value) -> Value {
    let raw = data["battery"].as_str().unwrap_or_default().to_owned();
    let field = |name: &str| {
        raw.lines().find_map(|line| {
            let (key, value) = line.split_once(':')?;
            (key.trim() == name).then(|| value.trim().parse::<i32>().ok())?
        })
    };
    let percent = match (field("level"), field("scale")) {
        (Some(n), Some(scale)) if scale > 0 => Some(100. * n as f64 / scale as f64),
        _ => None,
    };
    data["percent"] = json!(percent);
    data["temperature_c"] = json!(field("temperature").map(|n| n as f64 / 10.));
    data["voltage_mv"] = json!(field("voltage"));
    data["charging_status"] = json!(match field("status") {
        Some(2) => Some("charging"),
        Some(3) => Some("discharging"),
        Some(4) => Some("not charging"),
        Some(5) => Some("full"),
        _ => None,
    });
    data
}
const INFO: &[(&str, &str)] = &[
    ("model", "getprop ro.product.model"),
    ("android", "getprop ro.build.version.release"),
    ("api", "getprop ro.build.version.sdk"),
    ("build", "getprop ro.build.display.id"),
    ("kernel", "uname -r"),
    ("abi", "getprop ro.product.cpu.abi"),
    ("slot", "getprop ro.boot.slot_suffix"),
    ("uptime_seconds_idle_seconds", "cat /proc/uptime"),
    ("storage", "df -k /sdcard"),
    ("screen", "wm size"),
    (
        "battery",
        "dumpsys battery | grep -E 'level:|status:|scale:'",
    ),
];
const PERF: &[(&str, &str)] = &[
    ("cpu_ticks", "head -1 /proc/stat"),
    ("memory", "head -5 /proc/meminfo"),
    ("processes", "top -b -n 1 | head -20"),
    (
        "thermal_zones_raw",
        "cat /sys/class/thermal/thermal_zone*/temp",
    ),
    (
        "frequency_kHz",
        "cat /sys/devices/system/cpu/cpu*/cpufreq/scaling_cur_freq",
    ),
];
fn display(a: &Adb, brightness: Option<u8>, restore: bool, yes: bool) -> Result<Value> {
    let mut data = snapshot(
        a,
        &[
            ("size", "wm size"),
            ("dpi", "wm density"),
            ("brightness", "settings get system screen_brightness"),
            ("refresh", "dumpsys display | grep -i -m 1 'refreshRate'"),
        ],
    )?;
    if brightness.is_some() || restore {
        let serial = a.serial.as_ref().unwrap();
        let file = "brightness.json";
        let mut saved: Value = match fs::read(config::root()?.join(file)) {
            Ok(v) => serde_json::from_slice(&v)?,
            Err(e) if e.kind() == io::ErrorKind::NotFound => json!({}),
            Err(e) => return Err(e.into()),
        };
        let before = data["brightness"]
            .as_str()
            .context("Brightness unavailable")?
            .parse::<u32>()?;
        let after = if let Some(n) = brightness {
            u64::from(n)
        } else {
            saved[serial]
                .as_u64()
                .context("No saved brightness for this serial")?
        };
        data["preview"] = json!({"serial":serial,"from":before,"to":after,"apply":"--yes"});
        if yes {
            if saved[serial].is_null() {
                saved[serial] = json!(before);
                config::save(file, &saved.to_string())?;
            }
            a.shell(&format!("settings put system screen_brightness {after}"))?;
            ensure!(
                a.shell("settings get system screen_brightness")? == after.to_string(),
                "Device rejected brightness. Check adaptive brightness"
            );
            if restore {
                saved
                    .as_object_mut()
                    .context("Invalid brightness backup")?
                    .remove(serial);
                config::save(file, &saved.to_string())?;
            }
            data["brightness"] = json!(after);
        }
    }
    Ok(data)
}
fn package(a: &Adb, op: &Apps) -> Result<Value> {
    if let Apps::List {
        user,
        system,
        search,
    } = op
    {
        let mut rows = vec![];
        for (flag, kind) in [("-3", "user"), ("-s", "system")] {
            if (*user && kind == "system") || (*system && kind == "user") {
                continue;
            }
            for line in a.shell(&format!("pm list packages {flag}"))?.lines() {
                if let Some(name) = line.strip_prefix("package:")
                    && name.contains(search.as_deref().unwrap_or(""))
                {
                    rows.push(json!({"package":name,"kind":kind}));
                }
            }
        }
        return Ok(json!(rows));
    }
    let name = match op {
        Apps::Details { package }
        | Apps::Open { package }
        | Apps::Stop { package }
        | Apps::Uninstall { package }
        | Apps::Clear { package } => package,
        _ => unreachable!(),
    };
    ensure!(
        !name.is_empty()
            && name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'_'),
        "Invalid package name"
    );
    let s = match op {
        Apps::Details { .. } => {
            return snapshot(
                a,
                &[
                    (
                        "version",
                        &format!(
                            "dumpsys package {name} | grep -m 2 -E 'versionName=|versionCode='"
                        ),
                    ),
                    (
                        "apk_kib",
                        &format!(
                            "pm path {name} | while read -r x; do du -k \"${{x#path:}}\"; done"
                        ),
                    ),
                ],
            );
        }
        Apps::Open { .. } => a.shell(&format!(
            "monkey -p {name} -c android.intent.category.LAUNCHER 1"
        ))?,
        Apps::Stop { .. } => a.shell(&format!("am force-stop {name}"))?,
        Apps::Uninstall { .. } => a.run(&["uninstall", name])?,
        Apps::Clear { .. } => a.shell(&format!("pm clear {name}"))?,
        _ => unreachable!(),
    };
    ensure!(!s.contains("Failure") && !s.contains("Failed"), "{s}");
    Ok(json!(s))
}
pub fn execute(
    a: &mut Adb,
    c: &mut Config,
    op: &Action,
    yes: bool,
    overwrite: bool,
    code: Option<&str>,
) -> Result<Value> {
    use Action::*;
    if !op.needs_device() {
        a.serial = None;
    }
    ensure!(
        !(op.destructive() || overwrite) || yes,
        "Device {:?}, 1 operation {op:?}. Add --yes to confirm deletion, replacement or reboot",
        a.serial
    );
    let result = match op {
        Devices => json!(a.devices()?),
        Doctor => {
            let adb = a
                .run(&["version"])
                .map_err(|e| format!("{e:#}. Install Android Platform Tools and set --adb"));
            let scrcpy = Command::new(&c.scrcpy)
                .arg("--version")
                .output()
                .ok()
                .filter(|x| x.status.success())
                .map(|x| {
                    String::from_utf8_lossy(&x.stdout)
                        .lines()
                        .next()
                        .unwrap_or_default()
                        .to_string()
                })
                .unwrap_or_else(|| "Optional. Install scrcpy for mirroring".into());
            json!({"adb":adb.unwrap_or_else(|s|s),"scrcpy":scrcpy,"devices":a.devices().map(|v|json!(v)).unwrap_or_else(|e|json!(e.to_string()))})
        }
        Pair { address } | Connect { address } | Disconnect { address } => {
            ensure!(
                !address.starts_with('-')
                    && address.rsplit_once(':').is_some_and(
                        |(h, p)| !h.is_empty() && p.parse::<u16>().is_ok_and(|n| n > 0)
                    ),
                "Expected HOST:PORT"
            );
            let out = if matches!(op, Pair { .. }) {
                let code = code
                    .context("Supply the six-digit pairing code on stdin")?
                    .trim();
                ensure!(
                    code.len() == 6 && code.bytes().all(|b| b.is_ascii_digit()),
                    "Expected six digits"
                );
                let mut out = vec![];
                let line = format!("{code}\n");
                a.stream(
                    &["pair", address],
                    Some(&mut line.as_bytes()),
                    &mut out,
                    false,
                )
                .map_err(|_| anyhow::anyhow!("Pair failed. Check the code and port"))?;
                ensure!(
                    String::from_utf8_lossy(&out).contains("Successfully paired"),
                    "Pair failed. Check the code and port"
                );
                "Paired".to_string()
            } else {
                a.run(&[
                    if matches!(op, Connect { .. }) {
                        "connect"
                    } else {
                        "disconnect"
                    },
                    address,
                ])?
            };
            ensure!(!out.contains("failed") && !out.contains("cannot"), "{out}");
            json!(out)
        }
        Info => {
            let mut info = snapshot(a, INFO)?;
            info["serial"] = json!(a.serial);
            info
        }
        Battery => battery(snapshot(a, BATTERY)?),
        Network => snapshot(
            a,
            &[
                ("interfaces", "ip addr"),
                ("routes", "ip route"),
                ("wifi", "cmd wifi status"),
            ],
        )?,
        Performance { .. } => snapshot(a, PERF)?,
        Display {
            brightness,
            restore,
        } => display(a, *brightness, *restore, yes)?,
        Files(f) => {
            use crate::actions::Files::*;
            match f {
                List { path } => json!(files::list(a, path, true)?),
                Mkdir { path } => json!(files::mutate(a, true, "mkdir", path, None)?),
                Rename { path, new_path } => {
                    json!(files::mutate(a, true, "rename", path, Some(new_path))?)
                }
                Delete { path } => json!(files::mutate(a, true, "delete", path, None)?),
            }
        }
        Push(args) | Pull(args) => json!(files::transfer(
            a,
            &args.source,
            &args.destination,
            matches!(op, Push(_)),
            Policy {
                verify: c.verify || args.verify,
                remove: args.remove,
                overwrite
            }
        )?),
        Apps(app) => package(a, app)?,
        Install { apk, update } => {
            let mut args = vec![if apk.len() == 1 {
                "install"
            } else {
                "install-multiple"
            }];
            if *update {
                args.push("-r");
            }
            let paths = apk
                .iter()
                .map(|s| std::path::absolute(s).map(|p| p.display().to_string()))
                .collect::<io::Result<Vec<_>>>()?;
            args.extend(paths.iter().map(String::as_str));
            let out = a.run(&args)?;
            ensure!(out.contains("Success"), "Install failed. {out}");
            json!(out)
        }
        Screenshot { output } => {
            files::screenshot(a, Path::new(output), overwrite)?;
            json!(output)
        }
        Record {
            output,
            seconds,
            bitrate,
        } => record(a, output, *seconds, *bitrate, overwrite)?,
        Shell | Mirror => {
            let mut cmd = if matches!(op, Shell) {
                ensure!(
                    io::stdin().is_terminal() && io::stdout().is_terminal(),
                    "Open orbit shell in an interactive terminal"
                );
                let mut cmd = a.command();
                cmd.arg("shell");
                cmd
            } else {
                let mut cmd = Command::new(&c.scrcpy);
                cmd.env("ADB", &a.exe)
                    .args(["--serial", a.serial.as_ref().unwrap()]);
                cmd
            };
            let mut child = cmd
                .spawn()
                .context("Open session. Check doctor and terminal access")?;
            loop {
                if let Some(status) = child.try_wait()? {
                    ensure!(status.success(), "Session closed ({status})");
                    break;
                }
                if a.progress.check().is_err() {
                    let _ = child.kill();
                    child.wait()?;
                    a.progress.check()?;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            Value::Null
        }
        Reboot { target } => json!(a.run(match target.as_str() {
            "system" => &["reboot"][..],
            "fastbootd" => &["reboot", "fastboot"],
            "recovery" => &["reboot", "recovery"],
            _ => &["reboot", "bootloader"],
        })?),
        Settings { key, value } => {
            if let (Some(k), Some(v)) = (key, value) {
                match k.as_str() {
                    "adb" => c.adb = v.clone(),
                    "scrcpy" => c.scrcpy = v.clone(),
                    "folder" => {
                        ensure!(Path::new(v).is_dir(), "Choose an existing directory");
                        c.folder = v.clone()
                    }
                    "theme" if matches!(v.as_str(), "graphite" | "light" | "terminal") => {
                        c.theme = v.clone()
                    }
                    "verify" => c.verify = v.parse()?,
                    "shortcut" => c.shortcut = v.parse()?,
                    _ => bail!(
                        "Choose adb, scrcpy, folder, theme (graphite/light/terminal), verify or shortcut"
                    ),
                };
                c.save()?;
            }
            json!(c)
        }
    };
    Ok(result)
}

fn record(a: &Adb, output: &str, seconds: u16, bitrate: u32, overwrite: bool) -> Result<Value> {
    ensure!(
        output.to_lowercase().ends_with(".mp4") && bitrate > 0,
        "Choose a silent MP4 and positive bit rate"
    );
    ensure!(
        overwrite || !Path::new(output).try_exists()?,
        "Choose a new output path"
    );
    let dir = format!("/sdcard/{}", files::unique()?);
    let file = format!("{dir}/capture.mp4");
    a.shell(&format!("mkdir {}", quote(&dir)))?;
    let script = format!(
        "echo $$ > {dir}/pid; exec screenrecord --bit-rate {bitrate} --time-limit {seconds} {file}"
    );
    let mut ctrl = a.clone();
    ctrl.progress = Default::default();
    let result = (|| -> Result<Value> {
        let mut child = a
            .command()
            .args(["shell", "-T", &script])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        let start = std::time::Instant::now();
        let mut stopped = false;
        let status = loop {
            if let Some(status) = child.try_wait()? {
                break status;
            }
            if !stopped
                && (a.progress.stop.load(Ordering::Relaxed) || a.progress.check().is_err())
                && start.elapsed() > Duration::from_millis(500)
            {
                let _=ctrl.shell(&format!("p=$(cat {dir}/pid); case $p in ''|*[!0-9]*) exit 1;; esac; grep -qF {file} /proc/$p/cmdline && kill -2 $p"));
                stopped = true;
            }
            if start.elapsed() > Duration::from_secs(u64::from(seconds) + 15) {
                let _ = child.kill();
                child.wait()?;
                bail!("Screen recording timed out")
            }
            std::thread::sleep(Duration::from_millis(100));
        };
        a.progress.check()?;
        ensure!(
            status.success() || stopped,
            "Screen recording failed. Check screenrecord support, space and bit rate"
        );
        Ok(json!(files::transfer(
            a,
            &file,
            output,
            false,
            Policy {
                verify: true,
                remove: false,
                overwrite
            }
        )?))
    })();
    ctrl.shell(&format!("rm -f {file} {dir}/pid && rmdir {dir}"))
        .context("Check recording cleanup after reconnecting")?;
    result
}
