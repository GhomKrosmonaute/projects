use anyhow::{Context, Result, bail};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Runs git and returns its output. Never waits for a password on a terminal nobody sees.
pub fn git(cwd: &Path, args: &[&str]) -> Result<String> {
    git_ok(cwd, args, &[0])
}

/// `git diff --no-index` exits with 1 when it finds differences, hence the accepted codes.
pub(crate) fn git_ok(cwd: &Path, args: &[&str], codes: &[i32]) -> Result<String> {
    output(command(cwd, args), codes)
}

pub(crate) fn command(cwd: &Path, args: &[&str]) -> Command {
    let mut cmd = Command::new("git");
    cmd.arg("-C").arg(cwd).args(args).env("GIT_TERMINAL_PROMPT", "0").stdin(Stdio::null());
    // The interface polls: reading must not take a lock an agent's own git command would trip over.
    cmd.env("GIT_OPTIONAL_LOCKS", "0");
    // Nobody would see an editor either: git keeps the message it prepared.
    cmd.env("GIT_EDITOR", "true");
    if matches!(args.first(), Some(&("clone" | "fetch" | "pull" | "push"))) {
        crate::github::lend_token(&mut cmd);
    }
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut cmd, 0x0800_0000); // no console window
    cmd
}

pub(crate) fn output(mut cmd: Command, codes: &[i32]) -> Result<String> {
    let out = cmd.output().context("cannot run git")?;
    if !out.status.code().is_some_and(|c| codes.contains(&c)) {
        // Conflicts are announced on the standard output.
        let text = if out.stderr.trim_ascii().is_empty() { &out.stdout } else { &out.stderr };
        bail!("{}", String::from_utf8_lossy(text).trim());
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Worktree {
    pub path: PathBuf,
    /// None when HEAD is detached.
    pub branch: Option<String>,
    pub head: String,
    /// Its directory has disappeared.
    pub missing: bool,
}

/// The main worktree always comes first.
pub fn worktrees(repo: &Path) -> Result<Vec<Worktree>> {
    Ok(parse_worktrees(&git(repo, &["worktree", "list", "--porcelain", "-z"])?))
}

fn parse_worktrees(out: &str) -> Vec<Worktree> {
    let parse = |block: &str| {
        let get = |key: &str| block.split('\0').find_map(|l| l.strip_prefix(key));
        Some(Worktree {
            // Collecting the components gives Windows its own separators back.
            path: Path::new(get("worktree ")?).components().collect(),
            branch: get("branch ").map(|b| b.trim_start_matches("refs/heads/").to_owned()),
            head: get("HEAD ").unwrap_or_default().to_owned(),
            missing: get("prunable").is_some(),
        })
    };
    out.split("\0\0").filter_map(|b| parse(b.trim_start_matches('\0'))).collect()
}

/// Adds a worktree on `branch`, created from `base` if it does not exist.
pub fn add_worktree(repo: &Path, path: &Path, branch: &str, base: &str) -> Result<()> {
    git(repo, &["check-ref-format", "--branch", branch]).with_context(|| format!("invalid branch name: {branch}"))?;
    let path = path.to_str().context("path is not UTF-8")?;
    if local_branch(repo, branch) {
        git(repo, &["worktree", "add", "--", path, branch])?;
    } else {
        // A new branch follows the remote one only when they share a name: pushing it must not target main.
        let same = base.split_once('/').is_some_and(|(_, name)| name == branch) && remote_branch(repo, base);
        let track = if same { "--track" } else { "--no-track" };
        git(repo, &["worktree", "add", track, "-b", branch, "--", path, base])?;
    }
    Ok(())
}

fn exists(repo: &Path, reference: &str) -> bool {
    git(repo, &["show-ref", "--verify", "--quiet", reference]).is_ok()
}

fn local_branch(repo: &Path, name: &str) -> bool {
    exists(repo, &format!("refs/heads/{name}"))
}

fn remote_branch(repo: &Path, name: &str) -> bool {
    exists(repo, &format!("refs/remotes/{name}"))
}

/// What deleting a worktree would lose or leave unpublished.
#[derive(Debug, PartialEq, Serialize)]
pub struct Removal {
    pub changes: usize,
    pub unpushed: usize,
    /// Ignored files, such as .env, that git deletes without a word.
    pub ignored: Vec<String>,
}

pub fn removal(worktree: &Path) -> Result<Removal> {
    let ignored = git(worktree, &["status", "--porcelain", "-z", "--ignored", "--untracked-files=normal"])?;
    Ok(Removal {
        changes: status(worktree)?.changes.len(),
        unpushed: git(worktree, &["rev-list", "--count", "HEAD", "--not", "--remotes"])?.trim().parse()?,
        ignored: ignored.split('\0').filter_map(|l| l.strip_prefix("!! ")).map(str::to_owned).collect(),
    })
}

/// The branch stays.
pub fn remove_worktree(repo: &Path, path: &Path, force: bool) -> Result<()> {
    let mut args = vec!["worktree", "remove"];
    args.extend(force.then_some("--force"));
    args.extend(["--", path.to_str().context("path is not UTF-8")?]);
    git(repo, &args).map(drop)
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ChangeKind {
    Added,
    Modified,
    Deleted,
    Renamed,
    Conflict,
    Untracked,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Change {
    pub path: String,
    pub old_path: Option<String>,
    pub kind: ChangeKind,
    /// The index does not hold the latest content.
    pub unstaged: bool,
}

#[derive(Debug, Default, PartialEq, Serialize)]
pub struct Status {
    pub upstream: Option<String>,
    pub ahead: usize,
    pub behind: usize,
    pub changes: Vec<Change>,
}

pub fn status(worktree: &Path) -> Result<Status> {
    Ok(parse_status(&git(worktree, &["status", "--porcelain=v2", "-z", "--branch", "--untracked-files=all"])?))
}

fn parse_status(out: &str) -> Status {
    let mut status = Status::default();
    let mut fields = out.split('\0');
    while let Some(line) = fields.next() {
        let Some((tag, rest)) = line.split_once(' ') else { continue };
        let mut old_path = None;
        let (codes, path) = match tag {
            "#" => {
                if let Some(name) = rest.strip_prefix("branch.upstream ") {
                    status.upstream = Some(name.to_owned());
                } else if let Some((ahead, behind)) = rest.strip_prefix("branch.ab +").and_then(|r| r.split_once(" -")) {
                    status.ahead = ahead.parse().unwrap_or(0);
                    status.behind = behind.parse().unwrap_or(0);
                }
                continue;
            }
            "1" => (&rest[..2], rest.splitn(8, ' ').nth(7)),
            "2" => {
                old_path = fields.next().map(str::to_owned);
                (&rest[..2], rest.splitn(9, ' ').nth(8))
            }
            "u" => ("UU", rest.splitn(10, ' ').nth(9)),
            "?" => ("??", Some(rest)),
            _ => continue,
        };
        // A trailing slash is another repository inside this one: not ours to commit.
        let Some(path) = path.filter(|p| !p.ends_with('/')) else { continue };
        let kind = match codes {
            "UU" => ChangeKind::Conflict,
            "??" => ChangeKind::Untracked,
            _ if tag == "2" => ChangeKind::Renamed,
            _ if codes.contains('D') => ChangeKind::Deleted,
            _ if codes.starts_with('A') => ChangeKind::Added,
            _ => ChangeKind::Modified,
        };
        // Deleted in the index and present on disk: git lists the file twice.
        if let Some(known) = status.changes.iter_mut().find(|c| c.path == path) {
            (known.kind, known.unstaged) = (ChangeKind::Modified, true);
            continue;
        }
        status.changes.push(Change { path: path.to_owned(), old_path, kind, unstaged: !codes.ends_with('.') });
    }
    status
}

/// Commits the current content of these files, and nothing else.
pub fn commit(worktree: &Path, message: &str, paths: &[String]) -> Result<()> {
    let mut chosen = status(worktree)?.changes;
    chosen.retain(|c| paths.contains(&c.path));
    if chosen.is_empty() || message.trim().is_empty() {
        bail!("nothing to commit");
    }
    let to_add: Vec<&str> = chosen.iter().filter(|c| c.unstaged).map(|c| c.path.as_str()).collect();
    if !to_add.is_empty() {
        git(worktree, &[&["--literal-pathspecs", "add", "-A", "--"], &to_add[..]].concat())?;
    }
    let all: Vec<&str> = chosen.iter().flat_map(|c| [Some(c.path.as_str()), c.old_path.as_deref()]).flatten().collect();
    git(worktree, &[&["--literal-pathspecs", "commit", "--quiet", "-m", message, "--"], &all[..]].concat()).map(drop)
}

pub fn fetch(repo: &Path) -> Result<()> {
    git(repo, &["fetch", "--all", "--quiet"]).map(drop)
}

pub fn pull(worktree: &Path) -> Result<()> {
    git(worktree, &["pull", "--ff-only", "--quiet"]).map(drop)
}

/// The first push of a branch also sets the remote branch it follows.
pub fn push(worktree: &Path) -> Result<()> {
    if status(worktree)?.upstream.is_some() {
        return git(worktree, &["push", "--quiet"]).map(drop);
    }
    git(worktree, &["push", "--quiet", "-u", &crate::history::remote(worktree)?, "HEAD"]).map(drop)
}

/// `target` is a local branch, a remote one or a commit. A remote branch gets its local counterpart.
pub fn checkout(worktree: &Path, target: &str) -> Result<()> {
    let args = if local_branch(worktree, target) {
        vec!["switch", "--quiet", "--end-of-options", target]
    } else if remote_branch(worktree, target) {
        let local = target.split_once('/').map_or(target, |(_, name)| name);
        if local_branch(worktree, local) {
            vec!["switch", "--quiet", "--end-of-options", local]
        } else {
            vec!["switch", "--quiet", "--track", "--end-of-options", target]
        }
    } else {
        vec!["switch", "--quiet", "--detach", "--end-of-options", target]
    };
    git(worktree, &args).map(drop)
}

pub(crate) const DIFF: [&str; 5] = ["--no-color", "--no-ext-diff", "--find-renames", "--src-prefix=a/", "--dst-prefix=b/"];

/// Changes of one file since the last commit, staged or not.
pub fn diff(worktree: &Path, change_path: &str) -> Result<String> {
    let changes = status(worktree)?.changes;
    let Some(change) = changes.iter().find(|c| c.path == change_path) else { return Ok(String::new()) };
    if change.kind == ChangeKind::Untracked {
        let args = [&["diff", "--no-index"], &DIFF[..], &["--", "/dev/null", change_path]].concat();
        return Ok(clip(git_ok(worktree, &args, &[0, 1])?));
    }
    // Before the first commit, compare with an empty tree.
    let base = match git(worktree, &["rev-parse", "--verify", "--quiet", "HEAD"]) {
        Ok(head) => head,
        Err(_) => git(worktree, &["hash-object", "-t", "tree", "--stdin"])?,
    };
    let mut args = [&["--literal-pathspecs", "diff"], &DIFF[..], &[base.trim(), "--", change_path]].concat();
    args.extend(change.old_path.as_deref());
    Ok(clip(git(worktree, &args)?))
}

/// Generated files can weigh hundreds of megabytes: the interface only needs the start.
pub(crate) fn clip(mut text: String) -> String {
    text.truncate(text.floor_char_boundary(2_000_000));
    text
}

#[derive(Debug, Serialize)]
pub struct CommitDetail {
    pub hash: String,
    pub author: String,
    pub email: String,
    pub time: i64,
    pub message: String,
    pub patch: String,
}

pub fn commit_detail(repo: &Path, hash: &str) -> Result<CommitDetail> {
    let format = "--format=%H%x1f%an%x1f%ae%x1f%at%x1f%B";
    let head = git(repo, &["show", "--no-patch", "--no-show-signature", format, "--end-of-options", hash])?;
    let mut fields = head.splitn(5, '\x1f').map(str::to_owned);
    let mut next = || fields.next().context("unexpected git output");
    // A merge shows what it brought to the branch it was made on.
    let show = ["show", "--format=", "--no-show-signature", "-m", "--first-parent"];
    let patch = git(repo, &[&show[..], &DIFF[..], &["--end-of-options", hash]].concat())?;
    Ok(CommitDetail {
        hash: next()?,
        author: next()?,
        email: next()?,
        time: next()?.parse()?,
        message: next()?.trim().to_owned(),
        patch: clip(patch),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_lines() {
        let out = "# branch.oid 12\0# branch.head x\0# branch.upstream origin/x\0# branch.ab +2 -1\0\
            1 .M N... 100644 100644 100644 a a sp ace\0\
            2 R. N... 100644 100644 100644 a a R100 new\0old\0\
            1 D. N... 100644 000000 000000 a a back\0? back\0? sub/\0u UU N... 1 2 3 4 a b c clash\0";
        let s = parse_status(out);
        assert_eq!((s.upstream.as_deref(), s.ahead, s.behind), (Some("origin/x"), 2, 1));
        let got: Vec<_> = s.changes.iter().map(|c| (c.path.as_str(), c.kind, c.unstaged)).collect();
        use ChangeKind::*;
        let want =
            [("sp ace", Modified, true), ("new", Renamed, false), ("back", Modified, true), ("clash", Conflict, true)];
        assert_eq!(got, want);
        assert_eq!(s.changes[1].old_path.as_deref(), Some("old"));
    }

    #[test]
    fn worktree_list() {
        let out = "worktree /a b\0HEAD 12\0branch refs/heads/feat/x\0\0worktree /c\0HEAD 34\0detached\0prunable gone\0\0";
        let list = parse_worktrees(out);
        assert_eq!(list.len(), 2);
        assert_eq!((list[0].path.as_path(), list[0].branch.as_deref()), (Path::new("/a b"), Some("feat/x")));
        assert!(list[1].branch.is_none() && list[1].missing);
    }
}
