//! Per-user, per-session-root manager. SSH/TRAMP clients only relay JSON.
//! Session PTY daemons have independent lifetimes; stopping this manager keeps them.
use crate::common::*;
use serde_json::{json, Value};
use std::{
    fs,
    io::{Read, Write},
    os::unix::{
        fs::OpenOptionsExt,
        net::{UnixListener, UnixStream},
        process::CommandExt,
    },
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        Arc,
    },
    thread,
    time::{Duration, Instant},
};
const LIMIT: usize = 8 * 1024 * 1024;
const DEADLINE: Duration = Duration::from_secs(45);
static STOP: AtomicBool = AtomicBool::new(false);
extern "C" fn stop(_: i32) {
    STOP.store(true, Ordering::Relaxed);
}

pub fn root(value: Option<&str>) -> Result<PathBuf> {
    let value = value.unwrap_or("~/.eam/persistent");
    let path = if value == "~" || value.starts_with("~/") {
        PathBuf::from(std::env::var("HOME")?).join(value.strip_prefix("~/").unwrap_or(""))
    } else {
        PathBuf::from(value)
    };
    if !path.is_absolute() {
        return Err(error("Host root must be an absolute path or ~/ path"));
    }
    Ok(path)
}
fn descriptor(root: &Path) -> PathBuf {
    root.join(".host-daemon.json")
}
fn read_descriptor(root: &Path) -> Result<Value> {
    let info = read_json(&descriptor(root), 16384)?;
    let instance = string(&info, "instance")?;
    if info["protocol"] != 1
        || info["root"] != json!(fs::canonicalize(root)?)
        || instance.len() != 32
        || !instance.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return Err(error("Invalid host daemon descriptor"));
    }
    Ok(info)
}
fn frame(stream: &mut UnixStream, limit: usize) -> Result<Value> {
    // A length prefix prevents newline/EOF ambiguities and bounds allocation.
    let mut header = [0; 4];
    stream.read_exact(&mut header)?;
    let size = u32::from_be_bytes(header) as usize;
    if size > limit {
        return Err(error("Host frame exceeds limit"));
    }
    let mut bytes = vec![0; size];
    stream.read_exact(&mut bytes)?;
    Ok(serde_json::from_slice(&bytes)?)
}
fn send(stream: &mut UnixStream, value: &Value) -> Result<()> {
    let bytes = serde_json::to_vec(value)?;
    if bytes.len() > LIMIT {
        return Err(error("Host response exceeds limit"));
    }
    stream.write_all(&(bytes.len() as u32).to_be_bytes())?;
    stream.write_all(&bytes)?;
    Ok(())
}
fn exchange(info: &Value, action: &str, request: &Value) -> Result<Value> {
    let directory = Path::new(string(info, "runtime")?);
    private_dir(directory)?;
    let mut stream = UnixStream::connect(directory.join("host.sock"))?;
    stream.set_read_timeout(Some(Duration::from_secs(
        if matches!(action, "status" | "shutdown") {
            3
        } else {
            60
        },
    )))?;
    stream.set_write_timeout(Some(Duration::from_secs(3)))?;
    send(
        &mut stream,
        &json!({"protocol":1,"instance":info["instance"],"action":action,"request":request}),
    )?;
    let reply = frame(&mut stream, LIMIT)?;
    if reply["host_protocol"] != 1 || reply["instance"] != info["instance"] {
        return Err(error("Host daemon identity/protocol mismatch"));
    }
    if let Some(problem) = reply["error"].as_str() {
        return Err(error(problem));
    }
    Ok(reply)
}
pub fn status(path: &Path) -> Result<Value> {
    if !path.exists() {
        return Ok(json!({"state":"stopped"}));
    }
    private_dir(path)?;
    // The lifetime lock, not a PID or a stale file, determines whether it is safe to start.
    if lock(&path.join(".host-daemon.lock"), true).is_ok() {
        return Ok(json!({"state":"stopped"}));
    }
    let info = read_descriptor(path)?;
    let reply = exchange(&info, "status", &json!({}))?;
    Ok(reply["result"].clone())
}
fn start(path: &Path) -> Result<Value> {
    mkdir(path)?;
    private_dir(path)?;
    let path = fs::canonicalize(path)?;
    if status(&path).is_ok_and(|v| v["state"] == "running") {
        return read_descriptor(&path);
    }
    let launch_deadline = Instant::now() + Duration::from_secs(5);
    let _launch = loop {
        match lock(&path.join(".host-launch.lock"), true) {
            Ok(guard) => break guard,
            Err(_) if Instant::now() < launch_deadline => thread::sleep(Duration::from_millis(25)),
            Err(_) => {
                return Err(error(
                    "Host daemon startup already in progress; retry shortly",
                ))
            }
        }
    };
    // Never replace a manager with an occupied lock, even if its socket is unavailable.
    if lock(&path.join(".host-daemon.lock"), true).is_err() {
        status(&path)?;
        return read_descriptor(&path);
    }
    let log = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path.join(".host-daemon.log"))?;
    let mut command = Command::new(runtime_exe()?);
    command
        .args(["host-daemon", "run"])
        .arg(&path)
        .stdin(Stdio::null())
        .stdout(Stdio::from(log.try_clone()?))
        .stderr(Stdio::from(log));
    unsafe {
        command.pre_exec(|| {
            if libc::setsid() < 0 {
                Err(std::io::Error::last_os_error())
            } else {
                Ok(())
            }
        });
    }
    let mut child = command.spawn()?;
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if child.try_wait()?.is_some() {
            return Err(error("Host daemon failed; inspect .host-daemon.log"));
        }
        if status(&path).is_ok_and(|v| v["state"] == "running") {
            return read_descriptor(&path);
        }
        thread::sleep(Duration::from_millis(25));
    }
    // A slow start has an uncertain outcome. Do not spawn another instance.
    Err(error(
        "Host daemon readiness timed out; inspect status before retrying",
    ))
}
pub fn request(action: &str, q: &Value) -> Result<Value> {
    if !["probe", "list", "inspect", "start", "stop"].contains(&action) {
        return Err(error("Unknown host action"));
    }
    let path = root(q["root"].as_str())?;
    let info = start(&path)?;
    exchange(&info, action, q)
}
pub fn command(args: &[String]) -> Result<Value> {
    if args.is_empty() || args.len() > 2 {
        return Err(error("host-daemon start|status|stop|run [ROOT]"));
    }
    let path = root(args.get(1).map(String::as_str))?;
    match args[0].as_str() {
        "start" => {
            start(&path)?;
            status(&path)
        }
        "status" => status(&path),
        "stop" => {
            if status(&path)?["state"] == "stopped" {
                return Ok(json!({"state":"stopped"}));
            }
            let info = read_descriptor(&path)?;
            exchange(&info, "shutdown", &json!({}))?;
            let deadline = Instant::now() + DEADLINE + Duration::from_secs(5);
            while Instant::now() < deadline {
                if lock(&path.join(".host-daemon.lock"), true).is_ok() {
                    return Ok(json!({"state":"stopped","sessions_preserved":true}));
                }
                thread::sleep(Duration::from_millis(25));
            }
            Err(error(
                "Host daemon shutdown not verified; CLI sessions are independent",
            ))
        }
        "run" => {
            run(&path)?;
            Ok(json!({"state":"stopped"}))
        }
        _ => Err(error("host-daemon start|status|stop|run [ROOT]")),
    }
}
fn worker(action: &str, q: &Value) -> Result<Value> {
    // One subprocess per operation: provider profile overrides never leak across requests.
    let mut child = Command::new(runtime_exe()?)
        .args(["host-worker", action])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let input = serde_json::to_vec(q)?;
    if let Err(e) = child.stdin.take().unwrap().write_all(&input) {
        let _ = child.kill();
        let _ = child.wait();
        return Err(e.into());
    }
    let stdout = child.stdout.take().unwrap();
    let reader = thread::spawn(move || {
        let mut bytes = Vec::new();
        stdout
            .take(LIMIT as u64 + 1)
            .read_to_end(&mut bytes)
            .map(|_| bytes)
    });
    let deadline = Instant::now() + DEADLINE;
    let result = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Ok(status),
            Err(e) => break Err(e.into()),
            _ if Instant::now() >= deadline => {
                break Err(error(
                    "Host operation timed out; mutation outcome is unverified",
                ))
            }
            _ => thread::sleep(Duration::from_millis(10)),
        }
    };
    if result.is_err() {
        let _ = child.kill();
        let _ = child.wait();
    }
    let bytes = reader
        .join()
        .map_err(|_| error("Host response reader failed"))??;
    let status = result?;
    if bytes.len() > LIMIT {
        return Err(error("Host response exceeds limit"));
    }
    let v: Value = serde_json::from_slice(&bytes)?;
    if !status.success() {
        return Err(error(v["error"].as_str().unwrap_or("Host worker failed")));
    }
    Ok(v)
}
fn handle(mut stream: UnixStream, info: Value, active: Arc<AtomicUsize>) {
    let reply = (|| -> Result<Value> {
        stream.set_read_timeout(Some(Duration::from_secs(3)))?;
        stream.set_write_timeout(Some(Duration::from_secs(3)))?;
        let request = frame(&mut stream, 65536)?;
        if request["protocol"] != 1 || request["instance"] != info["instance"] {
            return Err(error("Host daemon identity/protocol mismatch"));
        }
        let action = string(&request, "action")?;
        let value = match action {
            "status" => {
                json!({"state":if STOP.load(Ordering::Relaxed) {"stopping"} else {"running"},
                               "pid":std::process::id(),"instance":info["instance"],"root":info["root"],"protocol":1})
            }
            "shutdown" => {
                STOP.store(true, Ordering::Relaxed);
                json!({"state":"stopping","sessions_preserved":true})
            }
            "probe" | "list" | "inspect" | "start" | "stop" => {
                if STOP.load(Ordering::Relaxed) {
                    return Err(error("Host daemon is stopping"));
                }
                let mut q = request["request"].clone();
                if !q.is_object() {
                    return Err(error("Host request must be an object"));
                }
                q["root"] = info["root"].clone();
                worker(action, &q)?
            }
            _ => return Err(error("Unknown host action")),
        };
        Ok(json!({"host_protocol":1,"instance":info["instance"],"result":value}))
    })();
    let reply = reply.unwrap_or_else(
        |e| json!({"host_protocol":1,"instance":info["instance"],"error":e.to_string()}),
    );
    let _ = send(&mut stream, &reply);
    active.fetch_sub(1, Ordering::Relaxed);
}
fn run(path: &Path) -> Result<()> {
    mkdir(path)?;
    private_dir(path)?;
    let path = fs::canonicalize(path)?;
    let _lifetime = lock(&path.join(".host-daemon.lock"), true)?;
    STOP.store(false, Ordering::Relaxed);
    unsafe {
        libc::signal(libc::SIGTERM, stop as *const () as usize);
        libc::signal(libc::SIGINT, stop as *const () as usize);
    }
    let runtime = runtime_dir()?;
    let result = (|| -> Result<()> {
        let listener = UnixListener::bind(runtime.join("host.sock"))?;
        listener.set_nonblocking(true)?;
        let info = json!({"protocol":1,"instance":unique(),"pid":std::process::id(),"root":path,"runtime":runtime});
        save(&descriptor(&path), &info)?;
        let active = Arc::new(AtomicUsize::new(0));
        let mut jobs: Vec<thread::JoinHandle<()>> = Vec::new();
        while !STOP.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    if active.load(Ordering::Relaxed) >= 8 {
                        stream.set_write_timeout(Some(Duration::from_millis(100)))?;
                        let _ = send(
                            &mut stream,
                            &json!({"host_protocol":1,"instance":info["instance"],"error":"Host daemon busy; retry later"}),
                        );
                    } else {
                        active.fetch_add(1, Ordering::Relaxed);
                        let info = info.clone();
                        let active = active.clone();
                        jobs.push(thread::spawn(move || handle(stream, info, active)));
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(10))
                }
                Err(e) => return Err(e.into()),
            }
            let mut index = 0;
            while index < jobs.len() {
                if jobs[index].is_finished() {
                    let _ = jobs.swap_remove(index).join();
                } else {
                    index += 1;
                }
            }
        }
        drop(listener);
        for job in jobs {
            let _ = job.join();
        }
        Ok(())
    })();
    let _ = fs::remove_file(descriptor(&path));
    let _ = fs::remove_dir_all(runtime);
    result
}
