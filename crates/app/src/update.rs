use crate::agents::Agents;
use crate::commands::Answer;
use serde::Serialize;
use tauri::ipc::Channel;
use tauri::utils::platform::bundle_type;
use tauri::{AppHandle, Manager};
use tauri_plugin_updater::UpdaterExt;

#[derive(Serialize)]
pub struct Version {
    current: String,
    /// False for a build started from the sources: there is nothing to replace.
    packaged: bool,
    /// The published version, when it is newer.
    available: Option<String>,
}

#[tauri::command]
pub async fn check_update(app: AppHandle) -> Answer<Version> {
    let packaged = bundle_type().is_some();
    let available = if packaged {
        let updater = app.updater().map_err(|e| e.to_string())?;
        updater.check().await.map_err(|e| e.to_string())?.map(|u| u.version)
    } else {
        None
    };
    Ok(Version { current: app.package_info().version.to_string(), packaged, available })
}

/// Downloads the release, checks its signature, installs it and restarts. For deb and rpm packages,
/// the system asks for the administrator's password.
/// `progress` receives percentages; 100 means that the installation starts.
#[tauri::command]
pub async fn install_update(app: AppHandle, progress: Channel<u64>) -> Answer<()> {
    let handle = app.clone();
    let update = app
        .updater_builder()
        // On Windows the installer ends the process without the usual exit event.
        .on_before_exit(move || handle.state::<Agents>().quit())
        .build()
        .map_err(|e| e.to_string())?;
    let Some(update) = update.check().await.map_err(|e| e.to_string())? else { return Ok(()) };
    let (mut received, mut shown) = (0, 0);
    let on_chunk = |chunk: usize, total: Option<u64>| {
        received += chunk as u64;
        let percent = total.filter(|t| *t > 0).map_or(0, |t| (received * 100 / t).min(99));
        if percent > shown {
            shown = percent;
            let _ = progress.send(percent);
        }
    };
    let bytes = update.download(on_chunk, || {}).await.map_err(|e| e.to_string())?;
    let _ = progress.send(100);
    // It waits for the password: not on the thread that serves the other commands.
    tauri::async_runtime::spawn_blocking(move || {
        #[cfg(target_os = "linux")]
        if bundle_type() == Some(tauri::utils::config::BundleType::Rpm) {
            return install_rpm(&bytes);
        }
        update.install(bytes).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())??;
    app.request_restart();
    Ok(())
}

/// The updater calls `rpm -U` alone, which recent Fedora versions refuse: they require a signature
/// inside the package. Ours is beside it, and `download` has just checked it.
#[cfg(target_os = "linux")]
fn install_rpm(package: &[u8]) -> Answer<()> {
    let folder = tempfile::tempdir().map_err(|e| e.to_string())?;
    let file = folder.path().join("ghom-projects.rpm");
    std::fs::write(&file, package).map_err(|e| e.to_string())?;
    let done = std::process::Command::new("pkexec")
        .args(["rpm", "-U", "--nosignature"])
        .arg(&file)
        .output()
        .map_err(|e| e.to_string())?;
    if done.status.success() { Ok(()) } else { Err(String::from_utf8_lossy(&done.stderr).trim().to_string()) }
}

#[tauri::command]
pub fn open_releases() -> Answer<()> {
    let page = concat!(env!("CARGO_PKG_REPOSITORY"), "/releases/latest");
    tauri_plugin_opener::open_url(page, None::<&str>).map_err(|e| e.to_string())
}
