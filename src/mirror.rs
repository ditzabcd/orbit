use crate::{Adb, Config, adb::clean};
use anyhow::{Context, Result, ensure};
use flate2::read::GzDecoder;
use nix::{sys::signal::{Signal, kill}, unistd::Pid};
use std::{
    fs::{self, File},
    io::{self, Read},
    os::unix::fs::PermissionsExt,
    process::{Command, Stdio},
    thread,
    time::Duration,
};
use tempfile::TempDir;

#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum Profile {
    Smooth,
    Lite,
}

impl Profile {
    pub fn label(self) -> &'static str {
        match self {
            Self::Smooth => "Smooth · 1280 px · 60 fps · 4 Mbps",
            Self::Lite => "Lite · 854 px · 30 fps · 2 Mbps",
        }
    }
}

// The old default was the bare command name. Explicit paths still override the bundle.
fn prepare(c: &Config) -> Result<(Command, Option<TempDir>)> {
    if !matches!(c.scrcpy.as_str(), "bundled" | "scrcpy") {
        return Ok((Command::new(&c.scrcpy), None));
    }
    let dir = tempfile::Builder::new().prefix("orbit-mirror-").tempdir()?;
    let client = dir.path().join("scrcpy");
    let server = dir.path().join("scrcpy-server");
    let icon = dir.path().join("icon.png");
    let mut decoder = GzDecoder::new(&include_bytes!("../mirror-assets/client.gz")[..]);
    io::copy(&mut decoder, &mut File::create(&client)?)?;
    fs::set_permissions(&client, fs::Permissions::from_mode(0o700))?;
    fs::write(&server, include_bytes!("../mirror-assets/server"))?;
    fs::write(&icon, include_bytes!("../mirror-assets/icon.png"))?;
    let mut cmd = Command::new(client);
    cmd.env("SCRCPY_SERVER_PATH", server).env("SCRCPY_ICON_PATH", icon);
    Ok((cmd, Some(dir)))
}

const START: &str = "Cannot start scrcpy. Check TMPDIR execution permissions or run ./orbit settings scrcpy bundled";

pub fn doctor(c: &Config) -> Result<String> {
    let (mut cmd, bundle) = prepare(c).context("Prepare scrcpy in TMPDIR")?;
    let out = cmd.arg("--version").output().context(START)?;
    ensure!(out.status.success(), "{START}");
    let source = if bundle.is_some() { "bundled" } else { "external" };
    let version = String::from_utf8_lossy(&out.stdout);
    Ok(format!("{} ({source})", version.lines().next().unwrap_or("scrcpy")))
}

pub fn run(a: &Adb, c: &Config, profile: Profile, audio: bool) -> Result<()> {
    let serial = a.serial.as_deref().context("Select a phone first")?;
    ensure!(std::env::var_os("DISPLAY").is_some() || std::env::var_os("WAYLAND_DISPLAY").is_some(), "Mirror needs an X11 or Wayland session");
    let (mut cmd, _bundle) = prepare(c).context("Prepare scrcpy in TMPDIR")?;
    cmd.env("ADB", &a.exe).args(["--serial", serial, "--window-title=ORBIT Mirror", "--video-codec=h264", "--video-buffer=0", "--no-mipmaps", "--verbosity=warn"]);
    cmd.args(match profile {
        Profile::Smooth => ["--max-size=1280", "--max-fps=60", "--video-bit-rate=4M"],
        Profile::Lite => ["--max-size=854", "--max-fps=30", "--video-bit-rate=2M"],
    });
    cmd.arg(if audio { "--audio-codec=opus" } else { "--no-audio" });
    a.progress.check()?;
    let mut child = cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn().context(START)?;
    let mut stderr = child.stderr.take().unwrap();
    let diagnostics = thread::spawn(move || {
        let mut tail = Vec::new();
        let mut buf = [0; 1024];
        while let Ok(n @ 1..) = stderr.read(&mut buf) {
            tail.extend_from_slice(&buf[..n]);
            if tail.len() > 2048 {
                tail.drain(..tail.len()-2048);
            }
        }
        clean(String::from_utf8_lossy(&tail).trim())
    });
    let mut stopping = 0;
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if a.progress.check().is_err() {
            if stopping == 0 {
                let _ = kill(Pid::from_raw(child.id() as i32), Signal::SIGTERM);
            } else if stopping == 20 {
                let _ = child.kill();
                break child.wait()?;
            }
            stopping += 1;
        }
        thread::sleep(Duration::from_millis(100));
    };
    let detail = diagnostics.join().unwrap_or_default();
    a.progress.check()?;
    ensure!(status.success(), "Mirror failed ({status}). Check the connection and try --profile lite. {detail}");
    Ok(())
}
