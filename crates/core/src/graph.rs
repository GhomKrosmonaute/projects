//! Commit list with the lanes that link commits, ready to draw row by row.

use crate::git::{git, worktrees};
use anyhow::Result;
use serde::Serialize;
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RefKind {
    Branch,
    Remote,
    Tag,
    Stash,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Ref {
    pub name: String,
    pub kind: RefKind,
}

#[derive(Debug, Default, Serialize)]
pub struct Commit {
    /// Empty for the changes that are not committed yet.
    pub hash: String,
    pub parents: Vec<String>,
    pub author: String,
    pub time: i64,
    pub subject: String,
    pub refs: Vec<Ref>,
    pub lane: usize,
    /// Lanes coming from above that end on this commit.
    pub up: Vec<usize>,
    /// Lanes that leave this commit towards its parents.
    pub down: Vec<usize>,
    /// Lanes that pass by.
    pub through: Vec<usize>,
}

/// The most recent commits of every branch, tag, remote, worktree and stash.
/// With `pending`, a commit that does not exist yet comes first, on top of that one: the changes in progress.
pub fn graph(repo: &Path, limit: usize, pending: Option<&str>) -> Result<Vec<Commit>> {
    let real = |h: &str| h.contains(|c| c != '0');
    let heads: Vec<String> = worktrees(repo)?.into_iter().map(|w| w.head).collect();
    let stashes = git(repo, &["stash", "list", "--format=%H %P"])?;
    let stashes: Vec<Vec<&str>> = stashes.lines().map(|l| l.split(' ').collect()).collect();
    let limit = format!("--max-count={limit}");
    let mut args = vec!["log", "-z", "--date-order", "--decorate=full", "--no-show-signature", "--no-color", &limit];
    args.extend(["--format=%H%x1f%P%x1f%an%x1f%at%x1f%D%x1f%s", "--branches", "--tags", "--remotes"]);
    // Before the first commit, the head is all zeros.
    args.extend(heads.iter().map(String::as_str).filter(|h| real(h)));
    args.extend(stashes.iter().map(|s| s[0]));
    args.push("--");
    let mut commits: Vec<Commit> = git(repo, &args)?.split('\0').filter_map(parse).collect();
    // A stash keeps the index and the new files in extra parents, which mean nothing to a reader.
    commits.retain(|c| !stashes.iter().any(|s| s.iter().skip(2).any(|h| *h == c.hash)));
    for (i, stash) in stashes.iter().enumerate() {
        if let Some(c) = commits.iter_mut().find(|c| c.hash == stash[0]) {
            c.parents.truncate(1);
            c.refs.push(Ref { name: format!("stash@{{{i}}}"), kind: RefKind::Stash });
        }
    }
    if let Some(head) = pending {
        let parents = if real(head) { vec![head.to_owned()] } else { vec![] };
        commits.insert(0, Commit { parents, ..Commit::default() });
    }
    layout(&mut commits);
    Ok(commits)
}

fn parse(line: &str) -> Option<Commit> {
    let mut fields = line.splitn(6, '\x1f');
    let mut next = || fields.next();
    Some(Commit {
        hash: next().filter(|h| !h.is_empty())?.to_owned(),
        parents: next()?.split_whitespace().map(str::to_owned).collect(),
        author: next()?.to_owned(),
        time: next()?.parse().ok()?,
        refs: next()?.split(", ").filter_map(parse_ref).collect(),
        subject: next()?.to_owned(),
        ..Commit::default()
    })
}

fn parse_ref(text: &str) -> Option<Ref> {
    let text = text.strip_prefix("HEAD -> ").or(text.strip_prefix("tag: ")).unwrap_or(text);
    let kinds = [("refs/heads/", RefKind::Branch), ("refs/remotes/", RefKind::Remote), ("refs/tags/", RefKind::Tag)];
    let (name, kind) = kinds.into_iter().find_map(|(prefix, kind)| Some((text.strip_prefix(prefix)?, kind)))?;
    // origin/HEAD only repeats the default branch.
    (kind != RefKind::Remote || !name.ends_with("/HEAD")).then(|| Ref { name: name.to_owned(), kind })
}

fn layout(commits: &mut [Commit]) {
    // Each lane waits for the commit its line leads to.
    let mut lanes: Vec<Option<String>> = vec![];
    let free = |lanes: &mut Vec<Option<String>>| {
        lanes.iter().position(Option::is_none).unwrap_or_else(|| {
            lanes.push(None);
            lanes.len() - 1
        })
    };
    for c in commits {
        for (i, lane) in lanes.iter_mut().enumerate() {
            match lane {
                Some(hash) if *hash == c.hash => {
                    c.up.push(i);
                    *lane = None;
                }
                Some(_) => c.through.push(i),
                None => {}
            }
        }
        c.lane = c.up.first().copied().unwrap_or_else(|| free(&mut lanes));
        for (i, parent) in c.parents.iter().enumerate() {
            let waiting = lanes.iter().position(|l| l.as_ref() == Some(parent));
            let lane = match waiting {
                // The first parent keeps the commit's own lane, which joins the other one further down.
                Some(lane) if i > 0 => lane,
                _ if i == 0 => c.lane,
                _ => free(&mut lanes),
            };
            lanes[lane] = Some(parent.clone());
            c.down.push(lane);
        }
        while lanes.last().is_some_and(Option::is_none) {
            lanes.pop();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lanes_of_a_merge() {
        let commit = |h: &str, p: &[&str]| Commit {
            hash: h.into(),
            parents: p.iter().map(|p| p.to_string()).collect(),
            ..Commit::default()
        };
        let mut list = [commit("m", &["a", "b"]), commit("b", &["r"]), commit("a", &["r"]), commit("r", &[])];
        layout(&mut list);
        let got: Vec<_> = list.iter().map(|c| (c.lane, c.up.clone(), c.down.clone(), c.through.clone())).collect();
        let want = [
            (0, vec![], vec![0, 1], vec![]),
            (1, vec![1], vec![1], vec![0]),
            (0, vec![0], vec![0], vec![1]),
            (0, vec![0, 1], vec![], vec![]),
        ];
        assert_eq!(got, want);
    }

    #[test]
    fn refs() {
        let c = parse("1\x1f\x1fA\x1f5\x1fHEAD -> refs/heads/a/b, tag: refs/tags/v1, refs/remotes/origin/HEAD\x1fs").unwrap();
        assert_eq!(c.refs.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), ["a/b", "v1"]);
    }
}
