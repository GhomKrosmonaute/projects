use crate::commands::{Answer, blocking};
use ghom_core::agent::Registry;
use ghom_core::files::{self, Content, Entry, Found};
use ghom_core::settings::{Settings, Use};
use ghom_core::completion;
use anyhow::Result;
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Manager};

/// The cancel switch of the current completion: there is one at a time.
#[derive(Default)]
pub struct Completing(Mutex<Arc<AtomicBool>>);

impl Completing {
    fn next(&self) -> Arc<AtomicBool> {
        let new = Arc::new(AtomicBool::new(false));
        std::mem::replace(&mut *self.0.lock().unwrap(), new.clone()).store(true, Ordering::Relaxed);
        new
    }
}

#[tauri::command]
pub async fn list_dirs(worktree: PathBuf, dirs: Vec<String>) -> Answer<Vec<Vec<Entry>>> {
    blocking(move || files::list(&worktree, &dirs)).await
}

#[tauri::command]
pub async fn read_file(worktree: PathBuf, file: String, known: Option<String>) -> Answer<Content> {
    blocking(move || files::read(&worktree, &file, known.as_deref())).await
}

#[tauri::command]
pub async fn write_file(worktree: PathBuf, file: String, text: String, known: Option<String>) -> Answer<Option<String>> {
    blocking(move || files::write(&worktree, &file, &text, known.as_deref())).await
}

#[tauri::command]
pub async fn search_files(worktree: PathBuf, query: String) -> Answer<Found> {
    blocking(move || files::search(&worktree, &query)).await
}

#[derive(Serialize)]
pub struct Suggestion {
    /// Display name of the agent that answered.
    name: String,
    text: String,
}

/// The agents that answer single questions in a project, preferred first.
fn completing(project: &Path) -> Result<(Registry, Vec<(String, Option<String>)>)> {
    let reg = Registry::user_dir().map_or_else(Registry::builtin, |dir| Registry::load(&dir));
    let installed = reg.installed();
    let project = ghom_core::project::Project::read(project);
    let mut order = Settings::load(&Settings::path()?)?.order(&project, Use::Completion, &installed);
    order.retain(|c| installed.contains(&c.agent));
    let chain: Vec<_> = order.into_iter().map(|c| (c.agent, c.model)).collect();
    Ok((reg, chain))
}

/// Written by the smallest model of `agent`, the one the user works with; the others only replace it.
#[tauri::command]
pub async fn commit_message(
    project: PathBuf,
    worktree: PathBuf,
    paths: Vec<String>,
    agent: Option<String>,
) -> Answer<Suggestion> {
    blocking(move || {
        let (reg, mut chain) = completing(&project)?;
        if let Some(agent) = agent.filter(|a| reg.agents.contains_key(a)) {
            chain.retain(|(a, _)| *a != agent);
            chain.insert(0, (agent, None));
        }
        let (id, text) = completion::commit_message(&reg, &chain, &worktree, &paths)?;
        Ok(Suggestion { name: reg.get(&id)?.name.clone(), text })
    })
    .await
}

/// Cancels the previous request.
#[tauri::command]
pub async fn complete(
    app: AppHandle,
    project: PathBuf,
    worktree: PathBuf,
    file: String,
    before: String,
    after: String,
) -> Answer<Suggestion> {
    let cancel = app.state::<Completing>().next();
    blocking(move || {
        let (reg, chain) = completing(&project)?;
        let (id, text) = completion::complete(&reg, &chain, &worktree.join(file), &before, &after, &cancel)?;
        Ok(Suggestion { name: reg.get(&id)?.name.clone(), text })
    })
    .await
}

#[tauri::command]
pub fn cancel_completion(state: tauri::State<Completing>) {
    state.next();
}
