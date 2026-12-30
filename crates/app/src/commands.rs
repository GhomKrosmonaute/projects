use ghom_core::project::{self, Project};
use ghom_core::{git, github, graph, settings::Settings, store::Store};
use crate::agents::Agents;
use serde::Serialize;
use std::path::PathBuf;
use std::sync::Mutex;
use tauri::{AppHandle, Manager};

pub type Answer<T> = Result<T, String>;

/// Git, disk and network work stays off the interface thread.
pub async fn blocking<T: Send + 'static>(f: impl FnOnce() -> anyhow::Result<T> + Send + 'static) -> Answer<T> {
    let result = tauri::async_runtime::spawn_blocking(f).await.map_err(|e| e.to_string())?;
    result.map_err(|e| format!("{e:#}"))
}

pub fn with_db<T>(app: &AppHandle, f: impl FnOnce(&Store) -> anyhow::Result<T>) -> anyhow::Result<T> {
    f(&app.state::<Mutex<Store>>().lock().unwrap())
}

fn existing(mut paths: Vec<PathBuf>) -> Vec<PathBuf> {
    paths.retain(|p| p.is_dir());
    paths
}

#[derive(Serialize)]
pub struct Home {
    opened: Vec<Project>,
    workspace: Vec<Project>,
    workspaces: Vec<PathBuf>,
}

#[tauri::command]
pub async fn home(app: AppHandle) -> Answer<Home> {
    blocking(move || {
        let opened = existing(with_db(&app, Store::opened)?);
        let workspaces = Settings::load(&Settings::path()?)?.workspaces;
        let mut found = project::scan(&workspaces);
        found.retain(|p| !opened.contains(p));
        Ok(Home { opened: project::read_all(&opened), workspace: project::read_all(&found), workspaces })
    })
    .await
}

#[tauri::command]
pub async fn tabs(app: AppHandle) -> Answer<Vec<Project>> {
    blocking(move || Ok(project::read_all(&existing(with_db(&app, Store::tabs)?)))).await
}

#[tauri::command]
pub async fn open_project(app: AppHandle, path: PathBuf) -> Answer<Project> {
    blocking(move || open(&app, path)).await
}

fn open(app: &AppHandle, path: PathBuf) -> anyhow::Result<Project> {
    let project = Project::locate(&path)?;
    with_db(app, |db| db.open_tab(&project.path))?;
    Ok(project)
}

#[tauri::command]
pub async fn close_tab(app: AppHandle, path: PathBuf) -> Answer<()> {
    blocking(move || {
        app.state::<Agents>().stop_project(&path);
        with_db(&app, |db| db.close_tab(&path))
    })
    .await
}

#[tauri::command]
pub async fn forget(app: AppHandle, path: PathBuf) -> Answer<()> {
    blocking(move || {
        app.state::<Agents>().stop_project(&path);
        with_db(&app, |db| db.forget(&path))
    })
    .await
}

#[tauri::command]
pub async fn clone_repo(app: AppHandle, full_name: String, workspace: PathBuf) -> Answer<Project> {
    blocking(move || {
        let dest = github::clone(&full_name, &workspace)?;
        open(&app, dest)
    })
    .await
}

#[tauri::command]
pub async fn settings() -> Answer<Settings> {
    blocking(|| Settings::load(&Settings::path()?)).await
}

#[tauri::command]
pub async fn set_workspaces(workspaces: Vec<PathBuf>) -> Answer<()> {
    blocking(move || {
        let path = Settings::path()?;
        let mut settings = Settings::load(&path)?;
        settings.workspaces = workspaces;
        settings.save(&path)
    })
    .await
}

/// Everything but the workspaces, which Home manages.
#[tauri::command]
pub async fn save_settings(settings: Settings) -> Answer<()> {
    blocking(move || {
        let path = Settings::path()?;
        let workspaces = Settings::load(&path)?.workspaces;
        Settings { workspaces, ..settings }.save(&path)
    })
    .await
}

#[derive(Serialize)]
pub struct Repo {
    worktrees: Vec<git::Worktree>,
    commits: Vec<graph::Commit>,
    /// Of the selected worktree. None when it no longer exists.
    status: Option<git::Status>,
}

/// Everything the project view shows about git, read at once since it is polled.
#[tauri::command]
pub async fn repo(path: PathBuf, worktree: PathBuf, limit: usize) -> Answer<Repo> {
    blocking(move || {
        let status = if worktree.is_dir() { Some(git::status(&worktree)?) } else { None };
        Ok(Repo { worktrees: git::worktrees(&path)?, commits: graph::graph(&path, limit)?, status })
    })
    .await
}

#[tauri::command]
pub async fn add_worktree(path: PathBuf, dest: PathBuf, branch: String, base: String) -> Answer<()> {
    blocking(move || git::add_worktree(&path, &dest, &branch, &base)).await
}

#[tauri::command]
pub async fn removal(worktree: PathBuf) -> Answer<git::Removal> {
    blocking(move || git::removal(&worktree)).await
}

#[tauri::command]
pub async fn remove_worktree(app: AppHandle, path: PathBuf, worktree: PathBuf, force: bool) -> Answer<()> {
    blocking(move || {
        // An agent would keep writing to the folder, and Windows would refuse to delete it.
        app.state::<Agents>().stop_worktree(&worktree);
        git::remove_worktree(&path, &worktree, force)?;
        with_db(&app, |db| {
            let list = db.conversations(&path)?;
            list.iter().filter(|e| e.worktree == worktree).try_for_each(|e| db.delete_conversation(&e.id))
        })
    })
    .await
}

#[tauri::command]
pub async fn commit(worktree: PathBuf, message: String, paths: Vec<String>) -> Answer<()> {
    blocking(move || git::commit(&worktree, &message, &paths)).await
}

#[tauri::command]
pub async fn checkout(worktree: PathBuf, target: String) -> Answer<()> {
    blocking(move || git::checkout(&worktree, &target)).await
}

#[tauri::command]
pub async fn fetch(worktree: PathBuf) -> Answer<()> {
    blocking(move || git::fetch(&worktree)).await
}

#[tauri::command]
pub async fn pull(worktree: PathBuf) -> Answer<()> {
    blocking(move || git::pull(&worktree)).await
}

#[tauri::command]
pub async fn push(worktree: PathBuf) -> Answer<()> {
    blocking(move || git::push(&worktree)).await
}

#[tauri::command]
pub async fn diff(worktree: PathBuf, file: String) -> Answer<String> {
    blocking(move || git::diff(&worktree, &file)).await
}

#[tauri::command]
pub async fn commit_detail(path: PathBuf, hash: String) -> Answer<git::CommitDetail> {
    blocking(move || git::commit_detail(&path, &hash)).await
}
