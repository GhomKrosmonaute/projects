//! Git actions on real repositories.

use ghom_core::git::{self, ChangeKind, git};
use ghom_core::graph::graph;
use std::fs;
use std::path::{Path, PathBuf};

fn identity(repo: &Path) {
    for (key, value) in [("user.name", "T"), ("user.email", "t@example.invalid"), ("commit.gpgsign", "false")] {
        git(repo, &["config", key, value]).unwrap();
    }
}

/// A clone with one pushed commit, and its bare remote.
fn setup(dir: &Path) -> (PathBuf, PathBuf) {
    let (remote, repo) = (dir.join("remote.git"), dir.join("repo"));
    git(dir, &["init", "-q", "--bare", "-b", "main", "remote.git"]).unwrap();
    git(dir, &["init", "-q", "-b", "main", "repo"]).unwrap();
    identity(&repo);
    git(&repo, &["remote", "add", "origin", remote.to_str().unwrap()]).unwrap();
    assert!(graph(&repo, 10, None).unwrap().is_empty());
    fs::write(repo.join("a"), "one\ntwo\nthree\n").unwrap();
    fs::write(repo.join("gone"), "x\n").unwrap();
    git(&repo, &["add", "a"]).unwrap();
    assert!(git::diff(&repo, "a").unwrap().contains("+one"));
    git::commit(&repo, "first", &["a".into(), "gone".into()]).unwrap();
    git::push(&repo).unwrap();
    (repo, remote)
}

/// Glob characters that must be taken literally. Windows forbids `*` in a file name.
const ODD: &str = if cfg!(windows) { "new [1]" } else { "new [1]*" };

#[test]
fn commit_only_the_chosen_files() {
    let dir = tempfile::tempdir().unwrap();
    let (repo, _) = setup(dir.path());
    git(&repo, &["mv", "a", "b"]).unwrap();
    git(&repo, &["rm", "-q", "gone"]).unwrap();
    fs::write(repo.join(ODD), "n\n").unwrap();
    fs::write(repo.join("other"), "o\n").unwrap();
    git(&repo, &["add", "other"]).unwrap();
    assert!(git::diff(&repo, ODD).unwrap().contains("+n"));
    assert!(git::diff(&repo, "b").unwrap().contains("rename from a"));

    git::commit(&repo, "-second", &["b".into(), "gone".into(), ODD.into()]).unwrap();
    let left = git::status(&repo).unwrap();
    assert_eq!(left.changes.iter().map(|c| (c.path.as_str(), c.kind)).collect::<Vec<_>>(), [("other", ChangeKind::Added)]);
    assert_eq!((left.ahead, left.behind), (1, 0));
    let detail = git::commit_detail(&repo, "HEAD").unwrap();
    assert_eq!(detail.message, "-second");
    assert!(detail.patch.contains("rename to b") && detail.patch.contains("+n"));
}

#[test]
fn worktree_life() {
    let dir = tempfile::tempdir().unwrap();
    let (repo, _) = setup(dir.path());
    let path = dir.path().join("repo.worktrees/feat/x");
    git::add_worktree(&repo, &path, "feat/x", "origin/main").unwrap();
    assert!(git::add_worktree(&repo, &path, "bad..name", "main").is_err());
    let list = git::worktrees(&repo).unwrap();
    assert_eq!(list[1].branch.as_deref(), Some("feat/x"));
    assert_eq!(git::status(&path).unwrap().upstream, None);

    fs::write(path.join(".gitignore"), ".env\n").unwrap();
    fs::write(path.join(".env"), "secret\n").unwrap();
    git::commit(&path, "ignore", &[".gitignore".into()]).unwrap();
    fs::write(path.join("draft"), "").unwrap();
    let risk = git::removal(&path).unwrap();
    assert_eq!((risk.changes, risk.unpushed, risk.ignored), (1, 1, vec![".env".to_owned()]));

    let commits = graph(&repo, 10, None).unwrap();
    assert_eq!(commits.len(), 2);
    assert_eq!(commits[0].refs[0].name, "feat/x");

    assert!(git::remove_worktree(&repo, &path, false).is_err());
    git::remove_worktree(&repo, &path, true).unwrap();
    assert!(!path.exists());
    // The branch survives and can get a worktree again.
    git::add_worktree(&repo, &path, "feat/x", "main").unwrap();
    assert!(path.join(".gitignore").exists());
}

#[test]
fn exchange_with_the_remote() {
    let dir = tempfile::tempdir().unwrap();
    let (repo, remote) = setup(dir.path());
    git(dir.path(), &["clone", "-q", remote.to_str().unwrap(), "peer"]).unwrap();
    let peer = dir.path().join("peer");
    identity(&peer);
    git(&peer, &["switch", "-q", "-c", "topic"]).unwrap();
    fs::write(peer.join("t"), "t\n").unwrap();
    git::commit(&peer, "topic", &["t".into()]).unwrap();
    git::push(&peer).unwrap();
    git::checkout(&peer, "main").unwrap();
    fs::write(peer.join("m"), "m\n").unwrap();
    git::commit(&peer, "main", &["m".into()]).unwrap();
    git::push(&peer).unwrap();

    git::fetch(&repo).unwrap();
    assert_eq!(git::status(&repo).unwrap().behind, 1);
    git::pull(&repo).unwrap();
    assert!(repo.join("m").exists());
    git::checkout(&repo, "origin/topic").unwrap();
    let status = git::status(&repo).unwrap();
    assert_eq!(status.upstream.as_deref(), Some("origin/topic"));
    let head = git(&repo, &["rev-parse", "main"]).unwrap();
    git::checkout(&repo, head.trim()).unwrap();
    assert_eq!(git::worktrees(&repo).unwrap()[0].branch, None);

    // Diverged branches: pull refuses instead of merging.
    git::checkout(&repo, "main").unwrap();
    git(&repo, &["reset", "-q", "--hard", "HEAD~1"]).unwrap();
    fs::write(repo.join("z"), "z\n").unwrap();
    git::commit(&repo, "diverge", &["z".into()]).unwrap();
    assert!(git::pull(&repo).is_err());
}
