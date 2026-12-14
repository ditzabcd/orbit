use crate::{
    Cli, Config,
    actions::{Action, CopyArgs, execute},
    adb::{Adb, Device, Progress, choose, clean},
    files::{self, Entry, join},
    text,
};
use anyhow::{Context, Result, ensure};
use clap::Parser;
use std::{
    collections::BTreeSet,
    path::Path,
    sync::{Arc, atomic::Ordering},
    thread::JoinHandle,
    time::{Duration, Instant},
};
pub const NAV: [&str; 10] = [
    "Files",
    "Apps",
    "Device",
    "Battery",
    "Performance",
    "Display",
    "Network",
    "Capture",
    "Shell",
    "Settings",
];
pub const COMMANDS: [&str; 10] = [
    "",
    "apps list",
    "info",
    "battery",
    "performance",
    "display",
    "network",
    "screenshot screen.png",
    "shell",
    "settings",
];
pub const KEYS: &str = "Tab switch pane    arrows / hjkl navigate    Enter open\nSpace mark    F5 copy    m move    Del delete    F2 rename    n mkdir\n/ filter    s sort    b bookmark    B bookmarks    [ ] back / forward\nCtrl+K command (CLI syntax)    1-9,0 pages    d devices    r refresh\np start / stop sampling    x cancel    t retry    Esc back    q quit\nCommands: apps list --user, install FILE, pair HOST:PORT, record FILE.mp4";
#[derive(Default)]
pub struct Pane {
    pub dir: String,
    pub rows: Vec<Entry>,
    pub index: usize,
    pub selected: BTreeSet<String>,
    pub filter: String,
    pub by_size: bool,
    back: Vec<String>,
    forward: Vec<String>,
}
impl Pane {
    pub fn visible(&self) -> Vec<&Entry> {
        let query = self.filter.to_lowercase();
        self.rows
            .iter()
            .filter(|e| query.is_empty() || e.name.to_lowercase().contains(&query))
            .collect()
    }
    pub fn sort(&mut self) {
        if self.by_size {
            self.rows.sort_by_key(|e| std::cmp::Reverse(e.size));
        } else {
            self.rows
                .sort_by(|x, y| y.dir.cmp(&x.dir).then(x.name.cmp(&y.name)));
        }
    }
    pub fn names(&self) -> Vec<String> {
        if self.selected.is_empty() {
            self.visible()
                .get(self.index)
                .map(|e| vec![e.name.clone()])
                .unwrap_or_default()
        } else {
            self.selected.iter().cloned().collect()
        }
    }
    pub fn mark(&mut self) {
        if let Some(name) = self.visible().get(self.index).map(|e| e.name.clone())
            && !self.selected.remove(&name)
        {
            self.selected.insert(name);
        }
    }
    pub fn row(&self, i: usize, e: &Entry) -> String {
        format!(
            "{} {}{}",
            if self.selected.contains(&e.name) {
                "+"
            } else if i == self.index {
                ">"
            } else {
                " "
            },
            e.name,
            if e.dir { "/" } else { "" }
        )
    }
}
pub fn size(n: Option<u64>) -> String {
    match n {
        None => String::new(),
        Some(n) if n < 1024 => format!("{n} B"),
        Some(n) if n < 1048576 => format!("{:.1} KiB", n as f64 / 1024.),
        Some(n) => format!("{:.1} MiB", n as f64 / 1048576.),
    }
}
#[derive(Clone)]
pub enum Job {
    Commands(Vec<Action>, bool, bool),
    Edit(bool, String, Vec<String>, Option<String>),
}
struct Worker {
    handle: JoinHandle<Result<(String, Config)>>,
    start: Instant,
    p: Arc<Progress>,
    recording: bool,
}
pub struct Model {
    pub adb: Adb,
    pub cfg: Config,
    pub devices: Vec<Device>,
    pub label: String,
    pub picker: bool,
    pub cursor: usize,
    pub panes: [Pane; 2],
    pub side: usize,
    pub page: usize,
    pub message: String,
    pub report: String,
    pub offset: usize,
    pub prompt: String,
    pub input: String,
    pub confirm: Option<Job>,
    pub help: bool,
    pub shell: bool,
    worker: Option<Worker>,
    last: Option<Job>,
    pair: Option<Action>,
    pub sampling: Option<Instant>,
    pub error: bool,
}
impl Model {
    pub fn new(adb: Adb, cfg: Config) -> Self {
        let mut m = Self::empty(adb, cfg);
        m.discover(true);
        m
    }
    pub fn empty(adb: Adb, cfg: Config) -> Self {
        Self {
            panes: [
                Pane {
                    dir: cfg.folder.clone(),
                    ..Default::default()
                },
                Pane {
                    dir: "/sdcard/Download".into(),
                    ..Default::default()
                },
            ],
            adb,
            cfg,
            devices: vec![],
            label: "Select device".into(),
            picker: true,
            cursor: 0,
            side: 0,
            page: 0,
            message: String::new(),
            report: String::new(),
            offset: 0,
            prompt: String::new(),
            input: String::new(),
            confirm: None,
            help: false,
            shell: false,
            worker: None,
            last: None,
            pair: None,
            sampling: None,
            error: false,
        }
    }
    pub fn discover(&mut self, auto: bool) {
        if self.busy() {
            return;
        }
        self.escape();
        self.last = None;
        self.picker = true;
        self.cursor = 0;
        self.devices.clear();
        match self.adb.devices() {
            Ok(list) => {
                self.devices = list;
                if auto && let Ok(d) = choose(&self.devices, self.adb.serial.as_deref()) {
                    self.select(d);
                } else {
                    self.message = "Choose a device or use Ctrl+K to connect. R refreshes".into();
                }
            }
            Err(e) => self.failure(e),
        }
    }
    pub fn select(&mut self, d: Device) {
        if self.busy() {
            return;
        }
        if d.state != "device" {
            self.message = d.state;
            return;
        }
        self.escape();
        self.label = d.label();
        self.adb.serial = Some(d.serial);
        self.picker = false;
        self.last = None;
        self.report.clear();
        self.panes[1] = Pane {
            dir: "/sdcard/Download".into(),
            ..Default::default()
        };
        self.page = 0;
        self.refresh();
    }
    pub fn failure(&mut self, e: anyhow::Error) {
        self.message = clean(&format!("{e:#}"));
        self.error = true;
        self.sampling = None;
    }
    pub fn refresh(&mut self) {
        if self.busy() {
            return;
        }
        self.error = false;
        self.message.clear();
        if self.picker {
            self.discover(false);
            return;
        }
        for i in 0..2 {
            let dir = self.panes[i].dir.clone();
            self.panes[i].rows.clear();
            self.load(i, dir);
        }
    }
    fn load(&mut self, i: usize, dir: String) -> bool {
        match files::list(&self.adb, &dir, i == 1) {
            Ok(rows) => {
                let p = &mut self.panes[i];
                p.dir = dir;
                p.rows = rows;
                p.sort();
                p.index = 0;
                p.selected.clear();
                p.filter.clear();
                true
            }
            Err(e) => {
                self.failure(e.context(format!(
                    "Open {dir}. Check permissions or choose another folder"
                )));
                false
            }
        }
    }
    pub fn navigate(&mut self, dir: String) {
        if self.busy() {
            return;
        }
        let i = self.side;
        let old = self.panes[i].dir.clone();
        if old != dir && self.load(i, dir) {
            self.panes[i].back.push(old);
            self.panes[i].forward.clear();
        }
    }
    pub fn history(&mut self, back: bool) {
        if self.busy() {
            return;
        }
        let i = self.side;
        let p = &mut self.panes[i];
        let old = p.dir.clone();
        let next = if back { p.back.pop() } else { p.forward.pop() };
        if let Some(dir) = next
            && self.load(i, dir)
        {
            let p = &mut self.panes[i];
            if back {
                p.forward.push(old)
            } else {
                p.back.push(old)
            }
        }
    }
    pub fn up(&mut self) {
        let dir = &self.panes[self.side].dir;
        if self.side == 1 {
            if let Some((parent, _)) = dir.rsplit_once('/') {
                self.navigate(if parent.is_empty() {
                    "/".into()
                } else {
                    parent.into()
                });
            }
        } else if let Some(p) = Path::new(dir).parent() {
            self.navigate(p.display().to_string());
        }
    }
    pub fn open(&mut self) {
        if self.picker {
            if let Some(d) = self.devices.get(self.cursor) {
                self.select(d.clone())
            }
            return;
        }
        let p = &self.panes[self.side];
        if let Some(e) = p.visible().get(p.index)
            && e.dir
        {
            self.navigate(join(&p.dir, &e.name, self.side == 1));
        }
    }
    pub fn page(&mut self, n: usize) {
        if self.busy() {
            self.message = "Stop the current operation first".into();
            return;
        }
        self.escape();
        self.page = n;
        self.offset = 0;
        self.report.clear();
        self.help = false;
        match n {
            0 => self.refresh(),
            7 | 8 => self.ask("Command", COMMANDS[n]),
            _ => {
                self.ask("Command", COMMANDS[n]);
                self.submit()
            }
        }
    }
    pub fn ask(&mut self, label: &str, initial: &str) {
        self.help = false;
        self.prompt = label.into();
        self.input = initial.into();
    }
    pub fn escape(&mut self) {
        self.prompt.clear();
        self.input.clear();
        self.confirm = None;
        self.pair = None;
        self.help = false;
        self.report.clear();
        self.page = 0;
        self.sampling = None;
    }
    pub fn submit(&mut self) {
        if let Err(e) = self.accept() {
            self.failure(e)
        }
    }
    fn accept(&mut self) -> Result<()> {
        let line = std::mem::take(&mut self.input);
        let prompt = std::mem::take(&mut self.prompt);
        let i = self.side;
        let p = &mut self.panes[i];
        match prompt.as_str() {
            "Filter" => {
                p.filter = line;
                p.index = 0;
            }
            "Path" => self.navigate(line),
            "Bookmark" => {
                let key = format!("{i}:");
                let dir = self
                    .cfg
                    .bookmarks
                    .iter()
                    .filter_map(|x| x.strip_prefix(&key))
                    .nth(
                        line.parse::<usize>()?
                            .checked_sub(1)
                            .context("Choose a bookmark number")?,
                    )
                    .context("Unknown bookmark")?
                    .to_owned();
                self.report.clear();
                self.navigate(dir)
            }
            "Rename" | "New folder" => {
                ensure!(
                    !line.is_empty()
                        && !line.contains(['/', '\\'])
                        && !matches!(line.as_str(), "." | ".."),
                    "Enter one name"
                );
                let dest = join(&p.dir, &line, i == 1);
                let job = if prompt == "Rename" {
                    let name = p.names();
                    ensure!(name.len() == 1, "Select one item");
                    Job::Edit(
                        i == 1,
                        "rename".into(),
                        vec![join(&p.dir, &name[0], i == 1)],
                        Some(dest),
                    )
                } else {
                    Job::Edit(i == 1, "mkdir".into(), vec![dest], None)
                };
                self.start(job, None)
            }
            "Pairing code" => {
                let op = self.pair.take().context("Start pairing again")?;
                self.start(Job::Commands(vec![op], false, false), Some(line))
            }
            "Confirm YES" => {
                let job = self.confirm.take().context("Expired confirmation")?;
                ensure!(line == "YES", "Cancelled");
                self.start(job, None)
            }
            _ => {
                let args = shlex::split(&line).context("Check quotes")?;
                let cli = Cli::try_parse_from(std::iter::once("orbit".to_string()).chain(args))?;
                ensure!(
                    cli.serial.is_none() && cli.adb.is_none(),
                    "Use the device picker to switch targets or settings to change ADB"
                );
                let op = cli
                    .action
                    .context("Enter a CLI command, e.g. devices, info or apps list")?;
                ensure!(!op.needs_device() || !self.picker, "Select a device first");
                match op {
                    Action::Shell => self.shell = true,
                    Action::Performance { watch: Some(_) } => {
                        anyhow::bail!("Use Start on Performance or press p in the terminal")
                    }
                    Action::Pair { .. } => {
                        self.pair = Some(op);
                        self.ask("Pairing code", "")
                    }
                    _ => {
                        let destructive = op.destructive() || cli.overwrite || cli.yes;
                        self.schedule(Job::Commands(vec![op], cli.overwrite, cli.yes), destructive)
                    }
                }
            }
        }
        Ok(())
    }
    pub fn bookmark(&mut self, show: bool) {
        let i = self.side;
        if show {
            let key = format!("{i}:");
            self.report = self
                .cfg
                .bookmarks
                .iter()
                .filter_map(|x| x.strip_prefix(&key))
                .enumerate()
                .map(|(i, x)| format!("{}  {x}", i + 1))
                .collect::<Vec<_>>()
                .join("\n");
            self.ask("Bookmark", "");
        } else {
            let entry = format!("{i}:{}", self.panes[i].dir);
            if !self.cfg.bookmarks.contains(&entry) {
                self.cfg.bookmarks.push(entry);
                if let Err(e) = self.cfg.save() {
                    self.failure(e);
                    return;
                }
            }
            self.message = "Bookmark saved".into();
        }
    }
    pub fn delete(&mut self) {
        let i = self.side;
        let p = &self.panes[i];
        let names = p.names().iter().map(|n| join(&p.dir, n, i == 1)).collect();
        self.schedule(Job::Edit(i == 1, "delete".into(), names, None), true);
    }
    pub fn copy(&mut self, remove: bool, dropped: Option<Vec<String>>) {
        let i = if dropped.is_some() { 0 } else { self.side };
        let p = &self.panes[i];
        let dest = &self.panes[1 - i].dir;
        let sources =
            dropped.unwrap_or_else(|| p.names().iter().map(|n| join(&p.dir, n, i == 1)).collect());
        let ops = sources
            .into_iter()
            .map(|source| {
                let args = CopyArgs {
                    source,
                    destination: if i == 0 {
                        format!("{}/", dest.trim_end_matches('/'))
                    } else {
                        dest.clone()
                    },
                    verify: self.cfg.verify,
                    remove,
                };
                if i == 0 {
                    Action::Push(args)
                } else {
                    Action::Pull(args)
                }
            })
            .collect();
        self.schedule(Job::Commands(ops, false, false), remove);
    }
    fn schedule(&mut self, job: Job, confirm: bool) {
        if self.busy() {
            return;
        }
        let (n, desc) = match &job {
            Job::Commands(ops, overwrite, _) => {
                (ops.len(), format!("{ops:?} overwrite={overwrite}"))
            }
            Job::Edit(remote, op, paths, _) => {
                (paths.len(), format!("{op} remote={remote} {paths:?}"))
            }
        };
        if !(1..=256).contains(&n) {
            self.message = "Select 1 to 256 items".into();
            return;
        }
        if confirm {
            self.report = format!("{}\n{n} operation(s)\n{}", self.label, desc);
            self.confirm = Some(job);
            self.ask("Confirm YES", "");
        } else {
            self.start(job, None)
        }
    }
    fn start(&mut self, job: Job, code: Option<String>) {
        if self.busy() {
            return;
        }
        self.error = false;
        self.message.clear();
        self.report.clear();
        self.offset = 0;
        let mut a = self.adb.clone();
        let mut cfg = self.cfg.clone();
        let p = Arc::new(Progress::default());
        a.progress = p.clone();
        let recording =
            matches!(&job,Job::Commands(v,..) if matches!(v.first(),Some(Action::Record{..})));
        self.last = if code.is_some() {
            None
        } else {
            Some(job.clone())
        };
        let handle = std::thread::spawn(move || -> Result<_> {
            let mut lines = vec![];
            match job {
                Job::Commands(ops, overwrite, yes) => {
                    for (i, op) in ops.iter().enumerate() {
                        a.progress.check()?;
                        let apply = !matches!(op, Action::Display { .. }) || yes;
                        let result =
                            execute(&mut a, &mut cfg, op, apply, overwrite, code.as_deref())
                                .with_context(|| {
                                    format!("Item {} of {} ({i} completed)", i + 1, ops.len())
                                })?;
                        lines.push(text(&result));
                    }
                }
                Job::Edit(remote, op, names, dest) => {
                    for (i, name) in names.iter().enumerate() {
                        a.progress.check()?;
                        files::mutate(&a, remote, &op, name, dest.as_deref())
                            .with_context(|| format!("{op} {name} ({i} completed)"))?;
                    }
                }
            }
            Ok((lines.join("\n"), cfg))
        });
        self.worker = Some(Worker {
            handle,
            start: Instant::now(),
            p,
            recording,
        });
    }
    pub fn tick(&mut self) {
        if self.worker.as_ref().is_some_and(|w| w.handle.is_finished()) {
            let result = self.worker.take().unwrap().handle.join().unwrap();
            match result {
                Ok((s, c)) => {
                    if self.cfg.adb != c.adb {
                        self.adb.exe = c.adb.clone();
                    }
                    if self.cfg.folder != c.folder {
                        self.load(0, c.folder.clone());
                    }
                    self.cfg = c;
                    if matches!(self.last.as_ref(), Some(Job::Edit(..)))
                        || matches!(self.last.as_ref(),Some(Job::Commands(ops,..)) if matches!(ops.first(),Some(Action::Push(_)|Action::Pull(_)|Action::Files(crate::actions::Files::Mkdir{..}|crate::actions::Files::Delete{..}|crate::actions::Files::Rename{..}))))
                    {
                        self.refresh();
                        if !self.error {
                            self.message = "Done".into();
                        }
                    } else {
                        self.report = if s.is_empty() { "Done".into() } else { s };
                    }
                }
                Err(e) => self.failure(e),
            }
        }
        if !self.busy() && self.sampling.is_some_and(|time| Instant::now() >= time) {
            self.sampling = Some(Instant::now() + Duration::from_secs(3));
            self.start(
                Job::Commands(vec![Action::Performance { watch: None }], false, false),
                None,
            )
        }
    }
    pub fn sample(&mut self) {
        if self.sampling.take().is_none() {
            self.page = 4;
            self.sampling = Some(Instant::now());
        } else {
            self.cancel();
        }
    }
    pub fn retry(&mut self) {
        if let Some(job) = self.last.clone() {
            self.schedule(job, true)
        }
    }
    pub fn busy(&self) -> bool {
        self.worker.is_some()
    }
    pub fn status(&self) -> String {
        if let Some(w) = &self.worker {
            format!(
                "{}  {}",
                if w.recording {
                    "Recording · Stop to save"
                } else {
                    "Working"
                },
                w.p.label(w.start)
            )
        } else if self.sampling.is_some() {
            "Sampling every 3s".into()
        } else {
            self.message.clone()
        }
    }
    pub fn cancel(&mut self) {
        self.sampling = None;
        if let Some(w) = &self.worker {
            if w.recording {
                w.p.stop.store(true, Ordering::Relaxed)
            } else {
                w.p.cancel.store(true, Ordering::Relaxed)
            }
        }
    }
}
impl Drop for Model {
    fn drop(&mut self) {
        if let Some(w) = self.worker.take() {
            w.p.cancel.store(true, Ordering::Relaxed);
            let _ = w.handle.join();
        }
    }
}
