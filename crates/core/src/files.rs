use crate::completion::is_private;
use crate::git::{git, git_ok};
use anyhow::{Context, Result, bail};
use serde::Serialize;
use std::hash::{DefaultHasher, Hasher};
use std::io::{ErrorKind, Write};
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};

const MAX_SIZE: u64 = 2_000_000;
const MAX_FOUND: usize = 100;
const MAX_LINE: usize = 200;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Entry {
    pub name: String,
    pub dir: bool,
    pub ignored: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Content {
    /// Still the version the caller knows.
    Same,
    Missing,
    /// Binary, or too large for the editor.
    Unsupported,
    File { text: String, version: String, private: bool },
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Hit {
    pub path: String,
    pub line: usize,
    pub text: String,
}

#[derive(Debug, Default, PartialEq, Serialize)]
pub struct Found {
    pub files: Vec<String>,
    pub hits: Vec<Hit>,
}

/// Names come from the interface: they must stay inside the worktree.
fn inside(root: &Path, file: &str) -> Result<PathBuf> {
    let file = Path::new(file);
    if !file.components().all(|c| matches!(c, Component::Normal(_))) {
        bail!("invalid path: {}", file.display());
    }
    Ok(root.join(file))
}

fn version(bytes: &[u8]) -> String {
    let mut h = DefaultHasher::new();
    h.write(bytes);
    format!("{:016x}", h.finish())
}

/// Content of each folder, folders first. One that no longer exists is empty.
pub fn list(root: &Path, dirs: &[String]) -> Result<Vec<Vec<Entry>>> {
    let mut all = vec![];
    for dir in dirs {
        let mut entries = vec![];
        for e in std::fs::read_dir(inside(root, dir)?).into_iter().flatten().flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if name != ".git" {
                entries.push(Entry { name, dir: e.path().is_dir(), ignored: false });
            }
        }
        entries.sort_by_cached_key(|e| (!e.dir, e.name.to_lowercase()));
        all.push(entries);
    }
    let path = |dir: &str, e: &Entry| if dir.is_empty() { e.name.clone() } else { format!("{dir}/{}", e.name) };
    let names: Vec<_> = dirs.iter().zip(&all).flat_map(|(d, l)| l.iter().map(move |e| path(d, e))).collect();
    let ignored = ignored(root, &names)?;
    for (dir, entries) in dirs.iter().zip(&mut all) {
        for e in entries {
            e.ignored = ignored.contains(&path(dir, e));
        }
    }
    Ok(all)
}

fn ignored(root: &Path, names: &[String]) -> Result<std::collections::HashSet<String>> {
    let mut cmd = Command::new("git");
    cmd.arg("-C").arg(root).args(["check-ignore", "-z", "--stdin"]);
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut cmd, 0x0800_0000); // no console window
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .context("cannot run git")?;
    let mut stdin = child.stdin.take().unwrap();
    let input = names.iter().map(|n| format!("{n}\0")).collect::<String>();
    // Written aside: git answers while it reads.
    let writer = std::thread::spawn(move || stdin.write_all(input.as_bytes()));
    let out = child.wait_with_output()?;
    let _ = writer.join();
    Ok(String::from_utf8_lossy(&out.stdout).split('\0').map(str::to_owned).collect())
}

pub fn read(root: &Path, file: &str, known: Option<&str>) -> Result<Content> {
    let path = inside(root, file)?;
    match std::fs::metadata(&path) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Content::Missing),
        Ok(m) if !m.is_file() => bail!("{file} is not a file"),
        Ok(m) if m.len() > MAX_SIZE => return Ok(Content::Unsupported),
        _ => {}
    }
    let bytes = std::fs::read(&path).with_context(|| format!("cannot read {file}"))?;
    let version = version(&bytes);
    if known == Some(&version) {
        return Ok(Content::Same);
    }
    let Some(text) = String::from_utf8(bytes).ok().filter(|t| !t.contains('\0')) else {
        return Ok(Content::Unsupported);
    };
    Ok(Content::File { text, version, private: is_private(&path) })
}

/// Writes only over the `known` version (None: the file must not exist).
/// Returns the new version, or None when the file on disk is another one.
pub fn write(root: &Path, file: &str, text: &str, known: Option<&str>) -> Result<Option<String>> {
    let path = inside(root, file)?;
    let disk = match std::fs::read(&path) {
        Ok(bytes) => Some(version(&bytes)),
        Err(e) if e.kind() == ErrorKind::NotFound => None,
        Err(e) => return Err(e).with_context(|| format!("cannot read {file}")),
    };
    if disk.as_deref() != known {
        return Ok(None);
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    // In place: keeps the permissions and follows links.
    std::fs::write(&path, text).with_context(|| format!("cannot write {file}"))?;
    Ok(Some(version(text.as_bytes())))
}

/// File names, then lines, that contain the text. Ignored files are left out.
pub fn search(root: &Path, query: &str) -> Result<Found> {
    let mut found = Found::default();
    let wanted = query.trim().to_lowercase();
    if wanted.is_empty() {
        return Ok(found);
    }
    let all = git(root, &["ls-files", "-z", "--cached", "--others", "--exclude-standard", "--deduplicate"])?;
    let mut files: Vec<_> = all.split_terminator('\0').filter(|f| f.to_lowercase().contains(&wanted)).collect();
    // In the name itself before in its folders.
    let name = |f: &str| f.rsplit('/').next().unwrap_or(f).to_lowercase();
    files.sort_by_cached_key(|f| (!name(f).contains(&wanted), f.len()));
    found.files = files.into_iter().filter(|f| root.join(f).is_file()).take(MAX_FOUND).map(str::to_owned).collect();
    // Shorter texts are everywhere.
    if wanted.chars().count() >= 3 {
        let args = ["grep", "-z", "-n", "-I", "-i", "-F", "--untracked", "--max-count=20", "-e", query.trim()];
        found.hits = git_ok(root, &args, &[0, 1])?.lines().filter_map(hit).take(MAX_FOUND).collect();
    }
    Ok(found)
}

fn hit(line: &str) -> Option<Hit> {
    let mut parts = line.splitn(3, '\0');
    let (path, line, text) = (parts.next()?, parts.next()?, parts.next()?);
    Some(Hit { path: path.into(), line: line.parse().ok()?, text: text.trim().chars().take(MAX_LINE).collect() })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repo() -> tempfile::TempDir {
        let tmp = tempfile::tempdir().unwrap();
        git(tmp.path(), &["init", "-q"]).unwrap();
        std::fs::write(tmp.path().join(".gitignore"), "target\n").unwrap();
        for dir in ["src", "target"] {
            std::fs::create_dir(tmp.path().join(dir)).unwrap();
            std::fs::write(tmp.path().join(dir).join("main.rs"), "fn main() {\n    hello();\n}\n").unwrap();
        }
        tmp
    }

    #[test]
    fn tree_and_search() {
        let tmp = repo();
        let lists = list(tmp.path(), &["".into(), "target".into(), "gone".into()]).unwrap();
        let names: Vec<_> = lists[0].iter().map(|e| (e.name.as_str(), e.dir, e.ignored)).collect();
        assert_eq!(names, [("src", true, false), ("target", true, true), (".gitignore", false, false)]);
        assert!(lists[1][0].ignored && lists[2].is_empty());
        let found = search(tmp.path(), "MAIN").unwrap();
        assert_eq!(found.files, ["src/main.rs"]);
        assert_eq!(found.hits, [Hit { path: "src/main.rs".into(), line: 1, text: "fn main() {".into() }]);
        assert_eq!(search(tmp.path(), "nowhere").unwrap(), Found::default());
    }

    #[test]
    fn never_overwrites_another_version() {
        let tmp = repo();
        let root = tmp.path();
        let Content::File { version: v1, private: false, .. } = read(root, "src/main.rs", None).unwrap() else { panic!() };
        assert_eq!(read(root, "src/main.rs", Some(&v1)).unwrap(), Content::Same);
        let v2 = write(root, "src/main.rs", "a\r\n", Some(&v1)).unwrap().unwrap();
        assert_eq!(std::fs::read(root.join("src/main.rs")).unwrap(), b"a\r\n");
        assert_eq!(write(root, "src/main.rs", "b", Some(&v1)).unwrap(), None);
        assert_eq!(write(root, "src/main.rs", "b", None).unwrap(), None);
        std::fs::remove_file(root.join("src/main.rs")).unwrap();
        assert_eq!(read(root, "src/main.rs", Some(&v2)).unwrap(), Content::Missing);
        assert!(write(root, "src/main.rs", "b", None).unwrap().is_some());
        assert!(matches!(read(root, "target/main.rs", None).unwrap(), Content::File { private: true, .. }));
        assert!(read(root, "../x", None).is_err() && write(root, "/etc/x", "", None).is_err());
        std::fs::write(root.join("bin"), [0xff, 0]).unwrap();
        assert_eq!(read(root, "bin", None).unwrap(), Content::Unsupported);
    }
}
