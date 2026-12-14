use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::{env, fs, path::PathBuf};

#[derive(Clone, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub adb: String,
    pub scrcpy: String,
    pub folder: String,
    pub theme: String,
    pub verify: bool,
    pub shortcut: char,
    pub bookmarks: Vec<String>,
}
impl Default for Config {
    fn default() -> Self {
        let folder = env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
            .map(PathBuf::from)
            .map(|p| p.join("Downloads"))
            .filter(|p| p.is_dir())
            .or_else(|| env::current_dir().ok())
            .unwrap_or_default();
        Self {
            adb: if cfg!(windows) { "adb.exe" } else { "adb" }.into(),
            scrcpy: "scrcpy".into(),
            folder: folder.display().to_string(),
            theme: "graphite".into(),
            verify: false,
            shortcut: 'c',
            bookmarks: vec![],
        }
    }
}
pub fn root() -> Result<PathBuf> {
    let root = if cfg!(windows) {
        env::var_os("APPDATA").map(PathBuf::from)
    } else {
        env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
    };
    Ok(root
        .context("Cannot find the configuration folder")?
        .join("orbit"))
}
pub fn save(name: &str, data: &str) -> Result<()> {
    let root = root()?;
    fs::create_dir_all(&root)?;
    let f = tempfile::NamedTempFile::new_in(&root)?;
    fs::write(f.path(), data)?;
    f.as_file().sync_all()?;
    f.persist(root.join(name))?;
    Ok(())
}
impl Config {
    pub fn load() -> Result<Self> {
        let Ok(dir) = root() else {
            return Ok(Self::default());
        };
        let file = dir.join("config.toml");
        if !file.try_exists()? {
            return Ok(Self::default());
        }
        toml::from_str(&fs::read_to_string(&file)?)
            .with_context(|| format!("Check {}", file.display()))
    }
    pub fn save(&self) -> Result<()> {
        save("config.toml", &toml::to_string_pretty(self)?)
    }
}
