use crate::agents::Agents;
use crate::commands::Answer;
use serde::Serialize;
use tauri::utils::config::BundleType;
use tauri::utils::platform::bundle_type;
use tauri::{AppHandle, Manager};
use tauri_plugin_updater::UpdaterExt;

#[derive(Serialize)]
pub struct Available {
    version: String,
    /// False when the system's package manager owns the application.
    install: bool,
}

#[tauri::command]
pub async fn check_update(app: AppHandle) -> Answer<Option<Available>> {
    // A build started from the sources has no bundle, and nothing to replace.
    let Some(bundle) = bundle_type() else { return Ok(None) };
    let update = app.updater().map_err(|e| e.to_string())?.check().await.map_err(|e| e.to_string())?;
    let install = !matches!(bundle, BundleType::Deb | BundleType::Rpm);
    Ok(update.map(|u| Available { version: u.version, install }))
}

#[tauri::command]
pub async fn install_update(app: AppHandle) -> Answer<()> {
    let handle = app.clone();
    let update = app
        .updater_builder()
        // On Windows the installer ends the process without the usual exit event.
        .on_before_exit(move || handle.state::<Agents>().quit())
        .build()
        .map_err(|e| e.to_string())?;
    if let Some(update) = update.check().await.map_err(|e| e.to_string())? {
        update.download_and_install(|_, _| {}, || {}).await.map_err(|e| e.to_string())?;
        app.request_restart();
    }
    Ok(())
}

#[tauri::command]
pub fn open_releases() -> Answer<()> {
    let page = concat!(env!("CARGO_PKG_REPOSITORY"), "/releases/latest");
    tauri_plugin_opener::open_url(page, None::<&str>).map_err(|e| e.to_string())
}
