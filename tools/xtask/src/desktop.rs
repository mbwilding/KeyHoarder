//! Package the current platform's release binaries without rebuilding them.

use crate::Result;
use std::{
    env, fs, io,
    path::{Path, PathBuf},
    process::Command,
};

const NAME: &str = "KeyHoarder";
#[cfg(unix)]
mod linux;
#[cfg(unix)]
mod macos;
mod windows;

type Run<'a> = dyn FnMut(&mut Command) -> Result<String> + 'a;

pub fn package(root: &Path, version: Option<&str>) -> Result<()> {
    let version = release_version(version, env::var("GITHUB_RUN_NUMBER").ok().as_deref())?;
    let target = root.join(env::var_os("CARGO_TARGET_DIR").unwrap_or_else(|| "target".into()));
    let archive = build(
        root,
        &target,
        &version,
        env::consts::OS,
        env::consts::ARCH,
        &mut run,
    )?;
    println!("{}", archive.display());
    Ok(())
}

fn release_version(version: Option<&str>, run: Option<&str>) -> Result<String> {
    let version = version.map_or_else(
        || {
            format!(
                "{}.{}.{}",
                env!("CARGO_PKG_VERSION_MAJOR"),
                env!("CARGO_PKG_VERSION_MINOR"),
                run.unwrap_or_default()
            )
        },
        String::from,
    );
    let mut parts = version.split('.');
    if (0..3).any(|_| {
        !parts
            .next()
            .is_some_and(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
    }) || parts.next().is_some()
    {
        return Err("Supply a release version such as 0.1.42 or set GITHUB_RUN_NUMBER".into());
    }
    Ok(version)
}

fn run(command: &mut Command) -> Result<String> {
    let output = command.output().map_err(|e| format!("{command:?}: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "{command:?} failed ({})\n{}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        )
        .into());
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

struct Staging(PathBuf);

impl Staging {
    fn new(parent: &Path) -> io::Result<Self> {
        fs::create_dir_all(parent)?;
        for id in 0.. {
            let dir = parent.join(format!(".desktop-{}-{id}", std::process::id()));
            match fs::create_dir(&dir) {
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
                Ok(()) => return Ok(Self(dir)),
            }
        }
        unreachable!()
    }
}

impl Drop for Staging {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[cfg(unix)]
fn licences(root: &Path, folder: &Path) -> Result<()> {
    fs::create_dir_all(folder)?;
    let assets = root.join("apps/configurator/assets");
    fs::copy(root.join("COPYING"), folder.join("COPYING"))?;
    fs::copy(assets.join("fonts/OFL.txt"), folder.join("OFL.txt"))?;
    fs::copy(assets.join("icons/README.md"), folder.join("icons.md"))?;
    Ok(())
}

fn build(
    root: &Path,
    target: &Path,
    version: &str,
    os: &str,
    arch: &str,
    run: &mut Run<'_>,
) -> Result<PathBuf> {
    let suffix = match (os, arch) {
        ("macos", _) => "macos-universal.dmg",
        ("windows", "x86_64") => "windows-x86_64.exe",
        ("linux", "x86_64") => "linux-x86_64.AppImage",
        ("windows" | "linux", _) => {
            return Err("Windows and Linux packages require an x86_64 host".into());
        }
        _ => return Err(format!("Unsupported desktop platform {os}").into()),
    };
    let output = target.join("desktop");
    let work = Staging::new(&output)?;
    let filename = format!("{NAME}-{version}-{suffix}");
    let archive = work.0.join(&filename);
    match os {
        #[cfg(unix)]
        "macos" => macos::package(root, target, &work.0, &archive, version, run)?,
        #[cfg(unix)]
        "linux" => linux::package(root, target, &work.0, &archive, version, run)?,
        "windows" => windows::package(target, &archive, run)?,
        _ => return Err(format!("Cannot package {os} on this host").into()),
    }
    let published = output.join(filename);
    fs::rename(archive, &published)?;
    Ok(published)
}

#[cfg(unix)]
fn icon(build: &Path) -> Result<Vec<u8>> {
    let mut pending = vec![build.to_path_buf()];
    let mut newest = None;
    while let Some(dir) = pending.pop() {
        for entry in fs::read_dir(&dir)? {
            let entry = entry?;
            if dir == build
                && !entry
                    .file_name()
                    .as_encoded_bytes()
                    .starts_with(b"configurator")
            {
                continue;
            }
            if entry.file_type()?.is_dir() {
                pending.push(entry.path());
            } else if dir.ends_with("out") && entry.file_name() == "icon.png" {
                newest = newest.max(Some((entry.metadata()?.modified()?, entry.path())));
            }
        }
    }
    let (_, file) = newest.ok_or("Missing application icon. Build the Configurator first.")?;
    Ok(fs::read(file)?)
}

#[cfg(test)]
mod tests;
