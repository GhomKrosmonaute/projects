use crate::agent::{Discover, DiscoverHistory, Rule, RuleEvent, Transcript};
use chrono::{DateTime, Utc};
use serde_json::Value;
use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    User(String),
    Assistant(String),
    TurnEnd,
    Exhausted { resets_at: Option<DateTime<Utc>> },
}

fn files(pattern: &str) -> Vec<PathBuf> {
    let full = match (pattern.strip_prefix("~/"), dirs::home_dir()) {
        (Some(rest), Some(home)) => format!("{}/{rest}", glob::Pattern::escape(&home.to_string_lossy())),
        _ => pattern.to_owned(),
    };
    glob::glob(&full).map(|g| g.flatten().collect()).unwrap_or_default()
}

/// Complete lines added after `offset`, which moves past them.
fn new_lines(path: &Path, offset: &mut u64) -> Vec<Value> {
    let mut read = || -> std::io::Result<Vec<u8>> {
        let mut file = File::open(path)?;
        if file.metadata()?.len() < *offset {
            *offset = 0; // rewritten file
        }
        file.seek(SeekFrom::Start(*offset))?;
        let mut buf = vec![];
        file.read_to_end(&mut buf)?;
        // A line still being written waits for the next call.
        buf.truncate(buf.iter().rposition(|b| *b == b'\n').map_or(0, |i| i + 1));
        *offset += buf.len() as u64;
        Ok(buf)
    };
    let buf = read().unwrap_or_default();
    buf.split(|b| *b == b'\n').filter_map(|l| serde_json::from_slice(l).ok()).collect()
}

/// A session id chosen by the agent. `known`: the session existed before.
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    pub id: String,
    pub known: bool,
}

/// Finds the id an agent gave to the session we just started.
pub enum Discovery {
    Log { path: PathBuf, pattern: regex::Regex, follow: bool },
    History { spec: DiscoverHistory, cwd: PathBuf, offsets: HashMap<PathBuf, u64> },
}

impl Discovery {
    /// Call before the launch: only what is written afterwards counts.
    pub fn before_launch(spec: &Discover, cwd: &Path, log: &Path) -> anyhow::Result<Self> {
        let size = |p: PathBuf| Some((p.clone(), p.metadata().ok()?.len()));
        Ok(match spec {
            Discover::Log(d) => Self::Log { path: log.to_owned(), pattern: regex::Regex::new(&d.pattern)?, follow: d.follow },
            Discover::History(d) => Self::History {
                offsets: files(&d.glob).into_iter().filter_map(size).collect(),
                spec: d.clone(),
                cwd: canonical(cwd),
            },
        })
    }

    /// Keeps being useful after the first id.
    pub fn follows(&self) -> bool {
        matches!(self, Self::Log { follow: true, .. })
    }

    pub fn poll(&mut self) -> Option<Found> {
        let (spec, wanted, offsets) = match self {
            Self::Log { path, pattern, follow } => {
                let log = std::fs::read(path).ok()?;
                let log = String::from_utf8_lossy(&log);
                let mut all = pattern.captures_iter(&log);
                let found = if *follow { all.last() } else { all.next() }?;
                return Some(Found { id: found.name("id")?.as_str().to_owned(), known: found.name("known").is_some() });
            }
            Self::History { spec, cwd, offsets } => (spec, cwd, offsets),
        };
        for path in files(&spec.glob) {
            for line in new_lines(&path, offsets.entry(path.clone()).or_default()) {
                let get = |p: &str| line.pointer(p).and_then(Value::as_str);
                if let (Some(cwd), Some(id)) = (get(&spec.cwd), get(&spec.id))
                    && canonical(Path::new(cwd)) == *wanted
                {
                    return Some(Found { id: id.to_owned(), known: false });
                }
            }
        }
        None
    }
}

fn canonical(p: &Path) -> PathBuf {
    p.canonicalize().unwrap_or_else(|_| p.to_owned())
}

pub struct Tail {
    glob: String,
    rules: Vec<Rule>,
    offsets: HashMap<PathBuf, u64>,
}

impl Tail {
    /// `from_end` skips the past of a resumed session.
    pub fn new(spec: &Transcript, session_id: &str, from_end: bool) -> Self {
        let glob = spec.glob.replace("{session_id}", &glob::Pattern::escape(session_id));
        let mut offsets = HashMap::new();
        if from_end {
            for path in files(&glob) {
                let len = path.metadata().map_or(0, |m| m.len());
                offsets.insert(path, len);
            }
        }
        Self { glob, rules: spec.rules.clone(), offsets }
    }

    pub fn poll(&mut self) -> Vec<Event> {
        let mut events = vec![];
        for path in files(&self.glob) {
            for line in new_lines(&path, self.offsets.entry(path.clone()).or_default()) {
                events.extend(interpret(&self.rules, &line));
            }
        }
        events
    }
}

pub fn interpret(rules: &[Rule], line: &Value) -> Vec<Event> {
    let mut events = vec![];
    for rule in rules.iter().filter(|r| matches(r, line)) {
        let text = || rule.text.as_ref().and_then(|p| line.pointer(p)).map(text_of).unwrap_or_default();
        match rule.event {
            RuleEvent::User => events.push(Event::User(text())),
            RuleEvent::Assistant => events.push(Event::Assistant(text())),
            RuleEvent::TurnEnd => events.push(Event::TurnEnd),
            RuleEvent::Exhausted => {
                let reset = rule.reset.as_ref().and_then(|p| line.pointer(p));
                let resets_at = reset.and_then(|v| crate::quota::reset_value(v, Utc::now()));
                return vec![Event::Exhausted { resets_at }];
            }
        }
    }
    events.retain(|e| !matches!(e, Event::User(t) | Event::Assistant(t) if t.trim().is_empty()));
    events
}

fn matches(rule: &Rule, line: &Value) -> bool {
    let missing = |v: Option<&Value>| match v {
        None | Some(Value::Null | Value::Bool(false)) => true,
        Some(Value::Array(a)) => a.is_empty(),
        _ => false,
    };
    rule.when.iter().all(|(p, v)| line.pointer(p) == Some(v)) && rule.absent.iter().all(|p| missing(line.pointer(p)))
}

/// Plain string, or the `text` parts of a content array.
fn text_of(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Array(parts) => {
            let texts: Vec<_> = parts.iter().filter_map(|p| p.get("text")?.as_str()).collect();
            texts.join("\n")
        }
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::Registry;
    use serde_json::json;

    fn events(agent: &str, line: Value) -> Vec<Event> {
        interpret(&Registry::builtin().get(agent).unwrap().transcript.as_ref().unwrap().rules, &line)
    }

    #[test]
    fn claude_lines() {
        let end = json!({"type":"assistant","isSidechain":false,
            "message":{"stop_reason":"end_turn","content":[{"type":"text","text":"ok"}]}});
        assert_eq!(events("claude", end), [Event::Assistant("ok".into()), Event::TurnEnd]);
        let thinking = json!({"type":"assistant","isSidechain":false,
            "message":{"stop_reason":"end_turn","content":[{"type":"thinking","thinking":"hm"}]}});
        assert!(events("claude", thinking).is_empty());
        let side = json!({"type":"assistant","isSidechain":true,"message":{"stop_reason":"end_turn","content":[]}});
        assert!(events("claude", side).is_empty());
        let limit = json!({"type":"assistant","isSidechain":false,"error":"rate_limit",
            "quotaLimits":{"resetsAt":1795716000},"message":{"content":[{"type":"text","text":"limit"}]}});
        let resets_at = DateTime::from_timestamp(1795716000, 0);
        assert_eq!(events("claude", limit), [Event::Exhausted { resets_at }]);
        let tool = json!({"type":"user","isSidechain":false,"toolUseResult":{"a":1},"message":{"content":"x"}});
        assert!(events("claude", tool).is_empty());
    }

    #[test]
    fn agy_tool_call_is_not_a_turn_end() {
        let line = |tools: Value| json!({"type":"PLANNER_RESPONSE","status":"DONE","content":"t","tool_calls":tools});
        assert_eq!(events("agy", line(json!([{"name":"x"}]))), [Event::Assistant("t".into())]);
        assert_eq!(events("agy", line(json!([]))).len(), 2);
    }

    #[test]
    fn codex_items() {
        let item = |kind: &str| json!({"type":"event_msg","payload":{"type":"item_completed",
            "item":{"type":kind,"content":[{"type":"text","text":"ok"}]}}});
        assert_eq!(events("codex", item("UserMessage")), [Event::User("ok".into())]);
        assert_eq!(events("codex", item("AgentMessage")), [Event::Assistant("ok".into())]);
        assert!(events("codex", item("Reasoning")).is_empty());
        assert_eq!(events("codex", json!({"type":"event_msg","payload":{"type":"task_complete"}})), [Event::TurnEnd]);
    }

    #[test]
    fn partial_lines_wait() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a");
        let mut offset = 0;
        std::fs::write(&path, "{\"a\":1}\n{\"a\"").unwrap();
        assert_eq!(new_lines(&path, &mut offset).len(), 1);
        std::fs::write(&path, "{\"a\":1}\n{\"a\":2}\n").unwrap();
        assert_eq!(new_lines(&path, &mut offset), [json!({"a":2})]);
    }
}
