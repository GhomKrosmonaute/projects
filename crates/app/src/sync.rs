//! Keeps this computer in step with the shared folder, when the user chose one.

use crate::agents::Agents;
use crate::commands::with_db;
use anyhow::Result;
use ghom_core::project::{self, Project};
use ghom_core::settings::Settings;
use ghom_core::store::Entry;
use ghom_core::sync::{self, BEAT_MS, Machine, Owner, Shared, SharedConversation, SharedProject};
use ghom_core::{git, theme};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};

/// The drive brings the other computers' changes some seconds later anyway.
const PULL: Duration = Duration::from_secs(10);
/// How often a running conversation is written, at most.
const PUSH: Duration = Duration::from_secs(5);

pub fn shared() -> Option<Shared> {
    Settings::load(&Settings::path().ok()?).ok()?.shared.map(Shared::new)
}

fn remote(path: &Path) -> Option<String> {
    Project::read(path).remote
}

/// What a project is called in the shared folder.
pub fn publish(project: &Project, tab: bool) {
    let (Some(shared), Some(remote)) = (shared(), project.remote.clone()) else { return };
    let url = git::git(&project.path, &["remote", "get-url", "origin"]).map(|u| sync::clone_url(&u)).unwrap_or_default();
    let tab = tab.then(sync::now);
    let _ = shared.put_project(&SharedProject { remote, name: project.name.clone(), url, tab });
}

pub fn set_tab(path: &Path, open: bool) {
    if let (Some(shared), Some(remote)) = (shared(), remote(path)) {
        let _ = shared.set_tab(&remote, open);
    }
}

pub fn forget(path: &Path) {
    if let (Some(shared), Some(remote)) = (shared(), remote(path)) {
        let _ = shared.forget_project(&remote);
    }
}

/// The projects of this computer that the shared folder may name.
pub fn locals(app: &AppHandle) -> Vec<Project> {
    let mut paths = with_db(app, |db| db.opened()).unwrap_or_default();
    let workspaces = Settings::load(&Settings::path().unwrap_or_default()).map(|s| s.workspaces).unwrap_or_default();
    paths.extend(project::scan(&workspaces).into_iter().filter(|p| !paths.contains(p)).collect::<Vec<_>>());
    paths.retain(|p| p.is_dir());
    project::read_all(&paths)
}

/// The worktree on this computer that has the branch; the main one for a detached HEAD.
fn worktree(project: &Path, branch: Option<&str>) -> Option<PathBuf> {
    let list = git::worktrees(project).ok()?;
    match branch {
        Some(b) => list.into_iter().find(|w| w.branch.as_deref() == Some(b)),
        None => list.into_iter().next(),
    }
    .map(|w| w.path)
}

/// Where a conversation of this computer goes in the shared folder.
pub struct Link {
    shared: Shared,
    remote: String,
    branch: Option<String>,
    pushed: Instant,
    beat: Instant,
}

pub enum Tick {
    Keep,
    /// Another machine asked to continue it.
    Leave(Machine),
}

impl Link {
    /// None for a project without a remote: the other computers could not find it.
    pub fn of(entry: &Entry) -> Option<Self> {
        let (shared, remote) = (shared()?, remote(&entry.project)?);
        let worktrees = git::worktrees(&entry.project).ok()?;
        let branch = worktrees.into_iter().find(|w| w.path == entry.worktree).and_then(|w| w.branch);
        let long_ago = Instant::now() - PUSH * 10;
        Some(Self { shared, remote, branch, pushed: long_ago, beat: long_ago })
    }

    fn write(&self, app: &AppHandle, id: &str, running: bool) -> Result<()> {
        let (entry, state, messages) = with_db(app, |db| db.conversation(id))?;
        let updated = with_db(app, |db| db.updated(id))?.unwrap_or_default();
        let me = Machine::this();
        // Asked for while it was running here: still asked for until it stops.
        let wanted_by = if running { self.shared.conversation(id).ok().flatten().and_then(|c| c.wanted_by) } else { None };
        self.shared.put(&SharedConversation {
            id: entry.id,
            remote: self.remote.clone(),
            branch: self.branch.clone(),
            title: entry.title,
            agent: entry.agent,
            ended: entry.ended,
            state,
            messages,
            updated,
            machine: me.clone(),
            owner: running.then(|| Owner { machine: me.clone(), beat: sync::now() }),
            wanted_by,
            deleted: false,
        })
    }

    /// Called at each step of a running conversation; `changed` when it has something new.
    pub fn tick(&mut self, app: &AppHandle, id: &str, changed: bool) -> Result<Tick> {
        if self.pushed.elapsed() < PUSH {
            return Ok(Tick::Keep);
        }
        let me = Machine::this();
        if let Some(by) = self.shared.conversation(id)?.and_then(|c| c.wanted_by).filter(|m| m.id != me.id) {
            return Ok(Tick::Leave(by));
        }
        if changed || self.beat.elapsed() >= Duration::from_millis(BEAT_MS as u64) {
            self.write(app, id, true)?;
            self.beat = Instant::now();
        }
        self.pushed = Instant::now();
        Ok(Tick::Keep)
    }

    /// Stopped here: free for the other computers.
    pub fn release(&self, app: &AppHandle, id: &str) -> Result<()> {
        self.write(app, id, false)
    }
}

/// Imports what the other computers changed. True when this computer's list changed.
pub fn pull(app: &AppHandle) -> Result<bool> {
    let Some(shared) = shared() else { return Ok(false) };
    let me = Machine::this();
    let agents = app.state::<Agents>();
    let mut todo = vec![];
    for c in shared.conversations() {
        let known = with_db(app, |db| db.updated(&c.id))?;
        let newer = c.machine.id != me.id && known.is_none_or(|u| u < c.updated);
        if !agents.runs(&c.id) && (if c.deleted { known.is_some() } else { newer }) {
            todo.push(c);
        }
    }
    if todo.is_empty() {
        return Ok(false);
    }
    let places: HashMap<_, _> = locals(app).into_iter().filter_map(|p| Some((p.remote?, p.path))).collect();
    let mut changed = false;
    for c in todo {
        if c.deleted {
            with_db(app, |db| db.delete_conversation(&c.id))?;
            changed = true;
            continue;
        }
        let Some(project) = places.get(&c.remote) else { continue };
        let Some(worktree) = worktree(project, c.branch.as_deref()) else { continue };
        let entry = Entry {
            id: c.id.clone(),
            project: project.clone(),
            worktree,
            title: c.title,
            agent: c.agent,
            ended: c.ended,
            elsewhere: Some(c.machine.name),
        };
        with_db(app, |db| db.import(&entry, &c.state, &c.messages, c.updated))?;
        changed = true;
    }
    Ok(changed)
}

/// Brings the conversation up to date before it runs here. None when another machine runs it now.
pub fn claim(app: &AppHandle, id: &str) -> Result<Option<String>> {
    let Some(c) = shared().map(|s| s.conversation(id)).transpose()?.flatten() else { return Ok(None) };
    if let Some(m) = c.running_elsewhere(Machine::this(), sync::now()) {
        return Ok(Some(m.name.clone()));
    }
    if with_db(app, |db| db.updated(id))?.is_none_or(|u| u < c.updated) {
        pull(app)?;
    }
    Ok(None)
}

/// The first time, what this computer has goes to the shared folder.
pub fn publish_all(app: &AppHandle) -> Result<()> {
    let Some(shared) = shared() else { return Ok(()) };
    let (tabs, opened) = with_db(app, |db| Ok((db.tabs()?, db.opened()?)))?;
    for p in locals(app) {
        if p.remote.is_none() || !opened.contains(&p.path) {
            continue;
        }
        publish(&p, tabs.contains(&p.path));
        for e in with_db(app, |db| db.conversations(&p.path))? {
            if shared.conversation(&e.id)?.is_none()
                && let Some(link) = Link::of(&e) {
                    link.release(app, &e.id)?;
                }
        }
    }
    Ok(())
}

pub fn delete(id: &str) {
    if let Some(shared) = shared() {
        let _ = shared.delete(id, Machine::this());
    }
}

/// Of a conversation that another machine runs.
#[derive(serde::Serialize)]
pub struct Remote {
    running_on: Option<String>,
    messages: Vec<ghom_core::handoff::Message>,
}

pub fn remote_state(id: &str) -> Result<Option<Remote>> {
    let Some(c) = shared().map(|s| s.conversation(id)).transpose()?.flatten() else { return Ok(None) };
    let running_on = c.running_elsewhere(Machine::this(), sync::now()).map(|m| m.name.clone());
    Ok(Some(Remote { running_on, messages: c.messages }))
}

/// Polls the shared folder and tells the interface when its lists changed.
pub fn watch(app: AppHandle) {
    let theme = || shared().and_then(|s| theme::version(&s.dir));
    let mut known = theme();
    loop {
        std::thread::sleep(PULL);
        // None while the drive writes the file, or without it.
        if let Some(now) = theme().filter(|t| known.as_ref() != Some(t)) {
            known = Some(now);
            let _ = app.emit("theme", ());
        }
        if pull(&app).unwrap_or(false) {
            let _ = app.emit("shared", ());
        }
    }
}
