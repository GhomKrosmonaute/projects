use crate::git;
use anyhow::{Context, Result};
use serde::Serialize;
use std::path::{Path, PathBuf};

const MAX_DEPTH: usize = 3;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Project {
    pub path: PathBuf,
    pub name: String,
    /// `host/owner/repo`, the same for every way of writing the remote's URL.
    pub remote: Option<String>,
    pub branch: Option<String>,
}

impl Project {
    pub fn read(path: &Path) -> Self {
        let head = std::fs::read_to_string(path.join(".git/HEAD")).unwrap_or_default();
        Self {
            name: path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned(),
            remote: git::git(path, &["remote", "get-url", "origin"]).ok().and_then(|u| remote_key(&u)),
            branch: head.trim().strip_prefix("ref: refs/heads/").map(str::to_owned),
            path: path.to_owned(),
        }
    }

    /// Any directory of a repository, or of one of its worktrees, leads to the same project.
    pub fn locate(path: &Path) -> Result<Self> {
        let main = git::worktrees(path)?.into_iter().next().context("not a git repository")?;
        let path = dunce::canonicalize(&main.path).with_context(|| format!("{} not found", main.path.display()))?;
        Ok(Self::read(&path))
    }
}

pub fn read_all(paths: &[PathBuf]) -> Vec<Project> {
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).min(8);
    let size = paths.len().div_ceil(threads).max(1);
    std::thread::scope(|s| {
        let read = |chunk: &'_ [PathBuf]| chunk.iter().map(|p| Project::read(p)).collect::<Vec<_>>();
        let handles: Vec<_> = paths.chunks(size).map(|c| s.spawn(move || read(c))).collect();
        handles.into_iter().flat_map(|h| h.join().unwrap_or_default()).collect()
    })
}

/// Repositories below the workspace directories, sorted by name.
pub fn scan(workspaces: &[PathBuf]) -> Vec<PathBuf> {
    let mut found = vec![];
    for dir in workspaces {
        if let Ok(dir) = dunce::canonicalize(dir) {
            walk(&dir, MAX_DEPTH, &mut found);
        }
    }
    found.sort_by_key(|p| p.file_name().map(|n| n.to_string_lossy().to_lowercase()));
    let mut seen = std::collections::HashSet::new();
    found.retain(|p| seen.insert(p.clone()));
    found
}

fn walk(dir: &Path, depth: usize, found: &mut Vec<PathBuf>) {
    // A `.git` file is a worktree or a submodule: it belongs to another project.
    let git = dir.join(".git");
    if git.is_dir() {
        found.push(dir.to_owned());
    }
    if git.exists() || depth == 0 {
        return;
    }
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        let skip = name.starts_with('.') || name.ends_with(".worktrees") || name == "node_modules" || name == "target";
        // file_type does not follow links, so there are no loops.
        if !skip && entry.file_type().is_ok_and(|t| t.is_dir()) {
            walk(&entry.path(), depth - 1, found);
        }
    }
}

pub fn remote_key(url: &str) -> Option<String> {
    let url = url.trim();
    let (host, path) = match url.split_once("://") {
        Some(("file", _)) => return None,
        Some((_, rest)) => rest.split_once('/')?,
        None => url.split_once(':').filter(|(host, _)| host.len() > 1 && !host.contains(['/', '\\']))?,
    };
    let host = host.rsplit('@').next()?.split(':').next()?;
    let path = path.trim_matches('/').trim_end_matches(".git");
    (!host.is_empty() && !path.is_empty()).then(|| format!("{host}/{path}").to_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_remote_whatever_the_url() {
        for url in [
            "git@github.com:Me/App.git\n",
            "https://github.com/me/app",
            "https://token@github.com/me/app.git",
            "ssh://git@github.com:22/me/app.git/",
        ] {
            assert_eq!(remote_key(url).as_deref(), Some("github.com/me/app"), "{url}");
        }
        for url in ["/srv/app.git", "C:\\repos\\app", "file:///srv/app", "../app"] {
            assert_eq!(remote_key(url), None, "{url}");
        }
    }

    #[test]
    fn scan_and_locate() {
        let tmp = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(tmp.path()).unwrap();
        for dir in ["b", "group/A", "node_modules/x", "b/nested"] {
            std::fs::create_dir_all(root.join(dir)).unwrap();
            git::git(&root.join(dir), &["init", "-q", "-b", "main"]).unwrap();
        }
        let b = root.join("b");
        let id = ["-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false"];
        git::git(&b, &[&id[..], &["commit", "-q", "--allow-empty", "-m", "x"]].concat()).unwrap();
        git::git(&b, &["worktree", "add", "-q", "../b.worktrees/feat"]).unwrap();
        assert_eq!(scan(&[root.clone(), root.join("b")]), [root.join("group/A"), b.clone()]);
        let project = Project::locate(&root.join("b.worktrees/feat")).unwrap();
        assert_eq!((project.path, project.branch.as_deref()), (b, Some("main")));
        assert!(Project::locate(&root).is_err());
    }
}
