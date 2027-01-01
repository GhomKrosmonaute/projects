//! What the graph does to real repositories.

use ghom_core::git::{self, ChangeKind, git};
use ghom_core::graph::{RefKind, graph};
use ghom_core::history::{Op, Progress, ResetMode, Side, compare, progress, published, run};
use std::fs;
use std::path::{Path, PathBuf};

fn commit(repo: &Path, file: &str, text: &str) -> String {
    fs::write(repo.join(file), text).unwrap();
    git::commit(repo, &format!("{file}: {}", text.trim()), &[file.into()]).unwrap();
    head(repo)
}
fn head(repo: &Path) -> String {
    git(repo, &["rev-parse", "HEAD"]).unwrap().trim().to_owned()
}
fn log(repo: &Path) -> Vec<String> {
    git(repo, &["log", "--format=%s"]).unwrap().lines().map(str::to_owned).collect()
}
fn read(repo: &Path, file: &str) -> String {
    fs::read_to_string(repo.join(file)).unwrap()
}

/// A folder whose name has to be quoted, with the commits a, b and c.
fn setup(dir: &Path) -> (PathBuf, [String; 3]) {
    let repo = dir.join("it's a repo");
    fs::create_dir(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]).unwrap();
    for (k, v) in [
        ("user.name", "T"),
        ("user.email", "t@example.invalid"),
        ("commit.gpgsign", "false"),
        ("core.autocrlf", "false"),
    ] {
        git(&repo, &["config", k, v]).unwrap();
    }
    let commits = ["a", "b", "c"].map(|f| commit(&repo, f, "1\n"));
    (repo, commits)
}

#[test]
fn rewrite_commits() {
    let dir = tempfile::tempdir().unwrap();
    let (repo, [a, b, c]) = setup(dir.path());
    let squash = |commits: &[&String], message: &str| {
        run(&repo, &Op::Squash { commits: commits.iter().map(|c| c.to_string()).collect(), message: message.into() })
    };
    assert!(squash(&[&c, &a], "x").is_err());
    assert!(squash(&[&c], " ").is_err());

    // The last commits: changes in progress do not get in the way.
    fs::write(repo.join("a"), "draft\n").unwrap();
    squash(&[&c, &b], "b and c\n\nbody").unwrap();
    assert_eq!(log(&repo), ["b and c", "a: 1"]);
    assert_eq!(read(&repo, "a"), "draft\n");
    assert_eq!(git::status(&repo).unwrap().changes.len(), 1);
    run(&repo, &Op::Discard).unwrap();

    // The first commit, under another one.
    squash(&[&a], "root").unwrap();
    assert_eq!(log(&repo), ["b and c", "root"]);
    let d = commit(&repo, "d", "1\n");
    let e = commit(&repo, "e", "1\n");
    let f = commit(&repo, "f", "1\n");
    run(&repo, &Op::Drop { commits: vec![f, d] }).unwrap();
    assert_eq!(log(&repo), ["e: 1", "b and c", "root"]);
    assert!(!repo.join("d").exists() && repo.join("e").exists());
    run(&repo, &Op::Drop { commits: vec![head(&repo)] }).unwrap();
    assert_eq!(log(&repo), ["b and c", "root"]);
    assert!(run(&repo, &Op::Drop { commits: vec![e] }).is_err());
    assert_eq!(progress(&repo).unwrap(), None);
}

#[test]
fn pick_revert_and_reset() {
    let dir = tempfile::tempdir().unwrap();
    let (repo, [a, b, c]) = setup(dir.path());
    run(&repo, &Op::Branch { name: "topic".into(), at: a.clone() }).unwrap();
    assert_eq!(log(&repo), ["a: 1"]);
    run(&repo, &Op::CherryPick { commits: vec![c.clone(), b.clone()] }).unwrap();
    assert_eq!(log(&repo), ["c: 1", "b: 1", "a: 1"]);
    let picked = git(&repo, &["rev-list", "--max-count=2", "HEAD"]).unwrap().lines().map(str::to_owned).collect();
    run(&repo, &Op::Revert { commits: picked }).unwrap();
    assert!(!repo.join("b").exists() && !repo.join("c").exists());
    assert!(compare(&repo, &a, &c).unwrap().contains("+++ b/c"));
    run(&repo, &Op::Reset { to: a.clone(), mode: ResetMode::Hard }).unwrap();
    assert_eq!(head(&repo), a);
    run(&repo, &Op::Merge { target: "main".into() }).unwrap();
    run(&repo, &Op::Reset { to: b, mode: ResetMode::Mixed }).unwrap();
    assert_eq!(git::status(&repo).unwrap().changes[0].kind, ChangeKind::Untracked);
    assert!(run(&repo, &Op::Merge { target: "--abort".into() }).is_err());
    assert!(run(&repo, &Op::CherryPick { commits: vec!["--abort".into()] }).is_err());
}

#[test]
fn conflicts_are_finished_or_aborted() {
    let dir = tempfile::tempdir().unwrap();
    let (repo, [a, ..]) = setup(dir.path());
    run(&repo, &Op::Branch { name: "topic".into(), at: a }).unwrap();
    let ours = commit(&repo, "b", "topic\n");
    let merge = Op::Merge { target: "main".into() };
    run(&repo, &merge).unwrap();
    assert_eq!(progress(&repo).unwrap(), Some(Progress::Merge));
    assert!(run(&repo, &merge).unwrap_err().to_string().contains("in progress"));
    assert!(run(&repo, &Op::Resolve { path: "b".into(), with: Side::Edited }).is_err());
    run(&repo, &Op::Abort).unwrap();
    assert_eq!((progress(&repo).unwrap(), head(&repo)), (None, ours));

    run(&repo, &merge).unwrap();
    run(&repo, &Op::Resolve { path: "b".into(), with: Side::Incoming }).unwrap();
    run(&repo, &Op::Continue).unwrap();
    assert_eq!((progress(&repo).unwrap(), read(&repo, "b")), (None, "1\n".into()));

    // One side deletes, the other modifies, in a series of two.
    git(&repo, &["switch", "-q", "-c", "gone", "main"]).unwrap();
    git(&repo, &["rm", "-q", "c"]).unwrap();
    git(&repo, &["commit", "-q", "-m", "no c"]).unwrap();
    git::checkout(&repo, "main").unwrap();
    let change = commit(&repo, "c", "2\n");
    let next = commit(&repo, "z", "1\n");
    git::checkout(&repo, "gone").unwrap();
    run(&repo, &Op::CherryPick { commits: vec![next.clone(), change] }).unwrap();
    assert_eq!(progress(&repo).unwrap(), Some(Progress::CherryPick));
    run(&repo, &Op::Resolve { path: "c".into(), with: Side::Current }).unwrap();
    assert!(!repo.join("c").exists());
    run(&repo, &Op::Skip).unwrap();
    assert_eq!((progress(&repo).unwrap(), log(&repo)[0].as_str()), (None, "z: 1"));

    // A rebase, resolved by hand.
    git(&repo, &["switch", "-q", "-c", "side", "main"]).unwrap();
    git(&repo, &["reset", "-q", "--hard", "HEAD~2"]).unwrap();
    commit(&repo, "c", "side\n");
    run(&repo, &Op::Rebase { onto: "main".into() }).unwrap();
    assert_eq!(progress(&repo).unwrap(), Some(Progress::Rebase));
    fs::write(repo.join("c"), "both\n").unwrap();
    run(&repo, &Op::Resolve { path: "c".into(), with: Side::Edited }).unwrap();
    run(&repo, &Op::Continue).unwrap();
    assert_eq!(progress(&repo).unwrap(), None);
    assert_eq!((read(&repo, "c"), git(&repo, &["rev-parse", "HEAD~1"]).unwrap().trim()), ("both\n".into(), next.as_str()));
}

#[test]
fn pending_changes_and_stashes_in_the_graph() {
    let dir = tempfile::tempdir().unwrap();
    let (repo, [_, b, c]) = setup(dir.path());
    fs::write(repo.join("a"), "draft\n").unwrap();
    fs::write(repo.join("new"), "n\n").unwrap();
    let rows = graph(&repo, 10, Some(&c)).unwrap();
    assert_eq!((rows.len(), rows[0].hash.as_str(), &rows[0].parents[..]), (4, "", &[c.clone()][..]));
    assert_eq!((rows[0].lane, &rows[0].down[..], &rows[1].up[..]), (0, &[0][..], &[0][..]));

    run(&repo, &Op::Stash { message: "later".into() }).unwrap();
    assert!(git::status(&repo).unwrap().changes.is_empty() && !repo.join("new").exists());
    let rows = graph(&repo, 10, None).unwrap();
    assert_eq!(rows.len(), 4);
    let stash = rows.iter().find(|r| r.refs.iter().any(|r| r.kind == RefKind::Stash)).unwrap();
    assert_eq!(stash.parents, [c]);
    run(&repo, &Op::StashApply { hash: stash.hash.clone() }).unwrap();
    assert_eq!(read(&repo, "a"), "draft\n");
    run(&repo, &Op::Discard).unwrap();
    assert!(!repo.join("new").exists());
    run(&repo, &Op::StashPop { hash: stash.hash.clone() }).unwrap();
    assert!(repo.join("new").exists());
    assert!(run(&repo, &Op::StashDrop { hash: stash.hash.clone() }).is_err());
    assert_eq!(graph(&repo, 10, None).unwrap().len(), 3);
    assert!(!published(&repo, &b).unwrap());
}

#[test]
fn branches_tags_and_forced_push() {
    let dir = tempfile::tempdir().unwrap();
    let (repo, [_, b, c]) = setup(dir.path());
    git(dir.path(), &["init", "-q", "--bare", "-b", "main", "remote.git"]).unwrap();
    git(&repo, &["remote", "add", "origin", dir.path().join("remote.git").to_str().unwrap()]).unwrap();
    git::push(&repo).unwrap();
    assert!(published(&repo, &b).unwrap());

    run(&repo, &Op::Squash { commits: vec![c, b], message: "one".into() }).unwrap();
    assert!(git::push(&repo).is_err());
    run(&repo, &Op::ForcePush).unwrap();
    let status = git::status(&repo).unwrap();
    assert_eq!((status.ahead, status.behind), (0, 0));

    let at = head(&repo);
    run(&repo, &Op::Tag { name: "v1".into(), at: at.clone(), message: String::new() }).unwrap();
    run(&repo, &Op::Tag { name: "v2".into(), at: at.clone(), message: "two".into() }).unwrap();
    run(&repo, &Op::PushTag { name: "v2".into() }).unwrap();
    assert!(git(&repo, &["ls-remote", "--tags", "origin"]).unwrap().contains("refs/tags/v2"));
    run(&repo, &Op::DeleteTag { name: "v1".into() }).unwrap();

    run(&repo, &Op::Branch { name: "x/y".into(), at }).unwrap();
    run(&repo, &Op::RenameBranch { from: "x/y".into(), to: "x/z".into() }).unwrap();
    git::push(&repo).unwrap();
    git::checkout(&repo, "main").unwrap();
    run(&repo, &Op::DeleteBranch { name: "x/z".into() }).unwrap();
    run(&repo, &Op::DeleteRemoteBranch { name: "origin/x/z".into() }).unwrap();
    assert!(!git(&repo, &["branch", "-a"]).unwrap().contains("x/z"));
}
