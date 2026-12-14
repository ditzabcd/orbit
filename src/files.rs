use crate::adb::{Adb, Progress, path};
use anyhow::{Context, Result, bail, ensure};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{Read, Seek},
    path::{Path, PathBuf},
    sync::atomic::Ordering,
};
use tempfile::NamedTempFile;

#[derive(Clone, Debug, Serialize)]
pub struct Entry {
    pub name: String,
    pub dir: bool,
    pub size: Option<u64>,
}
pub fn list(a: &Adb, dir: &str, remote: bool) -> Result<Vec<Entry>> {
    let mut entries = vec![];
    if remote {
        let script = format!(
            r#"cd {} || exit 1
ls -a >/dev/null || exit 1
for f in ./* ./.[!.]* ./..?*; do
 [ -L "$f" ] && continue
 if [ -d "$f" ]; then n=d; elif [ -f "$f" ]; then n=$(stat -c %s "$f") || n=?; else continue; fi
 printf '%s\0%s\0' "$n" "${{f#./}}"
done"#,
            path(dir)?
        );
        let data = a.shell(&script)?;
        let mut fields = data.split_terminator('\0');
        while let (Some(n), Some(name)) = (fields.next(), fields.next()) {
            if name.contains('�') || name.chars().any(char::is_control) {
                continue;
            }
            entries.push(Entry {
                name: name.into(),
                dir: n == "d",
                size: n.parse().ok(),
            });
        }
    } else {
        for e in fs::read_dir(dir)? {
            let e = e?;
            let ft = e.file_type()?;
            if ft.is_symlink() {
                continue;
            }
            let Ok(name) = e.file_name().into_string() else {
                continue;
            };
            if name.chars().any(char::is_control) {
                continue;
            }
            entries.push(Entry {
                name,
                dir: ft.is_dir(),
                size: e.metadata().ok().filter(|m| m.is_file()).map(|m| m.len()),
            });
        }
    }
    entries.sort_by(|x, y| y.dir.cmp(&x.dir).then(x.name.cmp(&y.name)));
    Ok(entries)
}
pub fn join(dir: &str, name: &str, remote: bool) -> String {
    if remote {
        format!("{}/{name}", dir.trim_end_matches('/'))
    } else {
        Path::new(dir).join(name).to_string_lossy().into()
    }
}
fn local_name(name: &str) -> Result<()> {
    ensure!(
        !name.is_empty() && !matches!(name, "." | "..") && !name.contains(['/', '\\']),
        "Invalid local filename"
    );
    if cfg!(windows) {
        let stem = name.split('.').next().unwrap().to_ascii_uppercase();
        ensure!(
            !name.contains(['<', '>', ':', '"', '|', '?', '*'])
                && !name.ends_with([' ', '.'])
                && !matches!(stem.as_str(), "CON" | "NUL" | "AUX" | "PRN")
                && !((stem.starts_with("COM") || stem.starts_with("LPT"))
                    && stem.len() == 4
                    && stem.as_bytes()[3].is_ascii_digit()),
            "Invalid Windows filename"
        );
    }
    Ok(())
}
fn check_target(dst: &Path, overwrite: bool) -> Result<()> {
    if let Ok(m) = dst.symlink_metadata() {
        ensure!(
            m.is_file() && overwrite,
            "Destination exists or is not a regular file. Choose another name or allow overwrite"
        );
    }
    Ok(())
}
fn digest(f: &mut File, p: &Progress) -> Result<String> {
    f.rewind()?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0; 128 * 1024];
    loop {
        p.check()?;
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}
fn verify(a: &Adb, f: &mut File, quoted: &str) -> Result<()> {
    let hash = digest(f, &a.progress)?;
    let remote = a.shell(&format!("sha256sum {quoted}"))?;
    ensure!(
        remote.split_whitespace().next() == Some(hash.as_str()),
        "SHA-256 mismatch. Source retained. Check storage and retry"
    );
    Ok(())
}
fn commit(a: &Adb, temp: NamedTempFile, dst: &Path, overwrite: bool) -> Result<()> {
    temp.as_file().sync_all()?;
    a.progress.check()?;
    if overwrite {
        temp.persist(dst)?;
    } else {
        temp.persist_noclobber(dst)?;
    }
    Ok(())
}
pub fn screenshot(a: &Adb, dst: &Path, overwrite: bool) -> Result<()> {
    check_target(dst, overwrite)?;
    let mut tmp = NamedTempFile::new_in(dst.parent().context("Choose a PNG file")?)?;
    a.stream(
        &["exec-out", "screencap", "-p"],
        None,
        tmp.as_file_mut(),
        true,
    )?;
    let f = tmp.as_file_mut();
    f.rewind()?;
    let mut head = [0; 8];
    f.read_exact(&mut head)?;
    ensure!(
        &head == b"\x89PNG\r\n\x1a\n",
        "Invalid screenshot. Check screencap support"
    );
    f.seek(std::io::SeekFrom::End(-8))?;
    f.read_exact(&mut head)?;
    ensure!(&head == b"IEND\xaeB`\x82", "Incomplete PNG");
    commit(a, tmp, dst, overwrite)
}
pub fn unique() -> Result<String> {
    let tmp = NamedTempFile::new()?;
    Ok(format!(
        ".orbit-{}-{}",
        std::process::id(),
        tmp.path().file_name().unwrap().to_string_lossy()
    ))
}
#[derive(Clone, Copy, Default)]
pub struct Policy {
    pub verify: bool,
    pub remove: bool,
    pub overwrite: bool,
}
pub fn transfer(a: &Adb, src: &str, dst: &str, push: bool, policy: Policy) -> Result<String> {
    let p = &a.progress;
    p.bytes.store(0, Ordering::Relaxed);
    p.total.store(0, Ordering::Relaxed);
    if push {
        let local = Path::new(src);
        let meta = local.symlink_metadata()?;
        ensure!(
            meta.is_file(),
            "Select a regular file. Links and directories cannot be transferred"
        );
        let mut file = File::open(local)?;
        p.total.store(meta.len(), Ordering::Relaxed);
        let dst = if dst.ends_with('/') {
            join(
                dst,
                local
                    .file_name()
                    .and_then(|s| s.to_str())
                    .context("Invalid name")?,
                true,
            )
        } else {
            dst.into()
        };
        let target = path(&dst)?;
        let parent = dst
            .rsplit_once('/')
            .context("Missing destination directory")?
            .0;
        let temp = path(&format!("{parent}/{}", unique()?))?;
        let guard = if policy.overwrite {
            format!("[ ! -L {target} ] && ( [ ! -e {target} ] || [ -f {target} ] )")
        } else {
            format!("[ ! -e {target} ] && [ ! -L {target} ]")
        };
        a.shell(&format!("{guard} || {{ echo 'Destination exists or is unsafe' >&2; exit 1; }}; set -C; : > {temp}"))?;
        let result = (|| -> Result<()> {
            a.stream(
                &["shell", "-T", &format!("cat > {temp}")],
                Some(&mut file),
                &mut std::io::sink(),
                true,
            )?;
            ensure!(
                a.shell(&format!("stat -c %s {temp}"))?
                    .trim()
                    .parse::<u64>()?
                    == meta.len(),
                "Length mismatch"
            );
            if policy.verify || policy.remove {
                verify(a, &mut file, &temp)?;
            }
            p.check()?;
            let mode = if policy.overwrite { "-f" } else { "-n" };
            a.shell(&format!(
                "{guard} && mv {mode} {temp} {target} && [ ! -e {temp} ]"
            ))?;
            if policy.remove {
                p.check()?;
                ensure!(
                    local.symlink_metadata()?.modified()? == meta.modified()?
                        && local.symlink_metadata()?.is_file(),
                    "Copied. Source changed and was retained"
                );
                fs::remove_file(local).context("Copied but could not remove source")?;
            }
            Ok(())
        })();
        if result.is_err() {
            let mut cleanup = a.clone();
            cleanup.progress = Default::default();
            cleanup.shell(&format!("rm -f {temp}")).context(format!(
                "{result:?}. Remove abandoned temporary file {temp} after reconnecting"
            ))?;
        }
        result?;
        Ok(dst)
    } else {
        let from = path(src)?;
        let mut dest = PathBuf::from(dst);
        if dest.is_dir() {
            let name = src.rsplit('/').next().unwrap();
            local_name(name)?;
            dest.push(name);
        }
        local_name(
            dest.file_name()
                .and_then(|n| n.to_str())
                .context("Invalid destination")?,
        )?;
        check_target(&dest, policy.overwrite)?;
        let n = a
            .shell(&format!(
                "[ ! -L {from} ] && [ -f {from} ] && stat -c %s {from}"
            ))?
            .trim()
            .parse::<u64>()?;
        p.total.store(n, Ordering::Relaxed);
        let mut tmp = NamedTempFile::new_in(dest.parent().context("Invalid destination")?)?;
        a.stream(
            &["shell", "-T", &format!("cat {from}")],
            None,
            tmp.as_file_mut(),
            true,
        )?;
        ensure!(
            tmp.as_file().metadata()?.len() == n,
            "Length mismatch. Source retained"
        );
        if policy.verify || policy.remove {
            verify(a, tmp.as_file_mut(), &from)?;
        }
        commit(a, tmp, &dest, policy.overwrite)?;
        if policy.remove {
            a.shell(&format!("rm {from}"))
                .context("Copied but could not remove source")?;
        }
        Ok(dest.display().to_string())
    }
}
pub fn mutate(a: &Adb, remote: bool, action: &str, src: &str, dst: Option<&str>) -> Result<()> {
    if remote {
        let s = path(src)?;
        ensure!(!src.trim_matches('/').is_empty(), "Choose a child path");
        let cmd = match action {
            "mkdir" => format!("mkdir {s}"),
            "delete" => format!("if [ -d {s} ]; then rmdir {s}; else rm {s}; fi"),
            "rename" => {
                let d = path(dst.context("Missing new path")?)?;
                format!("[ ! -e {d} ] && [ ! -L {d} ] && mv -n {s} {d} && [ ! -e {s} ]")
            }
            _ => bail!("Unknown operation"),
        };
        a.shell(&cmd)?;
    } else {
        match action {
            "mkdir" => fs::create_dir(src)?,
            "delete" if Path::new(src).is_dir() => fs::remove_dir(src)?,
            "delete" => fs::remove_file(src)?,
            "rename" => {
                let d = dst.context("Missing new path")?;
                ensure!(
                    !Path::new(d).try_exists()? && !Path::new(d).is_symlink(),
                    "Target exists"
                );
                fs::rename(src, d)?;
            }
            _ => bail!("Unknown operation"),
        }
    }
    Ok(())
}
