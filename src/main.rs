mod actions;
mod adb;
mod config;
mod files;
mod gui;
mod mirror;
mod tui;
mod ui;
use actions::Action;
use adb::{Adb, Progress, Unavailable, clean};
use anyhow::{Result, ensure};
use clap::{CommandFactory, Parser};
use config::Config;
use serde_json::{Value, json};
use std::{
    io::{self, IsTerminal},
    process::ExitCode,
    sync::{Arc, atomic::Ordering},
    time::Duration,
};

#[derive(Parser)]
#[command(
    name = "orbit",
    version,
    about = "Manage an authorized Android device. Use -gui for desktop or -tui for terminal."
)]
struct Cli {
    #[arg(long, conflicts_with = "tui")]
    gui: bool,
    #[arg(long)]
    tui: bool,
    #[arg(long, global = true)]
    serial: Option<String>,
    #[arg(long, global = true)]
    adb: Option<String>,
    #[arg(long, global = true)]
    no_color: bool,
    #[arg(long, global = true)]
    json: bool,
    #[arg(long, global = true)]
    yes: bool,
    #[arg(long, global = true)]
    overwrite: bool,
    #[command(subcommand)]
    action: Option<Action>,
}
fn normalize(s: String) -> String {
    match s.as_str() {
        "-gui" => "--gui".into(),
        "-tui" => "--tui".into(),
        _ => s,
    }
}
fn text(v: &Value) -> String {
    match v {
        Value::String(s) => clean(s),
        Value::Null => "Done".into(),
        Value::Object(m) => m
            .iter()
            .map(|(k, v)| {
                format!(
                    "{k}  {}",
                    if v.is_null() {
                        "Unavailable".into()
                    } else {
                        text(v)
                    }
                )
            })
            .collect::<Vec<_>>()
            .join("\n"),
        Value::Array(rows) => rows
            .iter()
            .map(|v| text(v).replace('\n', "    "))
            .collect::<Vec<_>>()
            .join("\n"),
        _ => v.to_string(),
    }
}
fn output(json: bool, value: Value) {
    if json {
        println!("{}", json!({"ok":true,"data":value}))
    } else {
        println!("{}", text(&value))
    }
}
fn fail(json: bool, code: u8, error: &str) -> ExitCode {
    if json {
        println!("{}", json!({"ok":false,"code":code,"error":clean(error)}))
    } else {
        eprintln!("{}", clean(error))
    }
    ExitCode::from(code)
}
fn run(cli: Cli, p: Arc<Progress>) -> Result<()> {
    let tty = io::stdin().is_terminal() && io::stdout().is_terminal();
    if cli.action.is_none() && !cli.gui && !cli.tui && !tty {
        output(cli.json, json!(Cli::command().render_help().to_string()));
        return Ok(());
    }
    let mut cfg = Config::load()?;
    let mut a = Adb {
        exe: cli.adb.unwrap_or_else(|| cfg.adb.clone()),
        serial: cli.serial,
        progress: p.clone(),
    };
    let Some(op) = cli.action else {
        ensure!(!cli.json, "Choose a CLI command with --json");
        if cli.gui {
            return gui::run(a, cfg);
        }
        ensure!(tty, "Use -tui from an interactive terminal");
        return tui::run(
            a,
            cfg,
            cli.no_color || std::env::var_os("NO_COLOR").is_some(),
        );
    };
    let recording = matches!(op, Action::Record { .. });
    let signal = p.clone();
    if !matches!(op, Action::Shell) {
        ctrlc::set_handler(move || {
            if !recording || signal.stop.swap(true, Ordering::Relaxed) {
                signal.cancel.store(true, Ordering::Relaxed);
            }
        })?;
    }
    let selected = if op.needs_device() {
        Some(a.select()?)
    } else {
        None
    };
    let mut code = String::new();
    if matches!(op, Action::Pair { .. }) {
        if io::stdin().is_terminal() {
            eprint!("Pairing code: ");
        }
        io::stdin().read_line(&mut code)?;
    }
    let mut samples = vec![];
    loop {
        let mut data =
            actions::execute(&mut a, &mut cfg, &op, cli.yes, cli.overwrite, Some(&code))?;
        if matches!(op, Action::Info) {
            data["connection"] = json!(selected.as_ref().map(|d| &d.connection));
        }
        let Action::Performance {
            watch: Some(seconds),
        } = op
        else {
            output(cli.json, data);
            break;
        };
        if cli.json {
            samples.push(data);
            if samples.len() > 60 {
                samples.remove(0);
            }
        } else {
            output(false, data);
        }
        for _ in 0..seconds * 10 {
            std::thread::sleep(Duration::from_millis(100));
            if p.check().is_err() {
                if cli.json {
                    output(true, json!(samples));
                }
                return Ok(());
            }
        }
    }
    Ok(())
}
fn main() -> ExitCode {
    let args: Vec<_> = std::env::args()
        .enumerate()
        .map(|(i, s)| if i == 1 { normalize(s) } else { s })
        .collect();
    let json = args.iter().any(|s| s == "--json");
    let cli = match Cli::try_parse_from(args) {
        Ok(c) => c,
        Err(e) if e.use_stderr() => return fail(json, 2, &e.to_string()),
        Err(e) => {
            output(json, json!(e.to_string()));
            return ExitCode::SUCCESS;
        }
    };
    if (cli.gui || cli.tui) && (cli.action.is_some() || json)
        || json && matches!(cli.action, Some(Action::Shell | Action::Mirror { .. }))
    {
        return fail(
            json,
            2,
            "Use a single interface. Interactive sessions require a terminal without --json",
        );
    }
    let p = Arc::new(Progress {
        cli: true,
        ..Default::default()
    });
    match run(cli, p.clone()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => fail(
            json,
            if p.check().is_err() {
                130
            } else if e.is::<Unavailable>() {
                3
            } else {
                4
            },
            &format!("{e:#}"),
        ),
    }
}
