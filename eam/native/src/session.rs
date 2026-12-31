use crate::{common::*, transport};
use serde_json::{json, Value};
use std::{
    fs, io,
    io::{Read, Seek, SeekFrom},
    os::{
        fd::AsRawFd,
        unix::{fs::OpenOptionsExt, net::UnixDatagram, process::CommandExt},
    },
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};
fn control(v: &Value, action: &str) -> Result<Value> {
    let temp = runtime_dir()?;
    let result = (|| {
        let sock = UnixDatagram::bind(temp.join("c"))?;
        sock.set_read_timeout(Some(Duration::from_secs(1)))?;
        sock.connect(Path::new(string(v, "runtime")?).join("control"))?;
        sock.send(&serde_json::to_vec(&json!({"id":v["id"],"action":action}))?)?;
        let mut b = [0; 2048];
        let n = sock.recv(&mut b)?;
        let r: Value = serde_json::from_slice(&b[..n])?;
        if r["id"] != v["id"] {
            return Err(error("Owner mismatch"));
        }
        Ok(r)
    })();
    let _ = fs::remove_dir_all(temp);
    result
}
pub fn restore_owner(v: &Value, owner: &Path) -> Result<()> {
    use std::io::Write;
    let reply = control(v, "status")?;
    if reply["state"] != "running" || !reply["daemon_pid"].is_u64() {
        return Err(error("Cannot verify live PTY owner"));
    }
    match fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(owner)
    {
        Ok(mut file) => file.write_all(string(v, "id")?.as_bytes())?,
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => (),
        Err(e) => return Err(e.into()),
    }
    Ok(())
}
fn remote_attached(path: &Path) -> bool {
    // File existence is not ownership: flock disappears even on server crash.
    let Ok(file) = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path.join("remote.lock"))
    else {
        return false;
    };
    (unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) }) < 0
        && io::Error::last_os_error().raw_os_error() == Some(libc::EWOULDBLOCK)
}
pub fn status(path: &Path) -> Result<Value> {
    let v = session(path)?;
    let closed = path.join("closure.json").try_exists()?;
    if v["stopped"] == true {
        return Ok(if v["interrupted"] == true && !closed {
            json!({"state":"interrupted","attached_clients":0,"exit_code":v["exit_code"]})
        } else {
            stopped(&v)
        });
    }
    if v["backend"] != "pty" {
        return Err(error("Unsupported stored session backend"));
    }
    match control(&v, "status") {
        Ok(mut r) => {
            r["remote"] =
                json!(r["attached_clients"].as_u64().unwrap_or(0) > 0 && remote_attached(path));
            Ok(r)
        }
        Err(e) => {
            let latest = session(path)?;
            if latest["stopped"] == true {
                return status(path);
            }
            let runtime = Path::new(string(&latest, "runtime")?);
            // A missing runtime or a released daemon lifetime lock proves loss.
            // A control timeout while that lock is held remains unverified.
            // Never create a fresh inode in place of an unlinked live lock.
            let gone =
                !runtime.try_exists()? || open_lock(&runtime.join("lock"), true, false).is_ok();
            if gone {
                Ok(
                    json!({"state":if closed {"stopped"} else {"interrupted"},"attached_clients":0,"detail":e.to_string()}),
                )
            } else {
                Ok(json!({"state":"unavailable","detail":e.to_string()}))
            }
        }
    }
}
fn name(q: &Value) -> Result<String> {
    let value = string(q, "name")?.trim();
    if value.chars().count() > 128
        || value
            .chars()
            .any(|c| c.is_control() || c == '\u{2028}' || c == '\u{2029}')
    {
        return Err(error(
            "Session name must be at most 128 characters without controls",
        ));
    }
    Ok(value.into())
}
// Inspect only a bounded tail; detached sessions do not need a display reader.
fn notices(path: &Path) -> Result<Value> {
    let mut f = fs::File::open(path.join("events.jsonl"))?;
    let size = f.metadata()?.len();
    let start = size.saturating_sub(65536);
    f.seek(SeekFrom::Start(start))?;
    let mut bytes = Vec::new();
    f.take(65536).read_to_end(&mut bytes)?;
    let mut seq = 0;
    let mut lines = bytes.split_inclusive(|b| *b == b'\n');
    if start > 0 {
        lines.next();
    }
    for line in lines {
        if line.last() == Some(&b'\n') {
            let event: Value = serde_json::from_slice(line)?;
            seq = seq.max(
                event["seq"]
                    .as_u64()
                    .ok_or_else(|| error("Invalid event sequence"))?,
            );
        }
    }
    let receipt = path.join("notification-read.json");
    let read = if receipt.try_exists()? {
        read_json(&receipt, 4096)?["seq"]
            .as_u64()
            .ok_or_else(|| error("Invalid read receipt"))?
    } else {
        0
    };
    Ok(json!({"seq":seq,"read_seq":read,"unread":seq > read}))
}
fn acknowledge(q: &Value) -> Result<Value> {
    let path = Path::new(string(q, "session")?);
    session(path)?;
    let state = notices(path)?;
    let seq = q["seq"]
        .as_u64()
        .ok_or_else(|| error("Invalid read sequence"))?;
    if seq > state["seq"].as_u64().unwrap() {
        return Err(error("Read sequence is in the future"));
    }
    let seq = if q["unread"] == true {
        seq.saturating_sub(1)
    } else {
        seq.max(state["read_seq"].as_u64().unwrap())
    };
    save(&path.join("notification-read.json"), &json!({"seq":seq}))?;
    notices(path)
}
fn info(path: &Path) -> Result<Value> {
    let mut v = session(path)?;
    v["notifications"] = notices(path)?;
    let label = path.join("display.json");
    v["name"] = if label.try_exists()? {
        json!(name(&read_json(&label, 4096)?)?)
    } else {
        json!("")
    };
    if v["created_at"].is_null() {
        let m = fs::metadata(path.join("session.json"))?;
        v["created_at"] = json!(m
            .created()
            .or_else(|_| m.modified())?
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs_f64());
    }
    Ok(v)
}
fn rename(q: &Value) -> Result<Value> {
    let path = Path::new(string(q, "session")?);
    session(path)?;
    let label = name(q)?;
    // Display metadata has its own file: a daemon writing its exit state
    // cannot overwrite a concurrent rename. It never changes the CLI ID.
    save(&path.join("display.json"), &json!({"name":label}))?;
    info(path)
}
pub(crate) use crate::identity::recovery_id;

fn conversation_key(entry: &Value) -> Option<(String, String, String)> {
    Some((
        entry["provider"].as_str()?.to_owned(),
        entry["auth_root"].as_str()?.to_owned(),
        entry["resume_id"].as_str()?.to_ascii_lowercase(),
    ))
}

fn retire_duplicate(
    path: &Path,
    replacement: &Path,
    expected: &(String, String, String),
) -> Result<()> {
    // Serialize with explicit recovery/quit, and recheck both identities and
    // liveness before persisting closure. Failure leaves the recovery row intact.
    let _guard = lock(&path.join("recovery.lock"), true)?;
    if status(path)?["state"] != "interrupted" || status(replacement)?["state"] != "running" {
        return Err(error("Session state changed during duplicate check"));
    }
    for p in [path, replacement] {
        let mut metadata = session(p)?;
        // A notification match can suggest a resume target, but cannot
        // permanently retire a record without a verified direct binding.
        let t = read_json(&p.join("telemetry.json"), 16384).unwrap_or_default();
        metadata["resume_id"] = crate::identity::bound(p, &metadata, &t)
            .map(|v| v["id"].clone())
            .unwrap_or_default();
        if conversation_key(&metadata).as_ref() != Some(expected) {
            return Err(error(
                "Conversation identity changed during duplicate check",
            ));
        }
    }
    save(
        &path.join("closure.json"),
        &json!({"reason":"duplicate_conversation","replacement":replacement}),
    )
}

fn retire_duplicates(entries: &mut Vec<Value>) {
    let live: Vec<_> = entries
        .iter()
        .filter(|e| e["state"] == "running")
        .filter_map(|e| Some((conversation_key(e)?, PathBuf::from(e["session"].as_str()?))))
        .collect();
    entries.retain(|e| {
        if e["state"] != "interrupted" {
            return true;
        }
        let Some(key) = conversation_key(e) else {
            return true;
        };
        let Some(path) = e["session"].as_str().map(Path::new) else {
            return true;
        };
        !live.iter().any(|(other, replacement)| {
            other == &key
                && path != replacement
                && retire_duplicate(path, replacement, &key).is_ok()
        })
    });
}

pub fn start(q: &Value) -> Result<Value> {
    let recovery = q["recover_from"].as_str().map(Path::new);
    let _recovery_lock = if let Some(old) = recovery {
        let original = session(old)?;
        if original["provider"] != q["provider"]
            || fs::canonicalize(string(&original, "directory")?)?
                != fs::canonicalize(string(q, "directory")?)?
        {
            return Err(error(
                "Recovery must preserve the provider and project directory",
            ));
        }
        let guard = lock(&old.join("recovery.lock"), true)?;
        if status(old)?["state"] != "interrupted" {
            return Err(error("Session is no longer interrupted; refresh the list"));
        }
        Some(guard)
    } else {
        None
    };
    let label = if q.get("name").is_some() {
        name(q)?
    } else {
        String::new()
    };
    let path = Path::new(string(q, "session")?);
    let dir = fs::canonicalize(string(q, "directory")?)?;
    let exe = Path::new(string(q, "executable")?);
    if !exe.is_absolute() || !exe.is_file() || !dir.is_dir() {
        return Err(error(
            "Absolute CLI executable and existing directory required",
        ));
    }
    let auth_root = crate::account::launch_root(q["provider"].as_str().unwrap_or(""), &dir);
    if !q["resume_id"].is_null() {
        let id = string(q, "resume_id")?;
        let flag = if q["provider"] == "Codex" {
            "resume"
        } else {
            "--resume"
        };
        if !q["args"]
            .as_array()
            .is_some_and(|args| args.ends_with(&[json!(flag), json!(id)]))
        {
            return Err(error("Resume argument does not match conversation ID"));
        }
        let profile = json!({"provider":q["provider"],"auth_root":auth_root,"directory":dir});
        if crate::identity::verify(&profile, id, None).is_none() {
            return Err(error("Cannot verify saved conversation for this project and profile; use the resume picker"));
        }
        if let Some(old) = recovery {
            let original = session(old)?;
            if original["auth_root"] != profile["auth_root"] || recovery_id(old, &original) != id {
                return Err(error("Conversation changed; refresh the session list"));
            }
        }
    }
    let backend = q["backend"].as_str().unwrap_or("pty");
    if backend != "pty" {
        return Err(error("Unknown backend"));
    }
    if let Some(parent) = path.parent() {
        mkdir(parent)?;
    }
    fs::create_dir(path)?;
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o700))?;
    let path = fs::canonicalize(path)?;
    let runtime = pty_runtime_dir(&path)?;
    let id = unique();
    fs::write(runtime.join("owner"), &id)?;
    let raw = q["raw_recording"] == true;
    let v = json!({"version":1,"id":id,"provider":q["provider"],"backend":backend,"engine":"native","created_at":now(),"executable":exe,"telemetry":q["telemetry"]==true,"auth_root":auth_root,"directory":dir,"runtime":runtime,"archive":if raw{json!(path.join("output.ansi"))}else{Value::Null},"events":path.join("events.jsonl")});
    let mut v = v;
    if q["provider"] == "Claude" {
        v["auth_root_override"] =
            json!(std::env::var_os("CLAUDE_CONFIG_DIR").is_some_and(|value| !value.is_empty()));
    }
    v["temporary"] = json!(q["temporary"] == true);
    v["resume_id"] = q["resume_id"].clone();
    save(&path.join("session.json"), &v)?;
    if !label.is_empty() {
        save(&path.join("display.json"), &json!({"name":label}))?;
    }
    let args = if q["telemetry"] == true {
        crate::telemetry::prepare(&path, q, Path::new(string(&v, "auth_root")?))?
    } else {
        q["args"].clone()
    };
    save(
        &runtime.join("launch.json"),
        &json!({"executable":exe,"args":args,"editor":path.join("editor.json"),"remote_editor":q["remote_editor"]==true}),
    )?;
    let binary = runtime_exe()?;
    let log = fs::File::create(runtime.join("daemon.log"))?;
    let mut c = Command::new(&binary);
    c.arg("daemon")
        .arg(&path)
        .stdin(Stdio::null())
        .stdout(Stdio::from(log.try_clone()?))
        .stderr(Stdio::from(log));
    unsafe {
        c.pre_exec(|| {
            if libc::setsid() < 0 {
                Err(io::Error::last_os_error())
            } else {
                Ok(())
            }
        });
    }
    let mut child = c.spawn()?;
    let end = Instant::now() + Duration::from_secs(4);
    loop {
        if child.try_wait()?.is_some() {
            return Err(error("PTY daemon failed; inspect daemon.log"));
        }
        if control(&v, "status").is_ok() {
            break;
        }
        if Instant::now() > end {
            child.kill()?;
            child.wait()?;
            return Err(error("PTY startup timed out"));
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    if let Some(old) = recovery {
        save(
            &old.join("closure.json"),
            &json!({"reason":"resumed","replacement":path}),
        )?;
    }
    Ok(v)
}
pub fn stop(path: &Path) -> Result<Value> {
    let _recovery_lock = lock(&path.join("recovery.lock"), true)?;
    let _lock = lock(&path.join("stop.lock"), false)?;
    let v = session(path)?;
    let state = status(path)?;
    if state["state"] == "unavailable" {
        return Ok(state);
    }
    save(&path.join("closure.json"), &json!({"reason":"user_quit"}))?;
    if state["state"] == "stopped" || state["state"] == "interrupted" {
        return Ok(stopped(&v));
    }
    control(&v, "stop")?;
    let end = Instant::now() + Duration::from_secs(4);
    while Instant::now() < end {
        let latest = session(path)?;
        if latest["stopped"] == true {
            return Ok(stopped(&latest));
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    Err(error("PTY stop not verified"))
}
/// SSH owns the display PTY; no local Emacs endpoint is exported to the host.
pub fn attach_remote(path: &Path) -> Result<()> {
    let v = session(path)?;
    let _lease = lock(&path.join("attach.lock"), true)?;
    let state = status(path)?;
    if state["state"] != "running" || state["attached_clients"].as_u64() != Some(0) {
        return Err(error("Session not available for attachment"));
    }
    transport::attach(Path::new(string(&v, "runtime")?), |_| Ok(()))
}

pub fn attach(args: &[String]) -> Result<()> {
    if args.len() != 4 {
        return Err(error("attach SESSION EMACSCLIENT SOCKET TOKEN"));
    }
    let path = Path::new(&args[0]);
    let v = session(path)?;
    let _lease = lock(&path.join("attach.lock"), true)?;
    let s = status(path)?;
    if s["state"] != "running" || s["attached_clients"].as_u64() != Some(0) {
        return Err(error("Session not available for attachment"));
    }
    if !Path::new(&args[1]).is_absolute()
        || !Path::new(&args[2]).is_absolute()
        || args[3].is_empty()
        || args[3].len() > 128
    {
        return Err(error("Invalid editor endpoint"));
    }
    let mut endpoint = json!({"version":1,"client":args[1],"socket":args[2],"lease":path.join("attach.lock"),"attachment_token":args[3],"attachment_pid":std::process::id(),"connected":false});
    save(&path.join("editor.json"), &endpoint)?;
    let result = transport::attach(Path::new(string(&v, "runtime")?), |complete| {
        endpoint["connected"] = json!(true);
        endpoint["replay_complete"] = json!(complete);
        save(&path.join("editor.json"), &endpoint)
    });
    let _ = fs::remove_file(path.join("editor.json"));
    result
}
pub fn dispatch(action: &str, q: &Value) -> Result<Value> {
    match action {
        "start" => start(q),
        "rename" => rename(q),
        "persist" => {
            let path = Path::new(string(q, "session")?);
            let metadata = session(path)?;
            if metadata["stopped"] == true {
                return Err(error("Session has already ended"));
            }
            let reply = control(&metadata, "persist")
                .map_err(|e| error(format!("Daemon could not confirm persistence (older daemons may not support this): {e}")))?;
            if !reply["error"].is_null() || reply["temporary"] != false {
                return Err(error("Daemon did not confirm persistence"));
            }
            info(path)
        }
        "note-read" => crate::notes::dispatch(q, false),
        "note-save" => crate::notes::dispatch(q, true),
        "acknowledge" => acknowledge(q),
        "inspect" => {
            let p = Path::new(string(q, "session")?);
            Ok(json!({"metadata":info(p)?,"status":status(p)?}))
        }
        "stop" => stop(Path::new(string(q, "session")?)),
        "list-live" => {
            let root = Path::new(string(q, "root")?);
            let mut paths = std::collections::BTreeSet::new();
            if root.exists() {
                for entry in fs::read_dir(root)? {
                    let p = entry?.path();
                    if p.is_dir() {
                        paths.insert(p);
                    }
                }
            }
            if let Some(extra) = q["extra"].as_array() {
                for p in extra {
                    paths.insert(PathBuf::from(
                        p.as_str().ok_or_else(|| error("Invalid path"))?,
                    ));
                }
            }
            // Stopped history grows independently of the live inventory.
            // Keep concurrency bounded and skip event logs for excluded sessions.
            let paths: Vec<PathBuf> = paths.into_iter().collect();
            let mut entries = std::thread::scope(|scope| {
                let jobs:Vec<_>=paths.chunks(paths.len().div_ceil(8).max(1)).map(|chunk|scope.spawn(move || {
                    chunk.iter().filter_map(|path| {
                        let unknown = || Some(json!({"unverified":path}));
                        let Ok(s) = status(path) else { return unknown() };
                        match s["state"].as_str() {
                            Some("stopped") if q["include_stopped"] != true => return None,
                            Some("interrupted") if q["include_interrupted"] != true => return None,
                            Some("running" | "stopped" | "interrupted") => (),
                            _ => return unknown(),
                        }
                        let Ok(v) = info(path) else { return unknown() };
                        Some(json!({"session":path,"provider":v["provider"],"directory":v["directory"],"state":s["state"],"auth_root":v["auth_root"],"auth_root_override":v["auth_root_override"],"resume_id":recovery_id(path,&v),"attached_clients":s["attached_clients"],"remote":s["remote"],"name":v["name"],"created_at":v["created_at"],"last_input_at":s["last_input_at"],"last_output_at":s["last_output_at"],"notifications":v["notifications"],"temporary":v["temporary"],"observation":if q["observe"]==true {crate::usage::summary(path,&v)} else {Value::Null}}))
                    }).collect::<Vec<_>>()
                })).collect();
                jobs.into_iter()
                    .flat_map(|job| job.join().expect("Session query worker failed"))
                    .collect::<Vec<_>>()
            });
            if q["include_interrupted"] == true && q["include_stopped"] != true {
                retire_duplicates(&mut entries);
            }
            let sessions: Vec<_> = entries
                .iter()
                .filter(|e| e.get("session").is_some())
                .cloned()
                .collect();
            let unverified: Vec<_> = entries
                .iter()
                .filter_map(|e| e.get("unverified"))
                .cloned()
                .collect();
            Ok(json!({"sessions":sessions,"unverified":unverified}))
        }
        "guard-worktree" => {
            let root = Path::new(string(q, "root")?);
            let dir = fs::canonicalize(string(q, "directory")?)?;
            if root.exists() {
                for e in fs::read_dir(root)? {
                    let p = e?.path();
                    if !p.is_dir() {
                        continue;
                    }
                    let v = session(&p)?;
                    if Path::new(string(&v, "directory")?).starts_with(&dir) && v["stopped"] != true
                    {
                        return Err(error("Stop persistent session before worktree removal"));
                    }
                }
            }
            Ok(json!({"allowed":true}))
        }
        _ => Err(error("Unknown management operation")),
    }
}
