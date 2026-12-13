use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::Arc;
use std::time::Duration;

use tauri::menu::{CheckMenuItem, MenuBuilder, MenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{Emitter, Manager};
use tauri_plugin_notification::NotificationExt;

mod commands;
mod error;
mod jobs;
mod model;
mod opener;
mod rclone;
mod settings;
mod storage;

fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

#[derive(Default)]
struct ExitGate(AtomicU8);

impl ExitGate {
    fn begin(&self) -> bool {
        self.0
            .compare_exchange(0, 1, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok()
    }

    fn complete(&self) {
        self.0.store(2, Ordering::SeqCst);
    }

    fn is_complete(&self) -> bool {
        self.0.load(Ordering::SeqCst) == 2
    }
}

pub fn run() {
    let (sidecar, worker) = rclone::supervisor::Supervisor::new();
    let authorizations = rclone::authorize::AuthorizationManager::default();
    let exit = Arc::new(ExitGate::default());
    let sidecar_for_setup = sidecar.clone();
    let authorizations_for_setup = authorizations.clone();

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_store::Builder::new().build())
        .plugin(tauri_plugin_log::Builder::new().build())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            None,
        ))
        .manage(sidecar.clone())
        .manage(authorizations.clone())
        .invoke_handler(tauri::generate_handler![
            commands::app::app_info,
            commands::rclone::rclone_version,
            commands::rclone::sidecar_status,
            commands::rclone_engine::rclone_engine_status,
            commands::rclone_engine::probe_rclone,
            commands::rclone_engine::check_rclone_update,
            commands::rclone_engine::update_bundled_rclone,
            commands::rclone_engine::reset_bundled_rclone,
            commands::rclone_engine::rollback_bundled_rclone,
            commands::rclone_engine::restart_rclone,
            commands::remotes::list_remotes,
            commands::remotes::create_remote,
            commands::remotes::delete_remote,
            commands::remotes::test_remote,
            commands::remotes::remote_authorize,
            commands::remotes::cancel_remote_authorize,
            commands::remotes::open_external_url,
            commands::jobs::list_jobs,
            commands::jobs::upsert_job,
            commands::jobs::delete_job,
            commands::jobs::run_job,
            commands::jobs::cancel_job,
            commands::jobs::list_runs,
            commands::jobs::clear_runs,
            commands::jobs::list_schedule,
            commands::jobs::browse_folder,
            commands::settings::get_settings,
            commands::settings::update_settings,
            commands::settings::autostart_status,
            commands::settings::set_autostart,
        ])
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                let close_to_tray = window
                    .try_state::<settings::SharedSettingsStore>()
                    .map(|store| store.get().close_to_tray)
                    .unwrap_or(true);
                if close_to_tray {
                    let _ = window.hide();
                    api.prevent_close();
                }
            }
        })
        .setup(move |app| {
            let handle = app.handle().clone();
            let app_data_dir = app.path().app_data_dir()?;

            // Stores must be loaded before the tray is built so menu actions can
            // reach the scheduler through managed state.
            let job_store = Arc::new(jobs::store::JobStore::load(app.handle())?);
            let run_store = Arc::new(jobs::run_store::JobRunStore::load(app.handle())?);
            let settings_store = Arc::new(settings::SettingsStore::load(app.handle())?);

            // Rclone engine source. Every restart re-reads current settings;
            // OAuth `authorize` resolves the *same* binary as `rcd`.
            let mut worker = worker;
            let launcher_settings = settings_store.clone();
            let launcher_app_data_dir = app_data_dir.clone();
            let launcher: rclone::supervisor::Launcher = Arc::new(move |progress| {
                let current = launcher_settings.get();
                rclone::sidecar::RcloneSidecar::spawn_with_source(
                    progress,
                    current.rclone_source,
                    &current.rclone_path,
                    Some(launcher_app_data_dir.clone()),
                )
            });
            worker.set_launch(launcher);

            let provider_settings = settings_store.clone();
            let provider_app_data_dir = app_data_dir.clone();
            let binary_provider: rclone::authorize::BinaryProvider = Arc::new(move || {
                let current = provider_settings.get();
                rclone::sidecar::resolve_binary(
                    current.rclone_source,
                    &current.rclone_path,
                    Some(provider_app_data_dir.as_path()),
                )
            });
            authorizations_for_setup.set_binary_provider(binary_provider);

            let handle_for_worker = handle.clone();
            tauri::async_runtime::spawn(worker.run(Arc::new(move |status| {
                let _ = handle_for_worker.emit("sidecar:status", status);
            })));

            // Any run still marked running belongs to a previous process.
            {
                let run_store = run_store.clone();
                tauri::async_runtime::spawn(async move {
                    if let Err(error) = run_store
                        .reconcile_interrupted("the application closed before this run finished")
                        .await
                    {
                        eprintln!("runs store: could not reconcile interrupted runs: {error}");
                    }
                });
            }

            let handle_for_jobs = app.handle().clone();
            let job_emitter = Arc::new(move |event: &str, payload: serde_json::Value| {
                let _ = handle_for_jobs.emit(event, payload);
            });

            let handle_for_notifications = app.handle().clone();
            let settings_for_notifications = settings_store.clone();
            let notifier = Arc::new(move |run: &model::job::JobRun| {
                let settings = settings_for_notifications.get();
                let enabled = match run.status {
                    model::job::JobRunStatus::Success => settings.notify_on_success,
                    model::job::JobRunStatus::Failed => settings.notify_on_failure,
                    model::job::JobRunStatus::Cancelled | model::job::JobRunStatus::Running => {
                        false
                    }
                };
                if !enabled {
                    return;
                }

                let title = match run.status {
                    model::job::JobRunStatus::Success => "Sync complete",
                    model::job::JobRunStatus::Failed => "Sync failed",
                    _ => return,
                };
                let detail = match run.status {
                    model::job::JobRunStatus::Success => format!(
                        "{} transferred {} in {} file(s)",
                        run.job_name,
                        format_bytes(run.bytes_transferred),
                        run.files_transferred
                    ),
                    _ => run
                        .error
                        .clone()
                        .unwrap_or_else(|| format!("{} failed", run.job_name)),
                };
                let _ = handle_for_notifications
                    .notification()
                    .builder()
                    .title(title)
                    .body(detail)
                    .show();
            });

            let job_runner = Arc::new(jobs::runner::JobRunner::new(
                sidecar_for_setup.clone(),
                run_store.clone(),
                settings_store.clone(),
                Some(job_emitter),
                Some(notifier),
            ));
            let scheduler = Arc::new(jobs::scheduler::Scheduler::load(
                job_store.clone(),
                job_runner.clone(),
                app_data_dir.join("schedule.json"),
            ));
            scheduler.set_catch_up_missed(settings_store.get().catch_up_missed_runs);

            app.manage(job_store);
            app.manage(run_store);
            app.manage(settings_store);
            app.manage(job_runner);
            app.manage(scheduler.clone());

            let show = MenuItem::with_id(app, "show", "Show", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
            let pause_schedules = CheckMenuItem::with_id(
                app,
                "pause-schedules",
                "Pause schedules",
                true,
                scheduler.is_paused(),
                None::<&str>,
            )?;
            let pause_schedules_for_menu = pause_schedules.clone();
            let menu = MenuBuilder::new(app)
                .item(&show)
                .item(&pause_schedules)
                .separator()
                .item(&quit)
                .build()?;

            let mut tray = TrayIconBuilder::with_id("main-tray")
                .menu(&menu)
                .on_menu_event(move |app, event| match event.id().as_ref() {
                    "quit" => app.exit(0),
                    "show" => {
                        if let Some(window) = app.get_webview_window("main") {
                            let _ = window.show();
                            let _ = window.set_focus();
                        }
                    }
                    "pause-schedules" => {
                        let scheduler = app.state::<jobs::scheduler::SharedScheduler>();
                        let paused = scheduler.toggle_paused();
                        let _ = pause_schedules_for_menu.set_checked(paused);
                        let _ = app.emit("scheduler:paused", paused);
                    }
                    _ => {}
                });
            if let Some(icon) = app.default_window_icon().cloned() {
                tray = tray.icon(icon);
            }
            tray.build(app)?;

            tauri::async_runtime::spawn(async move {
                scheduler.run().await;
            });

            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(move |app, event| {
            if let tauri::RunEvent::ExitRequested { api, code, .. } = event {
                if exit.is_complete() {
                    return;
                }
                api.prevent_exit();
                if !exit.begin() {
                    return;
                }
                sidecar.begin_shutdown();
                authorizations.begin_shutdown();

                if let Some(scheduler) = app.try_state::<jobs::scheduler::SharedScheduler>() {
                    scheduler.set_paused(true);
                }
                let runner = app
                    .try_state::<jobs::runner::SharedJobRunner>()
                    .map(|runner| runner.inner().clone());

                let sidecar = sidecar.clone();
                let authorizations = authorizations.clone();
                let exit = exit.clone();
                let app = app.clone();
                tauri::async_runtime::spawn(async move {
                    let result = tokio::time::timeout(Duration::from_secs(5), async {
                        if let Some(runner) = runner {
                            runner
                                .shutdown_active("the application exited before this run finished")
                                .await;
                        }
                        tokio::join!(sidecar.shutdown(), authorizations.shutdown())
                    })
                    .await;
                    if !matches!(result, Ok((Ok(()), Ok(())))) {
                        eprintln!("process cleanup did not complete successfully");
                    }
                    exit.complete();
                    app.exit(code.unwrap_or(0));
                });
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeated_exit_requests_start_cleanup_once() {
        let gate = ExitGate::default();
        assert!(gate.begin());
        assert!(!gate.begin());
        assert!(!gate.is_complete());
        gate.complete();
        assert!(gate.is_complete());
        assert!(!gate.begin());
    }
}
