//! A folder the user's computers share through a synchronized drive, such as Google Drive for desktop.
//! It holds only small files written whole: a database would not survive being synchronized.
//! Projects are known by their remote and worktrees by their branch, since paths differ between computers.

use crate::conversation::Saved;
use crate::handoff::Message;
use crate::{git, github};
use anyhow::{Context, Result, bail};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde::de::DeserializeOwned;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// Without news from its owner for this long, a conversation is free again.
pub const LEASE_MS: i64 = 2 * 60_000;
/// How often the owner says it is still there.
pub const BEAT_MS: i64 = 20_000;

/// This computer, as the other ones see it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Machine {
    pub id: String,
    pub name: String,
}

impl Machine {
    /// Chosen once per computer and kept out of the shared folder.
    pub fn this() -> &'static Machine {
        static THIS: OnceLock<Machine> = OnceLock::new();
        THIS.get_or_init(|| {
            let file = dirs::data_local_dir().map(|d| d.join("ghom-projects/machine-id"));
            let saved = file.as_ref().and_then(|f| std::fs::read_to_string(f).ok());
            let id = saved.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty()).unwrap_or_else(|| {
                let id = uuid::Uuid::new_v4().to_string();
                if let Some(f) = &file {
                    let _ = f.parent().map(std::fs::create_dir_all);
                    let _ = std::fs::write(f, &id);
                }
                id
            });
            Machine { id, name: host_name() }
        })
    }
}

fn host_name() -> String {
    let env = ["COMPUTERNAME", "HOSTNAME"].iter().find_map(|k| std::env::var(k).ok());
    let run = || {
        let argv = ["hostname".to_owned()];
        crate::process::run(&argv, std::time::Duration::from_secs(2), Default::default()).ok()
    };
    env.or_else(run).map(|s| s.trim().to_owned()).filter(|s| !s.is_empty()).unwrap_or_else(|| "?".into())
}

/// The machine running a conversation, as long as it keeps beating.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Owner {
    pub machine: Machine,
    /// Milliseconds since the epoch.
    pub beat: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SharedConversation {
    pub id: String,
    /// `host/owner/repo`.
    pub remote: String,
    /// Of its worktree; none for a detached HEAD, which means the main worktree.
    pub branch: Option<String>,
    pub title: String,
    pub agent: String,
    pub ended: bool,
    pub state: Saved,
    pub messages: Vec<Message>,
    /// Milliseconds when the content last changed: the latest one wins.
    pub updated: i64,
    /// The last one to change it.
    pub machine: Machine,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner: Option<Owner>,
    /// Asks the owner to stop so that this machine continues.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wanted_by: Option<Machine>,
    /// Closed by the user: the other machines forget it too.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub deleted: bool,
}

impl SharedConversation {
    /// The other machine that runs it now, if any.
    pub fn running_elsewhere(&self, me: &Machine, now: i64) -> Option<&Machine> {
        self.owner.as_ref().filter(|o| o.machine.id != me.id && now - o.beat < LEASE_MS).map(|o| &o.machine)
    }
}

/// A project of one of the computers, enough to clone it on another.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SharedProject {
    pub remote: String,
    pub name: String,
    /// Without credentials.
    pub url: String,
    /// Milliseconds when its tab was opened; none when closed.
    pub tab: Option<i64>,
}

pub struct Shared {
    pub dir: PathBuf,
}

impl Shared {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    pub fn agents_dir(&self) -> PathBuf {
        self.dir.join("agents")
    }

    pub fn settings_file(&self) -> PathBuf {
        self.dir.join("settings.toml")
    }

    fn conversation_file(&self, id: &str) -> Result<PathBuf> {
        let safe = !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
        anyhow::ensure!(safe, "invalid conversation id");
        Ok(self.dir.join("conversations").join(format!("{id}.json")))
    }

    fn project_file(&self, remote: &str) -> PathBuf {
        let name: String = remote.chars().map(|c| if c.is_ascii_alphanumeric() || ".-".contains(c) { c } else { '_' }).collect();
        self.dir.join("projects").join(format!("{name}.json"))
    }

    pub fn conversation(&self, id: &str) -> Result<Option<SharedConversation>> {
        read(&self.conversation_file(id)?)
    }

    /// Copies made by the drive on a conflict, and files being written, are left out.
    pub fn conversations(&self) -> Vec<SharedConversation> {
        let list = read_all(&self.dir.join("conversations"));
        list.into_iter().filter(|(stem, c): &(String, SharedConversation)| *stem == c.id).map(|(_, c)| c).collect()
    }

    pub fn put(&self, c: &SharedConversation) -> Result<()> {
        write(&self.conversation_file(&c.id)?, &serde_json::to_vec_pretty(c)?)
    }

    /// Changes the file as it is now, the drive may have brought a newer one.
    pub fn change(&self, id: &str, f: impl FnOnce(&mut SharedConversation)) -> Result<Option<SharedConversation>> {
        let Some(mut c) = self.conversation(id)? else { return Ok(None) };
        f(&mut c);
        self.put(&c)?;
        Ok(Some(c))
    }

    /// Asks the machine running it to let this one continue.
    pub fn take_over(&self, id: &str, me: &Machine) -> Result<()> {
        self.change(id, |c| {
            if c.running_elsewhere(me, now()).is_some() {
                c.wanted_by = Some(me.clone());
            }
        })
        .map(drop)
    }

    pub fn delete(&self, id: &str, me: &Machine) -> Result<()> {
        self.change(id, |c| {
            c.deleted = true;
            c.messages.clear();
            c.owner = None;
            c.updated = now();
            c.machine = me.clone();
        })
        .map(drop)
    }

    pub fn projects(&self) -> Vec<SharedProject> {
        let list = read_all(&self.dir.join("projects"));
        list.into_iter().map(|(_, p): (String, SharedProject)| p).collect()
    }

    pub fn put_project(&self, p: &SharedProject) -> Result<()> {
        write(&self.project_file(&p.remote), &serde_json::to_vec_pretty(p)?)
    }

    pub fn set_tab(&self, remote: &str, open: bool) -> Result<()> {
        let Some(mut p) = read::<SharedProject>(&self.project_file(remote))? else { return Ok(()) };
        if p.tab.is_some() != open {
            p.tab = open.then(now);
            self.put_project(&p)?;
        }
        Ok(())
    }

    pub fn forget_project(&self, remote: &str) -> Result<()> {
        match std::fs::remove_file(self.project_file(remote)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        }
    }

    /// The first time, the agents of this computer go with the preferences.
    pub fn adopt_agents(&self, local: &Path) -> Result<()> {
        let dest = self.agents_dir();
        if dest.exists() || !local.is_dir() {
            return Ok(());
        }
        std::fs::create_dir_all(&dest)?;
        for file in std::fs::read_dir(local)?.flatten() {
            if file.path().extension().is_some_and(|e| e == "toml") {
                std::fs::copy(file.path(), dest.join(file.file_name()))?;
            }
        }
        Ok(())
    }
}

pub fn now() -> i64 {
    Utc::now().timestamp_millis()
}

/// A file missing is no error, a broken one is.
fn read<T: DeserializeOwned>(path: &Path) -> Result<Option<T>> {
    match std::fs::read(path) {
        Ok(bytes) => Ok(Some(serde_json::from_slice(&bytes).with_context(|| format!("invalid {}", path.display()))?)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e).with_context(|| format!("cannot read {}", path.display())),
    }
}

fn read_all<T: DeserializeOwned>(dir: &Path) -> Vec<(String, T)> {
    let files = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|f| f.path());
    let json = files.filter(|p| p.extension().is_some_and(|e| e == "json"));
    let parse = |p: PathBuf| Some((p.file_stem()?.to_string_lossy().into_owned(), read(&p).ok()??));
    json.filter_map(parse).collect()
}

/// Whole or not at all: the drive must never send half a file.
fn write(path: &Path, bytes: &[u8]) -> Result<()> {
    std::fs::create_dir_all(path.parent().context("invalid path")?)?;
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, bytes).with_context(|| format!("cannot write {}", tmp.display()))?;
    Ok(std::fs::rename(tmp, path)?)
}

/// What another computer needs to clone it: credentials stay on this one.
pub fn clone_url(url: &str) -> String {
    let url = url.trim();
    match url.split_once("://") {
        Some((scheme @ ("http" | "https"), rest)) => {
            let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
            format!("{scheme}://{}/{path}", host.rsplit('@').next().unwrap_or(host))
        }
        _ => url.to_owned(),
    }
}

/// Clones it into the workspace, through the GitHub account when it is on GitHub.
pub fn clone(project: &SharedProject, workspace: &Path) -> Result<PathBuf> {
    if let Some(full_name) = project.remote.strip_prefix("github.com/") {
        return github::clone(full_name, workspace);
    }
    let name = project.url.trim_end_matches('/').rsplit(['/', ':']).next().unwrap_or_default().trim_end_matches(".git");
    anyhow::ensure!(!name.is_empty() && !name.starts_with('.'), "invalid repository URL");
    let dest = workspace.join(name);
    if dest.exists() {
        bail!("{} already exists", dest.display());
    }
    git::git(workspace, &["clone", "--", &project.url, &dest.to_string_lossy()])?;
    Ok(dest)
}

/// Where Google Drive for desktop puts "My Drive", in the languages of its folder name.
pub fn drive_folders() -> Vec<PathBuf> {
    const NAMES: [&str; 8] =
        ["My Drive", "Mon Drive", "Meine Ablage", "Mi unidad", "Il mio Drive", "Meu Drive", "Mijn Drive", "Google Drive"];
    let mut roots: Vec<PathBuf> = vec![];
    if cfg!(windows) {
        // Streaming mode mounts a drive letter; mirroring mode uses the home folder.
        roots.extend(('C'..='Z').map(|l| PathBuf::from(format!("{l}:\\"))));
    }
    let mut mounts = vec![];
    if let Some(home) = dirs::home_dir() {
        roots.push(home.clone());
        let accounts = std::fs::read_dir(home.join("Library/CloudStorage")).into_iter().flatten().flatten();
        roots.extend(accounts.map(|e| e.path()).filter(|p| p.to_string_lossy().contains("GoogleDrive")));
        // Linux has no client from Google: the usual mounts of rclone and the like are the drive itself.
        mounts.extend(["GoogleDrive", "google-drive", "gdrive"].map(|n| home.join(n)).into_iter().filter(|p| p.is_dir()));
    }
    let named = roots.iter().filter_map(|root| NAMES.iter().map(|n| root.join(n)).find(|p| p.is_dir()));
    named.chain(mounts).map(|dir| dir.join("Ghom Projects")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::handoff::Role;

    fn machine(id: &str) -> Machine {
        Machine { id: id.into(), name: id.to_uppercase() }
    }

    fn conversation(id: &str) -> SharedConversation {
        SharedConversation {
            id: id.into(),
            remote: "github.com/me/app".into(),
            branch: Some("main".into()),
            title: "t".into(),
            agent: "a".into(),
            ended: false,
            state: Saved::new([("a".into(), None)]),
            messages: vec![Message { role: Role::User, agent: "a".into(), text: "hi".into() }],
            updated: 1,
            machine: machine("a"),
            owner: None,
            wanted_by: None,
            deleted: false,
        }
    }

    #[test]
    fn conversations_round_trip_and_conflict_copies_are_ignored() {
        let tmp = tempfile::tempdir().unwrap();
        let shared = Shared::new(tmp.path());
        shared.put(&conversation("c-1")).unwrap();
        let dir = tmp.path().join("conversations");
        std::fs::copy(dir.join("c-1.json"), dir.join("c-1 (1).json")).unwrap();
        std::fs::write(dir.join("half.json"), "{").unwrap();
        let all = shared.conversations();
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].messages[0].text, "hi");
        assert!(shared.conversation("../x").is_err());

        shared.delete("c-1", &machine("b")).unwrap();
        let gone = shared.conversation("c-1").unwrap().unwrap();
        assert!(gone.deleted && gone.messages.is_empty() && gone.updated > 1);
    }

    #[test]
    fn the_owner_keeps_it_while_it_beats() {
        let tmp = tempfile::tempdir().unwrap();
        let shared = Shared::new(tmp.path());
        let (a, b) = (machine("a"), machine("b"));
        let mut c = conversation("c");
        c.owner = Some(Owner { machine: a.clone(), beat: now() });
        shared.put(&c).unwrap();
        assert_eq!(c.running_elsewhere(&b, now()), Some(&a));
        assert_eq!(c.running_elsewhere(&a, now()), None);
        assert_eq!(c.running_elsewhere(&b, now() + LEASE_MS), None, "gone silent");

        shared.take_over("c", &b).unwrap();
        assert_eq!(shared.conversation("c").unwrap().unwrap().wanted_by, Some(b.clone()));
        // Asking for a free one changes nothing.
        shared.change("c", |c| (c.owner, c.wanted_by) = (None, None)).unwrap();
        shared.take_over("c", &b).unwrap();
        assert_eq!(shared.conversation("c").unwrap().unwrap().wanted_by, None);
    }

    #[test]
    fn projects_and_tabs() {
        let tmp = tempfile::tempdir().unwrap();
        let shared = Shared::new(tmp.path());
        let p = SharedProject { remote: "gitlab.com/g/sub/app".into(), name: "app".into(), url: "u".into(), tab: None };
        shared.put_project(&p).unwrap();
        shared.set_tab(&p.remote, true).unwrap();
        assert!(shared.projects()[0].tab.is_some());
        shared.set_tab(&p.remote, false).unwrap();
        assert_eq!(shared.projects(), std::slice::from_ref(&p));
        shared.forget_project(&p.remote).unwrap();
        shared.forget_project(&p.remote).unwrap();
        assert!(shared.projects().is_empty());
    }

    #[test]
    fn urls_lose_their_credentials() {
        assert_eq!(clone_url("https://tok:x@github.com/me/app.git\n"), "https://github.com/me/app.git");
        assert_eq!(clone_url("git@gitlab.com:g/app.git"), "git@gitlab.com:g/app.git");
        assert_eq!(clone_url("ssh://git@host:22/app"), "ssh://git@host:22/app");
    }

    #[test]
    fn agents_are_adopted_once() {
        let tmp = tempfile::tempdir().unwrap();
        let local = tmp.path().join("local");
        std::fs::create_dir(&local).unwrap();
        std::fs::write(local.join("a.toml"), "x").unwrap();
        let shared = Shared::new(tmp.path().join("shared"));
        shared.adopt_agents(&local).unwrap();
        std::fs::write(local.join("b.toml"), "y").unwrap();
        shared.adopt_agents(&local).unwrap();
        let names: Vec<_> = std::fs::read_dir(shared.agents_dir()).unwrap().flatten().map(|f| f.file_name()).collect();
        assert_eq!(names, ["a.toml"]);
    }
}
