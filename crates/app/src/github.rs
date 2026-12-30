use crate::commands::{Answer, blocking};
use ghom_core::github::{self, Account, Login};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Manager, State};

/// The login in progress and its cancel switch: there is one at a time.
#[derive(Default)]
pub struct Pending(Mutex<Option<(Login, Arc<AtomicBool>)>>);

impl Pending {
    fn replace(&self, new: Option<(Login, Arc<AtomicBool>)>) {
        if let Some((_, cancel)) = std::mem::replace(&mut *self.0.lock().unwrap(), new) {
            cancel.store(true, Ordering::Relaxed);
        }
    }
}

#[tauri::command]
pub async fn github() -> Answer<Account> {
    blocking(github::account).await
}

/// Returns the code the user types on GitHub.
#[tauri::command]
pub async fn github_login(app: AppHandle) -> Answer<String> {
    blocking(move || {
        let login = github::start_login()?;
        let code = login.user_code.clone();
        app.state::<Pending>().replace(Some((login, Arc::default())));
        Ok(code)
    })
    .await
}

/// Ends when the user has accepted, refused or cancelled.
#[tauri::command]
pub async fn github_wait(app: AppHandle) -> Answer<()> {
    blocking(move || {
        let pending = app.state::<Pending>().0.lock().unwrap().clone();
        let (login, cancel) = pending.ok_or_else(|| anyhow::anyhow!("no login in progress"))?;
        github::finish_login(&login, &cancel)
    })
    .await
}

#[tauri::command]
pub fn github_open() -> Answer<()> {
    tauri_plugin_opener::open_url("https://github.com/login/device", None::<&str>).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn github_cancel(pending: State<Pending>) {
    pending.replace(None);
}

#[tauri::command]
pub async fn github_logout() -> Answer<()> {
    blocking(github::logout).await
}
