//! Resolve identities without trusting callbacks, filenames or project recency alone.
use crate::common::*;
use rusqlite::{Connection, OpenFlags};
use serde_json::{json, Value};
use std::{
    fs,
    io::{BufRead, BufReader, Read},
    path::{Path, PathBuf},
    time::Duration,
};

fn uuid(id: &str) -> bool {
    id.len() == 36
        && id.bytes().enumerate().all(|(i, b)| match i {
            8 | 13 | 18 | 23 => b == b'-',
            _ => b.is_ascii_hexdigit(),
        })
}
fn db(root: &Path, name: &str) -> Option<Connection> {
    let c = Connection::open_with_flags(root.join(name), OpenFlags::SQLITE_OPEN_READ_ONLY).ok()?;
    c.busy_timeout(Duration::from_millis(100)).ok()?;
    Some(c)
}
fn claude_file(root: &Path, id: &str, hint: Option<&str>) -> Option<PathBuf> {
    let projects = root.join("projects");
    let name = format!("{id}.jsonl");
    let path = if let Some(hint) = hint {
        fs::canonicalize(hint).ok()?
    } else {
        let mut found = None;
        for (i, project) in fs::read_dir(&projects).ok()?.enumerate() {
            if i >= 1024 {
                return None;
            }
            let file = project.ok()?.path().join(&name);
            if file.is_file() && found.replace(fs::canonicalize(file).ok()?).is_some() {
                return None;
            }
        }
        found?
    };
    (path.parent()?.parent()? == projects && path.file_name()? == name.as_str()).then_some(path)
}
pub fn verify(m: &Value, id: &str, hint: Option<&str>) -> Option<Value> {
    if !uuid(id) {
        return None;
    }
    let id = id.to_ascii_lowercase();
    let root = fs::canonicalize(m["auth_root"].as_str()?).ok()?;
    let dir = fs::canonicalize(m["directory"].as_str()?).ok()?;
    let same = |v: &Value| v.as_str().and_then(|s| fs::canonicalize(s).ok()).as_ref() == Some(&dir);
    let mut directory = m["directory"].clone();
    let file = match m["provider"].as_str()? {
        "Codex" => {
            let c = db(&root, "state_5.sqlite")?;
            let (cwd, path): (String, String) = c
                .query_row(
                    "SELECT cwd, rollout_path FROM threads
                 WHERE id=? AND archived=0 AND source='cli'",
                    [&id],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .ok()?;
            let path = fs::canonicalize(path).ok()?;
            if fs::canonicalize(&cwd).ok()? != dir
                || !path.starts_with(root.join("sessions"))
                || !path
                    .file_name()?
                    .to_str()?
                    .ends_with(&format!("{id}.jsonl"))
            {
                return None;
            }
            directory = json!(cwd);
            path
        }
        "Claude" => claude_file(&root, &id, hint)?,
        _ => return None,
    };
    if !file.is_file() {
        return None;
    }
    let reader = BufReader::new(fs::File::open(&file).ok()?.take(1024 * 1024));
    for line in reader.lines().take(128) {
        let row: Value = serde_json::from_str(&line.ok()?).ok()?;
        if m["provider"] == "Codex" {
            let p = &row["payload"];
            if row["type"] != "session_meta"
                || p["id"] != id
                || !same(&p["cwd"])
                || p["source"] != "cli"
            {
                return None;
            }
        } else {
            if row["isSidechain"] == true {
                return None;
            }
            if !matches!(row["type"].as_str(), Some("user" | "assistant")) {
                continue;
            }
            if row["sessionId"] != id || !same(&row["cwd"]) {
                return None;
            }
        }
        return Some(json!({"provider":m["provider"],"id":id,"directory":directory,"path":file}));
    }
    None
}

pub fn bound(path: &Path, m: &Value, t: &Value) -> Option<Value> {
    if let Some(id) = t["id"].as_str() {
        if let Some(entry) = verify(m, id, t["path"].as_str()) {
            return Some(entry);
        }
    }
    let note = read_json(&path.join("note-binding.json"), 16384).unwrap_or_default();
    if note[0] == m["provider"] && note[1] == m["auth_root"] {
        if let Some(entry) = note[2].as_str().and_then(|id| verify(m, id, None)) {
            return Some(entry);
        }
    }
    verify(m, m["resume_id"].as_str()?, None)
}

// Last resort for old interrupted Codex sessions whose callback and note
// binding were both overwritten. Never persist notification text or guess
// from the latest thread. Reject ambiguous and oversized searches.
fn from_notice(path: &Path, m: &Value, t: &Value) -> Option<Value> {
    if m["provider"] != "Codex" {
        return None;
    }
    let events = bounded(&path.join("events.jsonl"), 256 * 1024).ok()?;
    let last: Value =
        serde_json::from_slice(events.split(|b| *b == b'\n').rfind(|s| !s.is_empty())?).ok()?;
    let body = last["body"].as_str()?.trim();
    let prefix = body.trim_end_matches('…').trim_end();
    if prefix.chars().count() < 64 {
        return None;
    }
    let start = (m["created_at"].as_f64()? * 1000.) as i64;
    let end = (m["last_output_at"]
        .as_f64()
        .or_else(|| t["timestamp"].as_f64())?
        * 1000.) as i64;
    let root = Path::new(m["auth_root"].as_str()?);
    let state = db(root, "state_5.sqlite")?;
    let history = db(root, "thread_history_1.sqlite")?;
    let mut candidates = state
        .prepare(
            "SELECT id FROM threads WHERE cwd=? AND source='cli'
         AND archived=0 AND updated_at>=? LIMIT 129",
        )
        .ok()?;
    let mut ids = candidates
        .query((m["directory"].as_str()?, start / 1000))
        .ok()?;
    let mut messages = history
        .prepare(
            "SELECT substr(item_json,1,65536) FROM thread_items
         WHERE thread_id=? AND item_type='agentMessage'
         AND created_at_ms BETWEEN ? AND ? LIMIT 513",
        )
        .ok()?;
    let mut found = None;
    let mut budget = 512;
    for i in 0..=128 {
        let Some(row) = ids.next().ok()? else { break };
        if i == 128 {
            return None;
        }
        let id: String = row.get(0).ok()?;
        let mut rows = messages.query((&id, start, end)).ok()?;
        while let Some(row) = rows.next().ok()? {
            if budget == 0 {
                return None;
            }
            budget -= 1;
            let msg: Value = serde_json::from_str(&row.get::<_, String>(0).ok()?).ok()?;
            if msg["phase"] != "final_answer" {
                continue;
            }
            let text = msg["text"]
                .as_str()?
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            if text == body || (body.ends_with('…') && text.starts_with(prefix)) {
                if found.is_some() {
                    return None;
                }
                found = Some(verify(m, &id, None)?);
                break;
            }
        }
    }
    found
}
pub fn recovery_id(path: &Path, m: &Value) -> Value {
    let t = read_json(&path.join("telemetry.json"), 16384).unwrap_or_default();
    bound(path, m, &t)
        .or_else(|| from_notice(path, m, &t))
        .map(|v| v["id"].clone())
        .unwrap_or_default()
}
