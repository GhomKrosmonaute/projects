use crate::agent::Registry;
use crate::process::{RunOptions, run};
use anyhow::{Result, bail};
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

const BEFORE_MAX: usize = 6_000;
const AFTER_MAX: usize = 2_000;

/// Files whose content must never be sent to a model.
pub fn is_private(path: &Path) -> bool {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    if name == ".env" || name.starts_with(".env.") {
        return true;
    }
    let Some(dir) = path.parent() else { return true };
    let mut cmd = std::process::Command::new("git");
    cmd.arg("-C").arg(dir).args(["check-ignore", "-q"]).arg(path).stderr(std::process::Stdio::null());
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut cmd, 0x0800_0000); // no console window
    let status = cmd.status();
    // 0: ignored, 1: not ignored. 128 (not a repository) has nothing to ignore.
    !matches!(status.map(|s| s.code()), Ok(Some(1 | 128)))
}

fn prompt(path: &Path, before: &str, after: &str) -> String {
    let start = before.char_indices().rev().nth(BEFORE_MAX).map_or(0, |(i, _)| i);
    let end = after.char_indices().nth(AFTER_MAX).map_or(after.len(), |(i, _)| i);
    format!(
        "You are a code completion engine. Write only the text to insert at <CURSOR>: the next few lines, at most 15, \
         with correct indentation. No explanation, no code fence, no repetition of the existing code. \
         If nothing useful fits, write nothing.\n\nFile: {}\n\n{}<CURSOR>{}",
        path.file_name().unwrap_or_default().to_string_lossy(),
        &before[start..],
        &after[..end],
    )
}

fn clean(out: &str) -> String {
    let mut lines: Vec<_> = out.trim_end().lines().collect();
    if lines.first().is_some_and(|l| l.trim_start().starts_with("```")) {
        lines.remove(0);
        if lines.last().is_some_and(|l| l.trim() == "```") {
            lines.pop();
        }
    }
    lines.join("\n")
}

/// The editor has already indented the line: a repeated indentation would double it.
fn fit(before: &str, text: &str) -> String {
    let line = before.rsplit('\n').next().unwrap_or_default();
    if !line.trim().is_empty() {
        return text.into();
    }
    let text = text.trim_start_matches('\n');
    text.strip_prefix(line).unwrap_or(text).into()
}

/// Tries `(agent, model)` pairs in order and returns the first answer with its agent.
pub fn complete(
    reg: &Registry,
    chain: &[(String, Option<String>)],
    path: &Path,
    before: &str,
    after: &str,
    cancel: &AtomicBool,
) -> Result<(String, String)> {
    if is_private(path) {
        bail!("private file: completion is disabled");
    }
    let prompt = prompt(path, before, after);
    // An empty directory keeps agents from loading the project on every request.
    let cwd = std::env::temp_dir().join("ghom-projects-completion");
    std::fs::create_dir_all(&cwd)?;
    let mut errors = vec![];
    for (id, model) in chain {
        let def = reg.get(id)?;
        let Some(c) = &def.completion else { continue };
        let model = model.as_deref().unwrap_or(&c.model);
        // Model first: the prompt may itself contain "{model}".
        let argv: Vec<_> = c.command.iter().map(|a| a.replace("{model}", model).replace("{prompt}", &prompt)).collect();
        let opts = RunOptions {
            cwd: Some(&cwd),
            unset_env: &def.launch.unset_env,
            cancel: Some(cancel),
            ..Default::default()
        };
        match run(&argv, Duration::from_secs(c.timeout_secs), opts) {
            Ok(out) => return Ok((id.clone(), fit(before, &clean(&out)))),
            Err(_) if cancel.load(std::sync::atomic::Ordering::Relaxed) => bail!("cancelled"),
            Err(e) => errors.push(format!("{id}: {e:#}")),
        }
    }
    if errors.is_empty() {
        bail!("no agent is set for completion");
    }
    bail!("no agent could complete ({})", errors.join("; "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fences_and_private_files() {
        assert_eq!(clean("```rust\n    a\n```\n"), "    a");
        assert_eq!(clean("    a\n\n"), "    a");
        assert_eq!(fit("fn a() {\n    ", "\n    b\n    c"), "b\n    c");
        assert_eq!(fit("fn a() {\n    ", "b"), "b");
        assert_eq!(fit("let x =", " 1;"), " 1;");
        let dir = tempfile::tempdir().unwrap();
        assert!(is_private(&dir.path().join(".env.local")));
        assert!(!is_private(&dir.path().join("main.rs")));
    }
}
