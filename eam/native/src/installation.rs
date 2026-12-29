//! User-scoped installation for self-extracting packages. No service/SSH configuration changes.
use crate::{common::*, host_daemon};
use serde_json::{json, Value};
use std::{
    fs::{self, File, OpenOptions},
    os::unix::{
        fs::{symlink, PermissionsExt},
        io::AsRawFd,
    },
    path::{Path, PathBuf},
    process::Command,
};
const FORMAT: &str = "eam-host-install-v1";
fn digest(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}
fn manifest(prefix: &Path) -> Result<Value> {
    private_dir(prefix)?;
    let v = read_json(&prefix.join("install.json"), 16384)?;
    if v["format"] != FORMAT || !digest(string(&v, "release")?) {
        return Err(error("Unrecognized EAM installation"));
    }
    Ok(v)
}
/// Every process from a managed release holds a shared lease for its entire lifetime.
/// Removal takes the exclusive lease, so it cannot strand a CLI or race a new worker.
pub fn lease() -> Result<Option<File>> {
    let exe = runtime_exe()?;
    if !exe.exists() {
        return Err(error(
            "Runtime executable was removed; reinstall before starting",
        ));
    }
    let Some(release) = exe.parent() else {
        return Ok(None);
    };
    let Some(releases) = release.parent() else {
        return Ok(None);
    };
    if releases.file_name().and_then(|n| n.to_str()) != Some("releases")
        || !release
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(digest)
    {
        return Ok(None);
    }
    let prefix = releases
        .parent()
        .ok_or_else(|| error("Invalid installation path"))?;
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .open(prefix.join(".runtime.lock"))?;
    if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_SH | libc::LOCK_NB) } < 0 {
        return Err(error(
            "EAM installation is being removed; retry after installation",
        ));
    }
    manifest(prefix)?;
    Ok(Some(file))
}
fn absolute(value: &str) -> Result<PathBuf> {
    if value.chars().any(char::is_control) {
        return Err(error("Paths cannot contain control characters"));
    }
    host_daemon::root(Some(value))
}
fn directory(path: &Path) -> Result<PathBuf> {
    mkdir(path)?;
    fs::canonicalize(path).map_err(Into::into)
}
fn exists(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok()
}
fn require_link(path: &Path, target: &Path) -> Result<()> {
    if exists(path) && fs::read_link(path).ok().as_deref() != Some(target) {
        return Err(error(format!(
            "Refusing to replace an unrelated file: {}",
            path.display()
        )));
    }
    Ok(())
}
fn link(path: &Path, target: &Path) -> Result<()> {
    let temp = path.with_file_name(format!(".eam-link-{}", unique()));
    symlink(target, &temp)?;
    let result = fs::rename(&temp, path);
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result.map_err(Into::into)
}
fn stop(root: &Path) -> Result<()> {
    host_daemon::command(&["stop".into(), root.to_string_lossy().into_owned()])?;
    Ok(())
}
fn start(binary: &Path, root: &Path) -> Result<()> {
    let output = Command::new(binary)
        .args(["host-daemon", "start"])
        .arg(root)
        .output()?;
    if !output.status.success() {
        return Err(error(format!(
            "Runtime installed, but daemon start failed: {}",
            String::from_utf8_lossy(&output.stdout)
        )));
    }
    Ok(())
}
pub fn command(args: &[String]) -> Result<Value> {
    let action = args.first().map(String::as_str).unwrap_or("");
    if !["install", "uninstall"].contains(&action) {
        return Err(error("host-install install|uninstall --prefix PATH [--bin-dir PATH --root PATH --release SHA256 --no-start]"));
    }
    let home = PathBuf::from(std::env::var("HOME")?);
    let mut prefix = home.join(".local/share/eam-host");
    let mut bin = None;
    let mut root = None;
    let mut release = None;
    let mut no_start = false;
    let mut i = 1;
    while i < args.len() {
        if args[i] == "--no-start" {
            no_start = true;
            i += 1;
            continue;
        }
        let value = args
            .get(i + 1)
            .ok_or_else(|| error("Missing option value"))?;
        match args[i].as_str() {
            "--prefix" => prefix = absolute(value)?,
            "--bin-dir" => bin = Some(absolute(value)?),
            "--root" => root = Some(absolute(value)?),
            "--release" => release = Some(value.clone()),
            _ => return Err(error("Unknown installation option")),
        }
        i += 2;
    }
    if action == "uninstall" && !prefix.exists() {
        return Ok(json!({"state":"not_installed"}));
    }
    let prefix = directory(&prefix)?;
    private_dir(&prefix)?;
    let _setup = lock(&prefix.join(".setup.lock"), true)
        .map_err(|_| error("Another installation operation is in progress"))?;
    let installed = if exists(&prefix.join("install.json")) {
        Some(manifest(&prefix)?)
    } else {
        None
    };
    if action == "uninstall" {
        let Some(v) = installed else {
            return Ok(json!({"state":"not_installed"}));
        };
        return uninstall(&prefix, &v);
    }
    if installed.is_none() {
        for entry in fs::read_dir(&prefix)? {
            let name = entry?.file_name();
            if name != ".setup.lock" && name != ".runtime.lock" {
                return Err(error(
                    "Install prefix contains unmanaged files; choose an empty private directory",
                ));
            }
        }
    }
    let bin = directory(&bin.unwrap_or_else(|| {
        installed
            .as_ref()
            .and_then(|v| v["bin_dir"].as_str())
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".local/bin"))
    }))?;
    let root = directory(&root.unwrap_or_else(|| {
        installed
            .as_ref()
            .and_then(|v| v["root"].as_str())
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".eam/persistent"))
    }))?;
    private_dir(&root)?;
    if root.starts_with(&prefix) || bin.starts_with(&prefix) {
        return Err(error(
            "Session root and bin directory must be outside the private install prefix",
        ));
    }
    if let Some(v) = &installed {
        if v["root"] != json!(root) || v["bin_dir"] != json!(bin) {
            return Err(error(
                "Changing an existing installation's root/bin directory requires uninstall first",
            ));
        }
    }
    let release = release.ok_or_else(|| error("Missing package release SHA256"))?;
    if !digest(&release) {
        return Err(error("Invalid package release SHA256"));
    }
    let public = bin.join("eam-runtime");
    require_link(&public, &prefix.join("runtime"))?;
    let current = prefix.join("runtime");
    if let Some(v) = &installed {
        require_link(
            &current,
            &PathBuf::from(format!("releases/{}/eam-runtime", string(v, "release")?)),
        )?;
    }
    let releases = prefix.join("releases");
    mkdir(&releases)?;
    private_dir(&releases)?;
    let target = releases.join(&release);
    let source = runtime_exe()?;
    if target.exists() {
        private_dir(&target)?;
        if bounded(&target.join("eam-runtime"), 128 * 1024 * 1024)?
            != bounded(&source, 128 * 1024 * 1024)?
        {
            return Err(error("Release ID already contains a different runtime"));
        }
    } else {
        let stage = releases.join(format!(".stage-{}", unique()));
        mkdir(&stage)?;
        let result = (|| -> Result<()> {
            fs::copy(&source, stage.join("eam-runtime"))?;
            fs::set_permissions(stage.join("eam-runtime"), fs::Permissions::from_mode(0o700))?;
            fs::rename(&stage, &target)?;
            Ok(())
        })();
        if result.is_err() {
            let _ = fs::remove_dir_all(stage);
        }
        result?;
    }
    // Serialize daemon replacement with on-demand starts. Existing CLI releases stay intact.
    let _launch = lock(&root.join(".host-launch.lock"), true)?;
    stop(&root)?;
    use std::os::unix::fs::OpenOptionsExt;
    OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(prefix.join(".runtime.lock"))?;
    let record = json!({"format":FORMAT,"release":release,"bin_dir":bin,"root":root});
    save(&prefix.join("install.json"), &record)?;
    link(
        &current,
        &PathBuf::from(format!("releases/{release}/eam-runtime")),
    )?;
    link(&public, &current)?;
    let uninstaller = format!(
        "#!/bin/sh\nexec {} host-install uninstall --prefix {} \"$@\"\n",
        shquote(&current.to_string_lossy()),
        shquote(&prefix.to_string_lossy())
    );
    fs::write(prefix.join("uninstall.sh"), uninstaller)?;
    fs::set_permissions(
        prefix.join("uninstall.sh"),
        fs::Permissions::from_mode(0o700),
    )?;
    drop(_launch);
    if !no_start {
        start(&current, &root)?;
    }
    Ok(
        json!({"state":"installed","runtime":public,"uninstall":prefix.join("uninstall.sh"),"root":root,"daemon_started":!no_start}),
    )
}
fn uninstall(prefix: &Path, v: &Value) -> Result<Value> {
    let root = PathBuf::from(string(v, "root")?);
    let public = Path::new(string(v, "bin_dir")?).join("eam-runtime");
    let current = prefix.join("runtime");
    require_link(&public, &current)?;
    require_link(
        &current,
        &PathBuf::from(format!("releases/{}/eam-runtime", string(v, "release")?)),
    )?;
    // Only remove files owned by this installer, never the sessions or the parent directory.
    let mut releases = Vec::new();
    for entry in fs::read_dir(prefix.join("releases"))? {
        let entry = entry?;
        if !entry.file_type()?.is_dir() || !entry.file_name().to_str().is_some_and(digest) {
            return Err(error("Unexpected release entry; refusing removal"));
        }
        private_dir(&entry.path())?;
        for file in fs::read_dir(entry.path())? {
            let file = file?;
            if file.file_name() != "eam-runtime" || !file.file_type()?.is_file() {
                return Err(error("Unexpected file in release; refusing removal"));
            }
        }
        releases.push(entry.path());
    }
    let was_running = host_daemon::status(&root)?["state"] == "running";
    let launch = if root.exists() {
        Some(lock(&root.join(".host-launch.lock"), true)?)
    } else {
        None
    };
    stop(&root)?;
    let lease = lock(&prefix.join(".runtime.lock"), true);
    let _exclusive = match lease {
        Ok(file) => file,
        Err(_) => {
            drop(launch);
            if was_running {
                start(&current, &root)?;
            }
            return Err(error("Runtime is still in use by a CLI, attachment, or another manager. Stop those sessions explicitly, then uninstall again. Nothing was removed."));
        }
    };
    if exists(&public) {
        fs::remove_file(public)?;
    }
    fs::remove_file(current)?;
    fs::remove_file(prefix.join("uninstall.sh"))?;
    for release in releases {
        fs::remove_file(release.join("eam-runtime"))?;
        fs::remove_dir(release)?;
    }
    fs::remove_dir(prefix.join("releases"))?;
    fs::remove_file(prefix.join("install.json"))?;
    // Keep the two lock files to serialize a simultaneous reinstall without an unlink race.
    Ok(json!({"state":"uninstalled","records_preserved":root}))
}
