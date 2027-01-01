use anyhow::Context;
use ghom_core::project::{self, Project};
use ghom_core::sync::SharedProject;
use ghom_core::{git, github, graph, history, settings::Settings, store::Store, theme};
use crate::agents::Agents;
use crate::sync;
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
    /// Opened on another computer, not on this one.
    absent: Vec<SharedProject>,
}

/// The shared projects that this computer does not have.
fn absent(here: &[Project]) -> Vec<SharedProject> {
    let mut list = sync::shared().map(|s| s.projects()).unwrap_or_default();
    list.retain(|p| !here.iter().any(|h| h.remote.as_deref() == Some(&*p.remote)));
    list
}

#[tauri::command]
pub async fn home(app: AppHandle) -> Answer<Home> {
    blocking(move || {
        let opened = existing(with_db(&app, Store::opened)?);
        let workspaces = Settings::load(&Settings::path()?)?.workspaces;
        let mut found = project::scan(&workspaces);
        found.retain(|p| !opened.contains(p));
        let (opened, workspace) = (project::read_all(&opened), project::read_all(&found));
        let absent = absent(&[&opened[..], &workspace[..]].concat());
        Ok(Home { opened, workspace, workspaces, absent })
    })
    .await
}

#[derive(Serialize)]
pub struct Tabs {
    projects: Vec<Project>,
    /// Tabs of another computer whose project is not on this one.
    absent: Vec<SharedProject>,
}

/// The tabs of this computer, then those opened on the other ones.
#[tauri::command]
pub async fn tabs(app: AppHandle) -> Answer<Tabs> {
    blocking(move || {
        let mut projects = project::read_all(&existing(with_db(&app, Store::tabs)?));
        let mut shared = sync::shared().map(|s| s.projects()).unwrap_or_default();
        shared.retain(|p| p.tab.is_some() && !projects.iter().any(|h| h.remote.as_deref() == Some(&*p.remote)));
        if shared.is_empty() {
            return Ok(Tabs { projects, absent: vec![] });
        }
        shared.sort_by_key(|p| p.tab);
        let locals = sync::locals(&app);
        let mut absent = vec![];
        for p in shared {
            match locals.iter().find(|l| l.remote.as_deref() == Some(&*p.remote)) {
                Some(local) => {
                    with_db(&app, |db| db.open_tab(&local.path))?;
                    projects.push(local.clone());
                }
                None => absent.push(p),
            }
        }
        Ok(Tabs { projects, absent })
    })
    .await
}

#[tauri::command]
pub async fn open_project(app: AppHandle, path: PathBuf) -> Answer<Project> {
    blocking(move || open(&app, path)).await
}

fn open(app: &AppHandle, path: PathBuf) -> anyhow::Result<Project> {
    let project = Project::locate(&path)?;
    with_db(app, |db| db.open_tab(&project.path))?;
    sync::publish(&project, true);
    Ok(project)
}

#[tauri::command]
pub async fn close_tab(app: AppHandle, path: PathBuf) -> Answer<()> {
    blocking(move || {
        app.state::<Agents>().stop_project(&path);
        sync::set_tab(&path, false);
        with_db(&app, |db| db.close_tab(&path))
    })
    .await
}

#[tauri::command]
pub async fn forget(app: AppHandle, path: PathBuf) -> Answer<()> {
    blocking(move || {
        app.state::<Agents>().stop_project(&path);
        sync::forget(&path);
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

/// Clones a project of another computer.
#[tauri::command]
pub async fn clone_shared(app: AppHandle, remote: String, workspace: PathBuf) -> Answer<Project> {
    blocking(move || {
        let shared = sync::shared().context("no shared folder")?;
        let project = shared.projects().into_iter().find(|p| p.remote == remote).context("unknown project")?;
        let dest = ghom_core::sync::clone(&project, &workspace)?;
        open(&app, dest)
    })
    .await
}

/// A tab of another computer closed here.
#[tauri::command]
pub async fn close_shared_tab(remote: String) -> Answer<()> {
    blocking(move || sync::shared().map_or(Ok(()), |s| s.set_tab(&remote, false))).await
}

/// Google Drive folders found on this computer.
#[tauri::command]
pub async fn drive_folders() -> Answer<Vec<PathBuf>> {
    blocking(|| Ok(ghom_core::sync::drive_folders())).await
}

/// Starts or stops sharing through this folder.
#[tauri::command]
pub async fn set_shared(app: AppHandle, dir: Option<PathBuf>) -> Answer<Settings> {
    blocking(move || {
        if let Some(dir) = &dir {
            std::fs::create_dir_all(dir).with_context(|| format!("cannot create {}", dir.display()))?;
            let local = ghom_core::agent::Registry::local_dir().context("no config directory")?;
            ghom_core::sync::Shared::new(dir).adopt_agents(&local)?;
        }
        let path = Settings::path()?;
        let before = theme::dir(&path)?;
        let settings = Settings::share(&path, dir)?;
        // A drive that is not there any more must not prevent from leaving it.
        let _ = theme::follow(&before, &theme::dir(&path)?, settings.shared.is_some());
        sync::publish_all(&app)?;
        sync::pull(&app)?;
        Ok(settings)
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

/// Everything but the workspaces, which Home manages, and the shared folder, which has its own command.
#[tauri::command]
pub async fn save_settings(settings: Settings) -> Answer<()> {
    blocking(move || {
        let path = Settings::path()?;
        let Settings { workspaces, shared, .. } = Settings::load(&path)?;
        Settings { workspaces, shared, ..settings }.save(&path)
    })
    .await
}

#[tauri::command]
pub async fn theme() -> Answer<theme::Theme> {
    blocking(|| theme::load(&theme::dir(&Settings::path()?)?)).await
}

#[tauri::command]
pub async fn save_theme(theme: theme::Theme) -> Answer<()> {
    blocking(move || theme::save(&theme::dir(&Settings::path()?)?, &theme)).await
}

/// Copies the image next to the theme and gives its name there.
#[tauri::command]
pub async fn add_wallpaper(source: PathBuf) -> Answer<String> {
    blocking(move || theme::add_wallpaper(&theme::dir(&Settings::path()?)?, &source)).await
}

#[tauri::command]
pub async fn wallpaper(file: String) -> Answer<tauri::ipc::Response> {
    blocking(move || Ok(tauri::ipc::Response::new(theme::wallpaper(&theme::dir(&Settings::path()?)?, &file)?))).await
}

#[derive(Serialize)]
pub struct Font {
    name: String,
    mono: bool,
}

/// The fonts installed on this computer.
#[tauri::command]
pub async fn fonts() -> Answer<Vec<Font>> {
    blocking(|| {
        let mut db = fontdb::Database::new();
        db.load_system_fonts();
        let mut all = std::collections::BTreeMap::new();
        for face in db.faces() {
            // The first name is the English one. macOS hides its own behind a dot.
            if let Some((name, _)) = face.families.first().filter(|(n, _)| !n.starts_with('.')) {
                *all.entry(name.clone()).or_insert(false) |= face.monospaced;
            }
        }
        Ok(all.into_iter().map(|(name, mono)| Font { name, mono }).collect())
    })
    .await
}

#[derive(Serialize)]
pub struct Repo {
    worktrees: Vec<git::Worktree>,
    commits: Vec<graph::Commit>,
    /// Of the selected worktree. None when it no longer exists.
    status: Option<git::Status>,
    /// A merge, a rebase… waiting to be finished in the selected worktree.
    progress: Option<history::Progress>,
}

/// Everything the project view shows about git, read at once since it is polled.
#[tauri::command]
pub async fn repo(path: PathBuf, worktree: PathBuf, limit: usize) -> Answer<Repo> {
    blocking(move || {
        let exists = worktree.is_dir();
        let status = if exists { Some(git::status(&worktree)?) } else { None };
        let progress = if exists { history::progress(&worktree)? } else { None };
        let worktrees = git::worktrees(&path)?;
        let dirty = status.as_ref().is_some_and(|s| !s.changes.is_empty());
        let pending = worktrees.iter().find(|w| dirty && w.path == worktree).map(|w| w.head.as_str());
        let commits = graph::graph(&path, limit, pending)?;
        Ok(Repo { worktrees, commits, status, progress })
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

/// Everything the graph does to commits, branches, tags and stashes.
#[tauri::command]
pub async fn history(worktree: PathBuf, op: history::Op) -> Answer<()> {
    blocking(move || history::run(&worktree, &op)).await
}

#[tauri::command]
pub async fn published(path: PathBuf, hash: String) -> Answer<bool> {
    blocking(move || history::published(&path, &hash)).await
}

#[tauri::command]
pub async fn compare(path: PathBuf, from: String, to: String) -> Answer<String> {
    blocking(move || history::compare(&path, &from, &to)).await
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
