#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod agents;
mod commands;
mod files;
mod github;
mod sync;
mod update;

use ghom_core::store::Store;
use std::sync::Mutex;

fn main() {
    #[cfg(unix)]
    import_shell_path();
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .setup(|app| {
            use tauri::Manager;
            app.manage(Mutex::new(Store::open(&Store::path()?)?));
            app.manage(agents::Agents::default());
            app.manage(files::Completing::default());
            app.manage(github::Pending::default());
            std::thread::spawn(agents::clean_handoffs);
            let handle = app.handle().clone();
            std::thread::spawn(move || sync::watch(handle));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::home,
            github::github,
            github::github_login,
            github::github_wait,
            github::github_open,
            github::github_cancel,
            github::github_logout,
            commands::tabs,
            commands::open_project,
            commands::close_tab,
            commands::forget,
            commands::clone_repo,
            commands::clone_shared,
            commands::close_shared_tab,
            commands::drive_folders,
            commands::set_shared,
            commands::theme,
            commands::save_theme,
            commands::add_wallpaper,
            commands::wallpaper,
            commands::fonts,
            commands::settings,
            commands::set_workspaces,
            commands::repo,
            commands::add_worktree,
            commands::removal,
            commands::remove_worktree,
            commands::commit,
            commands::checkout,
            commands::history,
            commands::published,
            commands::compare,
            commands::fetch,
            commands::pull,
            commands::push,
            commands::diff,
            commands::commit_detail,
            commands::save_settings,
            agents::launch_options,
            agents::computer,
            agents::conversations,
            agents::create_conversation,
            agents::run_conversation,
            agents::shared_conversation,
            agents::take_over,
            agents::write_agent,
            agents::resize_agent,
            agents::set_model,
            agents::stop_agent,
            agents::agent_models,
            agents::close_conversation,
            agents::trusted,
            agents::trust_project,
            agents::agents,
            agents::agent_source,
            agents::parse_agent,
            agents::render_agent,
            agents::save_agent,
            agents::delete_agent,
            agents::test_agent,
            files::list_dirs,
            files::read_file,
            files::write_file,
            files::search_files,
            files::complete,
            files::cancel_completion,
            files::commit_message,
            update::check_update,
            update::install_update,
            update::open_releases,
        ])
        .build(tauri::generate_context!())
        .expect("cannot start Ghom Projects")
        .run(|app, event| {
            use tauri::Manager;
            if let tauri::RunEvent::Exit = event {
                app.state::<agents::Agents>().quit();
            }
        });
}

/// Started from a desktop icon, the application lacks the PATH set by the user's shell, and with it the agents.
#[cfg(unix)]
fn import_shell_path() {
    use ghom_core::process::{RunOptions, run};
    use std::io::IsTerminal;
    if std::io::stdin().is_terminal() {
        return;
    }
    let Ok(shell) = std::env::var("SHELL") else { return };
    // Start-up files may print anything, hence the marker.
    let script = "printf '\\n__PATH__'; printenv PATH";
    let argv = [shell, "-l".into(), "-i".into(), "-c".into(), script.into()];
    let out = run(&argv, std::time::Duration::from_secs(5), RunOptions::default()).unwrap_or_default();
    if let Some(path) = out.lines().find_map(|l| l.strip_prefix("__PATH__")).filter(|p| !p.is_empty()) {
        // SAFETY: first thing in main; the only threads so far are the finished pipe readers of `run`.
        unsafe { std::env::set_var("PATH", path) };
    }
}
