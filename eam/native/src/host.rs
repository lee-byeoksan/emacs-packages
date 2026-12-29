//! Machine-local operations invoked over SSH. Paths and credentials stay here.
use crate::{common::*, session};
use serde_json::{json, Value};
use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
};

fn absolute(value: &str) -> Result<PathBuf> {
    let p = if value == "~" || value.starts_with("~/") {
        PathBuf::from(std::env::var("HOME")?).join(value.strip_prefix("~/").unwrap_or(""))
    } else {
        PathBuf::from(value)
    };
    if !p.is_absolute() {
        return Err(error("Remote path must be absolute or start with ~/"));
    }
    Ok(p)
}
fn executable(value: &str) -> Result<PathBuf> {
    let candidates: Vec<_> = if value.contains('/') {
        vec![absolute(value)?]
    } else {
        std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
            .map(|p| p.join(value))
            .collect()
    };
    candidates
        .into_iter()
        .find(|p| {
            p.is_absolute()
                && p.is_file()
                && fs::metadata(p).is_ok_and(|m| m.permissions().mode() & 0o111 != 0)
        })
        .ok_or_else(|| {
            error("CLI executable not found in remote PATH; configure an absolute executable")
        })
}
fn inspect(path: &Path) -> Result<Value> {
    let mut v = session::dispatch("inspect", &json!({"session":path}))?;
    v["metadata"]["resume_id"] = session::recovery_id(path, &v["metadata"]);
    v["session"] = json!(path);
    Ok(v)
}
pub fn dispatch(action: &str, q: &Value) -> Result<Value> {
    let root = absolute(q["root"].as_str().unwrap_or("~/.eam/persistent"))?;
    match action {
        "probe" => Ok(json!({"os":std::env::consts::OS,"arch":std::env::consts::ARCH,"root":root})),
        "list" => session::dispatch(
            "list-live",
            &json!({"root":root,"include_interrupted":true,"include_stopped":true}),
        ),
        "inspect" | "stop" => {
            let path = absolute(string(q, "session")?)?;
            if action == "inspect" {
                inspect(&path)
            } else {
                session::stop(&path)
            }
        }
        "start" => {
            let id = string(q, "request_id")?;
            if id.len() != 32 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err(error("Invalid request ID"));
            }
            mkdir(&root)?;
            private_dir(&root)?;
            let root = fs::canonicalize(root)?;
            let _guard = lock(&root.join(format!(".request-{id}.lock")), true)?;
            let receipt = root.join(format!(".request-{id}.json"));
            let path = root.join(format!("ssh-{id}"));
            if receipt.exists() {
                if read_json(&receipt, 16384)? != *q {
                    return Err(error("Request ID reused with different parameters"));
                }
                if path.exists() {
                    return inspect(&path);
                }
                // No session directory means start never began. Reusing this ID is safe.
            }
            let mut request = q.clone();
            let source = q["resume_session"].as_str().map(absolute).transpose()?;
            let _resume_guard = if let Some(p) = &source {
                Some(lock(&p.join("host-resume.lock"), true)?)
            } else {
                None
            };
            if let Some(p) = &source {
                let old = inspect(p)?;
                let state = old["status"]["state"].as_str().unwrap_or("");
                if !["stopped", "interrupted"].contains(&state) {
                    return Err(error("Session is running or unverified; attach instead"));
                }
                let v = &old["metadata"];
                let resume = v["resume_id"].as_str().ok_or_else(|| {
                    error("No recorded conversation ID; cannot safely resume this session")
                })?;
                for field in ["provider", "directory", "executable", "name"] {
                    request[field] = v[field].clone();
                }
                request["resume_id"] = json!(resume);
                request["args"] = json!([
                    if v["provider"] == "Claude" {
                        "--resume"
                    } else {
                        "resume"
                    },
                    resume
                ]);
                if state == "interrupted" {
                    request["recover_from"] = json!(p);
                }
                if let Some(auth) = v["auth_root"].as_str() {
                    if v["provider"] == "Codex" {
                        std::env::set_var("CODEX_HOME", auth);
                    } else if v["auth_root_override"] == true {
                        std::env::set_var("CLAUDE_CONFIG_DIR", auth);
                    } else {
                        std::env::remove_var("CLAUDE_CONFIG_DIR");
                    }
                }
            } else {
                request["args"] = json!([]);
            }
            let provider = string(&request, "provider")?;
            if !["Claude", "Codex"].contains(&provider) {
                return Err(error("Unsupported provider"));
            }
            let exe = executable(request["executable"].as_str().unwrap_or(
                if provider == "Claude" {
                    "claude"
                } else {
                    "codex"
                },
            ))?;
            request["executable"] = json!(exe);
            request["directory"] = json!(absolute(string(&request, "directory")?)?);
            request["session"] = json!(path);
            request["backend"] = json!("pty");
            request["temporary"] = json!(false);
            request["remote_editor"] = json!(true);
            request["telemetry"] = json!(q["telemetry"] != false);
            save(&receipt, q)?;
            session::start(&request)?;
            inspect(&path)
        }
        _ => Err(error("Unknown host action")),
    }
}
