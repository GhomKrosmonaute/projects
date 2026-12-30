//! What the next agent has to know, built locally: an exhausted agent cannot summarise.

use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::fmt::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    User,
    Assistant,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Message {
    pub role: Role,
    pub agent: String,
    pub text: String,
}

const REQUEST_MAX: usize = 8_000;
const MESSAGE_MAX: usize = 3_000;
const HISTORY_MAX: usize = 24_000;

fn clip(s: &str, max: usize) -> String {
    match s.char_indices().nth(max) {
        Some((i, _)) => format!("{}\n[...truncated]", &s[..i]),
        None => s.to_owned(),
    }
}

fn git(cwd: &Path, args: &[&str]) -> String {
    let out = Command::new("git").arg("-C").arg(cwd).args(args).output();
    out.ok().filter(|o| o.status.success()).map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned()).unwrap_or_default()
}

pub fn render(cwd: &Path, messages: &[Message], unfinished: bool) -> String {
    let mut out = String::from("# Conversation handoff\n\n");
    let state = if unfinished { "interrupted by a quota limit, UNFINISHED" } else { "the last turn was completed" };
    let _ = writeln!(out, "Working directory: {}\nState: {state}\n", cwd.display());
    if let Some(m) = messages.iter().rev().find(|m| m.role == Role::User) {
        let _ = writeln!(out, "## Latest user request\n\n{}\n", clip(&m.text, REQUEST_MAX));
    }
    // Most recent first, until the budget is spent, then back in order.
    let (mut kept, mut size) = (vec![], 0);
    for m in messages.iter().rev() {
        let who = if m.role == Role::User { "User" } else { m.agent.as_str() };
        let block = format!("### {who}\n\n{}\n\n", clip(&m.text, MESSAGE_MAX));
        size += block.len();
        if size > HISTORY_MAX {
            break;
        }
        kept.push(block);
    }
    let _ = writeln!(out, "## History ({} of {} messages)\n", kept.len(), messages.len());
    kept.iter().rev().for_each(|b| out.push_str(b));
    let _ = writeln!(
        out,
        "## Git state\n\nBranch: {}\n\n```\n{}\n\n{}\n```",
        git(cwd, &["branch", "--show-current"]),
        clip(&git(cwd, &["status", "--short"]), 4_000),
        clip(&git(cwd, &["diff", "HEAD", "--stat"]), 4_000),
    );
    out
}

/// Writes the handoff and returns the prompt pointing to it. The prompt is a single short line because
/// argument length is limited and Windows .cmd shims break on newlines.
pub fn write(dir: &Path, content: &str, unfinished: bool) -> Result<(PathBuf, String)> {
    std::fs::create_dir_all(dir)?;
    let path = dir.join(format!("{}.md", uuid::Uuid::new_v4()));
    std::fs::write(&path, content)?;
    let todo = if unfinished {
        "Then continue the unfinished work; check the files first, some of it may already be done."
    } else {
        "The work is up to date: do not start anything new, confirm in one sentence and wait."
    };
    let prompt = format!(
        "Another coding agent took part in this conversation. Read the handoff file {} for what happened. {todo}",
        path.display()
    );
    Ok((path, prompt))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_request_and_the_end() {
        let msg = |role, text: String| Message { role, agent: "a".into(), text };
        let mut all = vec![msg(Role::User, "THE REQUEST".into())];
        all.extend((0..50).map(|i| msg(Role::Assistant, format!("step {i} {}", "é".repeat(2_000)))));
        let text = render(Path::new("/nowhere"), &all, true);
        assert!(text.contains("THE REQUEST") && text.contains("step 49") && !text.contains("step 3 "));
        assert!(text.len() < 40_000);
    }
}
