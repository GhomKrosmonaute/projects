//! What the graph can do to commits, branches, tags and stashes.

use crate::git::{ChangeKind, command, git, output, status};
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Lists of commits go from the newest to the oldest, as in the graph.
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Op {
    /// Creates the branch and switches to it.
    Branch { name: String, at: String },
    RenameBranch { from: String, to: String },
    DeleteBranch { name: String },
    /// `name` starts with the remote's: origin/topic.
    DeleteRemoteBranch { name: String },
    /// Annotated when it has a message.
    Tag { name: String, at: String, message: String },
    PushTag { name: String },
    DeleteTag { name: String },
    CherryPick { commits: Vec<String> },
    Revert { commits: Vec<String> },
    Reset { to: String, mode: ResetMode },
    /// Merges these consecutive commits into one. With a single commit, only changes its message.
    Squash { commits: Vec<String>, message: String },
    Drop { commits: Vec<String> },
    Merge { target: String },
    Rebase { onto: String },
    Stash { message: String },
    StashApply { hash: String },
    /// Applies, then deletes.
    StashPop { hash: String },
    StashDrop { hash: String },
    /// Deletes every uncommitted change, new files included.
    Discard,
    ForcePush,
    Resolve { path: String, with: Side },
    Continue,
    Skip,
    Abort,
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ResetMode {
    Soft,
    Mixed,
    Hard,
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    Current,
    Incoming,
    /// The file as it is on disk.
    Edited,
}

/// What git has started and waits to finish, usually because of conflicts.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Progress {
    Merge,
    Rebase,
    CherryPick,
    Revert,
}

impl Progress {
    fn command(self) -> &'static str {
        match self {
            Progress::Merge => "merge",
            Progress::Rebase => "rebase",
            Progress::CherryPick => "cherry-pick",
            Progress::Revert => "revert",
        }
    }
}

pub fn progress(worktree: &Path) -> Result<Option<Progress>> {
    let dir = PathBuf::from(git(worktree, &["rev-parse", "--absolute-git-dir"])?.trim_end_matches(['\r', '\n']));
    // A rebase picks commits: it also leaves the marks of a cherry-pick.
    let marks = [
        ("rebase-merge", Progress::Rebase),
        ("rebase-apply", Progress::Rebase),
        ("MERGE_HEAD", Progress::Merge),
        ("CHERRY_PICK_HEAD", Progress::CherryPick),
        ("REVERT_HEAD", Progress::Revert),
    ];
    if let Some((_, found)) = marks.into_iter().find(|(name, _)| dir.join(name).exists()) {
        return Ok(Some(found));
    }
    // Between two commits of a series, only the list of what remains is left.
    let todo = std::fs::read_to_string(dir.join("sequencer/todo")).unwrap_or_default();
    Ok(match todo.split_whitespace().next() {
        Some("pick") => Some(Progress::CherryPick),
        Some("revert") => Some(Progress::Revert),
        _ => None,
    })
}

/// Stopping on a conflict is not a failure: `progress` then says what remains to be finished.
pub fn run(worktree: &Path, op: &Op) -> Result<()> {
    let before = progress(worktree)?;
    let during = matches!(
        op,
        Op::Continue | Op::Skip | Op::Abort | Op::Resolve { .. } | Op::PushTag { .. } | Op::DeleteTag { .. } | Op::Tag { .. }
    );
    if let (Some(p), false) = (before, during) {
        bail!("a {} is in progress: finish it or abort it first", p.command());
    }
    let done = apply(worktree, op, before);
    let may_stop = match op {
        Op::CherryPick { .. } | Op::Revert { .. } | Op::Merge { .. } | Op::Rebase { .. } | Op::Drop { .. } => true,
        // Otherwise, git explains why it does not go further.
        Op::Continue | Op::Skip => conflicts(worktree)?,
        _ => false,
    };
    if done.is_err() && may_stop && progress(worktree)?.is_some() {
        return Ok(());
    }
    done
}

fn conflicts(worktree: &Path) -> Result<bool> {
    Ok(status(worktree)?.changes.iter().any(|c| c.kind == ChangeKind::Conflict))
}

fn apply(worktree: &Path, op: &Op, before: Option<Progress>) -> Result<()> {
    let run = |args: &[&str]| git(worktree, args).map(drop);
    match op {
        Op::Branch { name, at } => run(&["switch", "--quiet", "--no-track", "-c", plain(name)?, plain(at)?]),
        Op::RenameBranch { from, to } => run(&["branch", "-m", plain(from)?, plain(to)?]),
        Op::DeleteBranch { name } => run(&["branch", "--quiet", "-D", plain(name)?]),
        Op::DeleteRemoteBranch { name } => {
            let remotes = git(worktree, &["remote"])?;
            let (remote, branch) = remotes
                .lines()
                .find_map(|r| Some((r, name.strip_prefix(r)?.strip_prefix('/')?)))
                .context("unknown remote")?;
            run(&["push", "--quiet", remote, "--delete", &format!("refs/heads/{branch}")])
        }
        Op::Tag { name, at, message } if message.trim().is_empty() => run(&["tag", "--no-sign", plain(name)?, plain(at)?]),
        Op::Tag { name, at, message } => run(&["tag", "-a", "-m", message, plain(name)?, plain(at)?]),
        Op::PushTag { name } => run(&["push", "--quiet", &remote(worktree)?, &format!("refs/tags/{name}")]),
        Op::DeleteTag { name } => run(&["tag", "-d", plain(name)?]),
        // `-m 1`: a merge counts for what it brought to its branch. No effect on the other commits.
        Op::CherryPick { commits } => {
            run(&[&["cherry-pick", "-m", "1"], &hashes(commits)?.into_iter().rev().collect::<Vec<_>>()[..]].concat())
        }
        Op::Revert { commits } => run(&[&["revert", "--no-edit", "-m", "1"], &hashes(commits)?[..]].concat()),
        Op::Reset { to, mode } => {
            let mode = match mode {
                ResetMode::Soft => "--soft",
                ResetMode::Mixed => "--mixed",
                ResetMode::Hard => "--hard",
            };
            run(&["reset", "--quiet", mode, plain(to)?])
        }
        Op::Squash { commits, message } => squash(worktree, &hashes(commits)?, message),
        Op::Drop { commits } => drop_commits(worktree, &hashes(commits)?),
        Op::Merge { target } => run(&["merge", "--quiet", "--no-edit", plain(target)?]),
        Op::Rebase { onto } => run(&["rebase", "--quiet", plain(onto)?]),
        Op::Stash { message } => {
            let mut args = vec!["stash", "push", "--quiet", "--include-untracked"];
            if !message.trim().is_empty() {
                args.extend(["-m", message]);
            }
            run(&args)
        }
        Op::StashApply { hash } => run(&["stash", "apply", "--quiet", hashes(std::slice::from_ref(hash))?[0]]),
        Op::StashPop { hash } => run(&["stash", "pop", "--quiet", &stash(worktree, hash)?]),
        Op::StashDrop { hash } => run(&["stash", "drop", "--quiet", &stash(worktree, hash)?]),
        Op::Discard => {
            run(&["reset", "--quiet", "--hard"])?;
            // From a subfolder, clean would only see what it contains.
            let root = git(worktree, &["rev-parse", "--show-toplevel"])?;
            git(Path::new(root.trim_end_matches(['\r', '\n'])), &["clean", "--quiet", "-fd"]).map(drop)
        }
        // Refused when the remote has commits that were never seen here.
        Op::ForcePush => run(&["push", "--quiet", "--force-with-lease", "--force-if-includes"]),
        Op::Resolve { path, with } => resolve(worktree, path, *with),
        Op::Continue | Op::Skip | Op::Abort => {
            let current = before.context("nothing is in progress")?;
            match (op, current) {
                (Op::Abort, _) => run(&[current.command(), "--abort"]),
                (Op::Skip, Progress::Merge) => bail!("a merge has nothing to skip"),
                (Op::Skip, _) => run(&[current.command(), "--skip"]),
                _ => run(&[current.command(), "--continue"]),
            }
        }
    }
}

/// Git would read a leading dash as an option.
fn plain(name: &str) -> Result<&str> {
    if name.is_empty() || name.starts_with('-') {
        bail!("invalid name: {name:?}");
    }
    Ok(name)
}

fn hashes(commits: &[String]) -> Result<Vec<&str>> {
    if commits.is_empty() || commits.iter().any(|c| c.len() < 40 || !c.bytes().all(|b| b.is_ascii_hexdigit())) {
        bail!("invalid commit");
    }
    Ok(commits.iter().map(String::as_str).collect())
}

pub(crate) fn remote(worktree: &Path) -> Result<String> {
    let remotes = git(worktree, &["remote"])?;
    Ok(remotes.lines().find(|r| *r == "origin").or(remotes.lines().next()).context("no remote")?.to_owned())
}

/// Positions change each time a stash is added or deleted: only the hash is sure.
fn stash(worktree: &Path, hash: &str) -> Result<String> {
    let list = git(worktree, &["stash", "list", "--format=%H"])?;
    let position = list.lines().position(|h| h == hash).context("this stash no longer exists")?;
    Ok(format!("stash@{{{position}}}"))
}

/// The parents of each commit, in the given order.
fn parents(worktree: &Path, commits: &[&str]) -> Result<Vec<Vec<String>>> {
    let out = git(worktree, &[&["rev-list", "--no-walk=unsorted", "--parents"], commits].concat())?;
    Ok(out.lines().map(|l| l.split_whitespace().skip(1).map(str::to_owned).collect()).collect())
}

/// Commits after `from` up to HEAD, newest first. Rewriting them would flatten a merge.
fn after(worktree: &Path, from: &str) -> Result<Vec<String>> {
    if git(worktree, &["merge-base", "--is-ancestor", from, "HEAD"]).is_err() {
        bail!("this commit is not on the current branch");
    }
    let range = format!("{from}..HEAD");
    if !git(worktree, &["rev-list", "--max-count=1", "--min-parents=2", &range])?.is_empty() {
        bail!("a merge commit follows: these commits cannot be rewritten");
    }
    Ok(git(worktree, &["rev-list", "--topo-order", &range])?.lines().map(str::to_owned).collect())
}

fn squash(worktree: &Path, commits: &[&str], message: &str) -> Result<()> {
    if message.trim().is_empty() {
        bail!("the message is empty");
    }
    let parents = parents(worktree, commits)?;
    if parents.windows(2).zip(&commits[1..]).any(|(p, next)| p[0] != [*next]) {
        bail!("these commits do not follow one another");
    }
    let (newest, oldest) = (commits[0], commits[commits.len() - 1]);
    let following = after(worktree, newest)?;
    // The result has the content of the newest and the author of the oldest.
    let author = git(worktree, &["show", "--no-patch", "--no-show-signature", "--date=raw", "--format=%an%x1f%ae%x1f%ad", oldest])?;
    let author: Vec<&str> = author.trim_end().split('\x1f').collect();
    let [name, email, date] = author[..] else { bail!("unexpected git output") };
    let tree = format!("{newest}^{{tree}}");
    let mut args = vec!["commit-tree", &tree, "-m", message.trim()];
    if git(worktree, &["config", "--type=bool", "--get", "commit.gpgsign"]).is_ok_and(|v| v.trim() == "true") {
        args.push("-S");
    }
    args.extend(parents[parents.len() - 1].iter().flat_map(|p| ["-p", p]));
    let mut cmd = command(worktree, &args);
    cmd.env("GIT_AUTHOR_NAME", name).env("GIT_AUTHOR_EMAIL", email).env("GIT_AUTHOR_DATE", format!("@{date}"));
    let new = output(cmd, &[0])?;
    if following.is_empty() {
        // Same content: what is not committed yet stays as it is.
        return git(worktree, &["reset", "--quiet", "--soft", new.trim()]).map(drop);
    }
    git(worktree, &["rebase", "--quiet", "--onto", new.trim(), newest]).map(drop)
}

fn drop_commits(worktree: &Path, commits: &[&str]) -> Result<()> {
    let oldest = commits[commits.len() - 1];
    let parents = parents(worktree, &[oldest])?;
    let [base] = &parents[0][..] else { bail!("the first commit and merges cannot be dropped") };
    let following = after(worktree, base)?;
    if let Some(stranger) = commits.iter().find(|c| !following.iter().any(|f| f == *c)) {
        bail!("{} is not on the current branch", &stranger[..10]);
    }
    let mut todo: String =
        following.iter().rev().filter(|f| !commits.contains(&f.as_str())).map(|f| format!("pick {f}\n")).collect();
    if todo.is_empty() {
        todo.push_str("noop\n");
    }
    // Git asks an editor for the list of commits to keep: this one copies ours.
    let file = git(worktree, &["rev-parse", "--git-path", "ghom-todo"])?;
    let file = worktree.join(file.trim_end_matches(['\r', '\n']));
    std::fs::write(&file, todo)?;
    let quoted = file.to_string_lossy().replace('\\', "/").replace('\'', "'\\''");
    let mut cmd = command(worktree, &["rebase", "--quiet", "--interactive", "--no-autosquash", base]);
    cmd.env("GIT_SEQUENCE_EDITOR", format!("cp '{quoted}'"));
    let done = output(cmd, &[0]);
    let _ = std::fs::remove_file(&file);
    done.map(drop)
}

fn resolve(worktree: &Path, path: &str, with: Side) -> Result<()> {
    let run = |args: &[&str]| git(worktree, &[&["--literal-pathspecs"], args, &["--", path]].concat()).map(drop);
    // Status gives paths from the root of the worktree, and so does this list.
    let stages = git(worktree, &["--literal-pathspecs", "ls-files", "-u", "-z", "--", path])?;
    let has = |stage: &str| stages.split('\0').filter_map(|l| l.split_once('\t')).any(|(l, _)| l.ends_with(stage));
    if stages.is_empty() {
        bail!("this file has no conflict");
    }
    let (stage, flag) = match with {
        Side::Current => (" 2", "--ours"),
        Side::Incoming => (" 3", "--theirs"),
        Side::Edited => {
            let content = std::fs::read(worktree.join(path)).unwrap_or_default();
            let marked = |mark: &[u8]| content.split(|b| *b == b'\n').any(|l| l.starts_with(mark));
            if marked(b"<<<<<<< ") && marked(b">>>>>>> ") {
                bail!("{path} still contains conflict markers");
            }
            return run(&["add", "-A"]);
        }
    };
    // That side deleted the file.
    if !has(stage) {
        return run(&["rm", "--quiet", "--force"]);
    }
    run(&["checkout", "--quiet", flag])?;
    run(&["add"])
}

/// Whether a remote branch already has this commit: others may have built on it.
pub fn published(repo: &Path, hash: &str) -> Result<bool> {
    let args = ["for-each-ref", "--count=1", "--format=%(refname)", "--contains", plain(hash)?, "refs/remotes"];
    Ok(!git(repo, &args)?.is_empty())
}

/// What changed from one commit to another.
pub fn compare(repo: &Path, from: &str, to: &str) -> Result<String> {
    let args = [&["diff"], &crate::git::DIFF[..], &[plain(from)?, plain(to)?, "--"]].concat();
    Ok(crate::git::clip(git(repo, &args)?))
}
