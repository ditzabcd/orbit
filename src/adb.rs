use anyhow::{Context, Result, bail, ensure};
use serde::Serialize;
use std::{
    io::{Read, Write},
    process::{Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

#[derive(Debug)]
pub struct Unavailable(pub String);
impl std::fmt::Display for Unavailable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for Unavailable {}

#[derive(Default)]
pub struct Progress {
    pub cancel: AtomicBool,
    pub stop: AtomicBool,
    pub bytes: AtomicU64,
    pub total: AtomicU64,
    pub cli: bool,
}
impl Progress {
    pub fn check(&self) -> Result<()> {
        ensure!(!self.cancel.load(Ordering::Relaxed), "Cancelled");
        Ok(())
    }
    pub fn label(&self, start: Instant) -> String {
        let n = self.bytes.load(Ordering::Relaxed);
        let total = self.total.load(Ordering::Relaxed);
        let speed = n as f64 / start.elapsed().as_secs_f64().max(0.001);
        let eta = if total > 0 && speed > 0.0 {
            format!(
                " / {total} B   ETA {:.0}s",
                total.saturating_sub(n) as f64 / speed
            )
        } else {
            String::new()
        };
        format!("{n} B{eta}   {:.1} MiB/s", speed / 1048576.)
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Device {
    pub serial: String,
    pub state: String,
    pub model: String,
    pub connection: String,
}
impl Device {
    pub fn label(&self) -> String {
        let state = if self.state == "device" {
            "connected"
        } else {
            &self.state
        };
        format!(
            "{}  /  {}    {}  {}",
            self.model, self.serial, self.connection, state
        )
    }
}
pub fn parse_devices(s: &str) -> Vec<Device> {
    s.lines()
        .filter(|l| !l.starts_with("List of") && !l.starts_with('*'))
        .filter_map(|l| {
            let mut fields = l.split_whitespace();
            let serial = fields.next()?;
            let state = match fields.next()? {
                "no" => "no permissions (check USB drivers or udev)",
                "unauthorized" => "unauthorized (approve the phone prompt)",
                "offline" => "offline (reconnect and refresh)",
                x => x,
            };
            let model = fields
                .find_map(|x| x.strip_prefix("model:"))
                .unwrap_or("Android")
                .replace('_', " ");
            let connection = if serial.starts_with("emulator-") {
                "Emulator"
            } else if serial.contains(':') || serial.contains("_adb-tls") {
                "Wireless"
            } else {
                "USB"
            };
            Some(Device {
                serial: clean(serial),
                state: clean(state),
                model: clean(&model),
                connection: connection.into(),
            })
        })
        .collect()
}
pub fn choose(list: &[Device], serial: Option<&str>) -> Result<Device> {
    let device = match serial {
        Some(id) => list.iter().find(|d| d.serial == id),
        None if list.len() == 1 => list.first(),
        _ => None,
    }
    .ok_or_else(|| {
        Unavailable("Connect one device or choose --serial from orbit devices".into())
    })?;
    if device.state != "device" {
        return Err(Unavailable(device.label()).into());
    }
    Ok(device.clone())
}
pub fn quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}
pub fn clean(s: &str) -> String {
    s.chars()
        .map(|c| {
            if c.is_control() && c != '\n' {
                '�'
            } else {
                c
            }
        })
        .collect()
}
pub fn path(s: &str) -> Result<String> {
    ensure!(
        s.starts_with('/')
            && !s.chars().any(char::is_control)
            && !s.split('/').any(|x| matches!(x, "." | "..")),
        "Use an absolute Android path without control characters or dot segments"
    );
    Ok(quote(s))
}
#[derive(Clone)]
pub struct Adb {
    pub exe: String,
    pub serial: Option<String>,
    pub progress: Arc<Progress>,
}
impl Adb {
    pub fn command(&self) -> Command {
        let mut c = Command::new(&self.exe);
        if let Some(id) = &self.serial {
            c.args(["-s", id]);
        }
        c
    }
    pub fn devices(&self) -> Result<Vec<Device>> {
        let mut host = self.clone();
        host.serial = None;
        Ok(parse_devices(&host.run(&["devices", "-l"]).map_err(
            |e| Unavailable(format!("List devices failed: {e:#}. Check orbit doctor")),
        )?))
    }
    pub fn select(&mut self) -> Result<Device> {
        let device = choose(&self.devices()?, self.serial.as_deref())?;
        self.serial = Some(device.serial.clone());
        Ok(device)
    }
    pub fn shell(&self, script: &str) -> Result<String> {
        self.run(&["shell", "-T", script])
    }
    pub fn run(&self, args: &[&str]) -> Result<String> {
        let mut out = Vec::new();
        self.stream(args, None, &mut out, false)?;
        Ok(String::from_utf8_lossy(&out)
            .trim_end_matches(['\r', '\n'])
            .to_string())
    }
    pub fn stream(
        &self,
        args: &[&str],
        input: Option<&mut (dyn Read + Send)>,
        output: &mut (dyn Write + Send),
        transfer: bool,
    ) -> Result<()> {
        let p = &self.progress;
        p.check()?;
        let mut child = self
            .command()
            .args(args)
            .stdin(if input.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .context("Start ADB. Check Platform Tools or --adb")?;
        let mut stdout = child.stdout.take().unwrap();
        let stderr = child.stderr.take().unwrap();
        let stdin = child.stdin.take();
        let upload = input.is_some();
        let start = Instant::now();
        let copy = |r: &mut dyn Read, w: &mut dyn Write, count: bool| -> Result<()> {
            let mut buf = vec![0; 128 * 1024];
            let mut n = 0u64;
            let mut last = Instant::now();
            loop {
                let len = r.read(&mut buf)?;
                if len == 0 {
                    break;
                }
                n += len as u64;
                ensure!(
                    count || n <= 16 * 1024 * 1024,
                    "ADB response exceeds 16 MiB. Narrow the request"
                );
                w.write_all(&buf[..len])?;
                if count {
                    p.bytes.store(n, Ordering::Relaxed);
                    if p.cli && last.elapsed() > Duration::from_millis(300) {
                        eprintln!("{}", p.label(start));
                        last = Instant::now();
                    }
                }
            }
            Ok(())
        };
        let failed = AtomicBool::new(false);
        thread::scope(|scope| -> Result<()> {
            let writer = scope.spawn(|| {
                if let (Some(src), Some(mut dst)) = (input, stdin) {
                    let result = copy(src, &mut dst, transfer);
                    failed.fetch_or(result.is_err(), Ordering::Relaxed);
                    result
                } else {
                    Ok(())
                }
            });
            let reader = scope.spawn(|| {
                let result = copy(&mut stdout, output, transfer && !upload);
                failed.fetch_or(result.is_err(), Ordering::Relaxed);
                result
            });
            let errors = scope.spawn(move || {
                let mut s = Vec::new();
                stderr
                    .take(65536)
                    .read_to_end(&mut s)
                    .map(|_| String::from_utf8_lossy(&s).into_owned())
            });
            let mut activity = start;
            let mut bytes = 0;
            let mut timeout = false;
            let status = loop {
                if let Some(status) = child.try_wait()? {
                    break status;
                }
                let current = p.bytes.load(Ordering::Relaxed);
                if current != bytes {
                    bytes = current;
                    activity = Instant::now();
                }
                timeout = activity.elapsed() > Duration::from_secs(if transfer { 90 } else { 120 });
                if timeout || p.check().is_err() || failed.load(Ordering::Relaxed) {
                    let _ = child.kill();
                    break child.wait()?;
                }
                thread::sleep(Duration::from_millis(15));
            };
            p.check()?;
            ensure!(!timeout, "ADB timed out. Reconnect and retry");
            let error = errors.join().unwrap()?;
            reader.join().unwrap()?;
            if !status.success() {
                let msg = format!("ADB {} failed ({status}): {}", args[0], clean(error.trim()));
                if ["offline", "not found", "unauthorized", "disconnected"]
                    .iter()
                    .any(|w| error.contains(w))
                {
                    return Err(Unavailable(msg).into());
                }
                bail!("{msg}")
            }
            writer.join().unwrap()?;
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn never_retarget() {
        let list = parse_devices("List of devices attached\na offline\nb device model:Pixel_8\n");
        assert!(choose(&list, None).is_err());
        assert!(choose(&list, Some("a")).is_err());
        assert_eq!(choose(&list, Some("b")).unwrap().model, "Pixel 8");
        assert!(choose(&list[1..], Some("a")).is_err());
    }
    #[test]
    fn android_names() {
        assert_eq!(path("/a/-嘟 'b").unwrap(), "'/a/-嘟 '\\''b'");
        for x in ["../p", "/../a", "/a\n", "relative"] {
            assert!(path(x).is_err())
        }
        assert!(!clean("\x1b[31m").contains('\x1b'));
    }
}
