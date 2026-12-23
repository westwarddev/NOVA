mod agent;
mod ai;
mod app_icons;
mod apps;
mod assistant;
mod devkey;
mod capture;
mod companion;
mod credentials;
mod desktop;
mod desktop_layer;
mod developer;
mod discord;
mod discord_shot;
mod relay;
mod remote;
mod closing;
mod control;
mod dock;
mod documents;
mod faultlog;
mod files;
mod finder;
mod games_library;
mod http;
mod island;
mod live;
mod mail;
mod nova_live;
mod media;
mod plugins;
mod pronunciation;
mod replay;
mod reveal;
mod shell;
pub mod speech;
mod storage;
mod stream;
mod system;
mod backdrop;
mod online_voice;
mod performance;
mod reminders;
mod scan;
mod telemetry;
mod pulse;
mod startup_apps;
mod tidyup;
mod tts;
mod turnlog;
mod updates;
mod voice;
pub mod wake;
mod wallpaper;
mod windows_look;

use std::sync::atomic::Ordering;

use tauri::{Manager, WindowEvent};
use tauri_plugin_global_shortcut::ShortcutState;
use tauri_plugin_window_state::StateFlags;

/// `nova.exe --tidy-windows-temp`: clears Windows' temporary folder with the administrator
/// rights Windows gave this process, and ends (see `tidyup`).
pub const TIDY_ELEVATED_FLAG: &str = tidyup::ELEVATED_FLAG;

pub fn tidy_elevated() -> i32 {
    tidyup::elevated_main()
}

/// The arrow on shortcuts and the icons all accounts share need the same rights: this process
/// does the few jobs it knows by name, and ends (see `windows_look::icons`).
pub const WINDOWS_LOOK_ADMIN_FLAG: &str = windows_look::icons::ADMIN_FLAG;

pub fn windows_look_admin(jobs: &[String]) -> i32 {
    windows_look::icons::elevated_main(jobs)
}

/// `nova.exe --restore-windows`: the uninstaller asks for Windows as it was before NOVA (see
/// `windows_look::uninstall`).
pub const RESTORE_WINDOWS_FLAG: &str = windows_look::uninstall::FLAG;

pub fn restore_windows(args: &[String]) -> i32 {
    windows_look::uninstall::main(args)
}

/// `nova.exe --dock-guard <pid> <n>`: waits for that NOVA to end, then gives the taskbar and the
/// look of other programs' windows back if it left them changed (see `dock::guard`).
pub const DOCK_GUARD_FLAG: &str = dock::GUARD_FLAG;

pub fn dock_guard(pid: u32) {
    #[cfg(windows)]
    dock::guard::main(pid);
    let _ = pid;
}

/// `nova.exe --speech-probe <task>`: measures one speech model (see `speech::probe`).
pub fn speech_probe(request: &str) -> i32 {
    speech::probe::run(request)
}

/// `nova.exe --speech-helper <role>`: runs NOVA's speech models for the app (see `speech::helper`).
pub fn speech_helper() -> i32 {
    speech::helper::server::run()
}

pub fn run() {
    faultlog::watch_for_crashes();
    tauri::Builder::default()
        // A second launch focuses the running instance instead of opening another window.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| desktop::show_main_window(app)))
        .plugin(
            tauri_plugin_window_state::Builder::default()
                // Visibility is NOVA's decision (tray / background start), not a restored state.
                .with_state_flags(StateFlags::all() & !StateFlags::VISIBLE)
                // The assistant windows and the dock are placed by NOVA, relative to the screen
                // (the dock at the edge the user chose): a restored old place would be wrong.
                .with_denylist(&[assistant::PANEL_LABEL, island::ISLAND_LABEL, control::overlay::GUIDE_LABEL, dock::DOCK_LABEL])
                // The desktop's windows lie where their display is (one per display, by its name).
                .with_filter(|label| !desktop_layer::is_label(label))
                .build(),
        )
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, shortcut, event| {
                    if event.state == ShortcutState::Pressed {
                        // F9/F10 are only registered while NOVA asks something in a game.
                        if let Some(approved) = control::hud::answer_key(shortcut) {
                            control::hud::answer(app, approved);
                        } else {
                            assistant::on_shortcut(app);
                        }
                    }
                })
                .build(),
        )
        .manage(assistant::AssistantState::default())
        .manage(island::IslandState::default())
        .manage(agent::AgentState::default())
        .manage(mail::MailState::default())
        .manage(companion::CompanionState::default())
        .manage(finder::FinderState::default())
        .manage(voice::VoiceState::default())
        .manage(tts::TtsState::default())
        .manage(scan::ScanState::default())
        .manage(speech::SpeechState::default())
        .manage(wake::WakeState::default())
        .manage(wake::barge::BargeState::default())
        .manage(dock::DockState::default())
        .manage(desktop_layer::DesktopLayer::default())
        .manage(system::SystemMonitor::new())
        .manage(apps::AppCatalog::default())
        .manage(ai::ChatRequests::default())
        .manage(desktop::DesktopState::default())
        .manage(performance::PerformanceState::default())
        .manage(updates::PendingUpdate::default())
        .manage(telemetry::TelemetryState::default())
        .manage(plugins::PluginState::default())
        .manage(developer::DeveloperState::default())
        .manage(agent::play::PlayState::default())
        .manage(replay::ReplayState::default())
        .register_asynchronous_uri_scheme_protocol(plugins::SCHEME, |ctx, request, responder| {
            let app = ctx.app_handle().clone();
            tauri::async_runtime::spawn_blocking(move || responder.respond(plugins::serve(&app, &request)));
        })
        .setup(|app| {
            let database = match app.path().app_data_dir() {
                Ok(dir) => match std::fs::create_dir_all(&dir) {
                    Ok(()) => storage::Database::open(dir.join("nova.db")),
                    Err(e) => storage::Database::unavailable(format!("cannot create {}: {e}", dir.display())),
                },
                Err(e) => storage::Database::unavailable(format!("no app data directory: {e}")),
            };
            let close_to_tray = desktop::load_preferences(&database);
            let assistant_prefs = assistant::load_prefs(&database);
            let island_prefs = island::load_prefs(&database);
            let dock_prefs = dock::load_prefs(&database);
            let desktop_layer_prefs = desktop_layer::load_prefs(&database);
            agent::init(app.handle(), agent::load_prefs(&database));
            let finder_prefs = finder::load_prefs(&database);
            let wake_prefs = wake::load_prefs(&database);
            let speech_prefs = speech::load_prefs(&database);
            let performance_prefs = performance::load_prefs(&database);
            let pulse_enabled = pulse::load_enabled(&database);
            app.state::<desktop::DesktopState>().close_to_tray.store(close_to_tray, Ordering::Relaxed);
            faultlog::start(app.handle(), &database);
            app.manage(database);
            // Saved decisions first: creating the tray and the assistant's windows lets the
            // page's first questions through, and they must not get "nothing decided yet".
            telemetry::init(app.handle());
            replay::init(app.handle());
            desktop::create_tray(app.handle())?;
            app.handle().on_menu_event(assistant::on_menu_event);

            // Launched by "Start with Windows": stay in the background if closing the window
            // would (see `desktop::stays_in_background`; here the preferences aren't in place yet).
            let stays = close_to_tray || assistant_prefs.background || island_prefs.enabled || dock_prefs.enabled || desktop_layer_prefs.in_use();
            let background_start = stays && std::env::args().any(|arg| arg == desktop::BACKGROUND_FLAG);
            if background_start {
                if let Some(window) = app.get_webview_window("main") {
                    let _ = window.hide();
                    desktop::set_page_visible(&window, false);
                }
            }
            performance::init(app.handle(), performance_prefs);
            // The dock, the island and the desktop widgets appear together once each has drawn
            // (at most a few seconds on), not one after another; the taskbar goes with them.
            let surfaces: Vec<&'static str> = [(dock_prefs.enabled, reveal::DOCK), (island_prefs.enabled, reveal::ISLAND), (desktop_layer_prefs.in_use(), reveal::DESKTOP)]
                .into_iter()
                .filter_map(|(wanted, surface)| wanted.then_some(surface))
                .collect();
            reveal::arm(&surfaces);
            desktop::init(app.handle(), background_start);
            island::init(app.handle(), island_prefs);
            dock::init(app.handle(), dock_prefs);
            windows_look::icons::start(app.handle());
            windows_look::windows::start(app.handle());
            desktop_layer::init(app.handle(), desktop_layer_prefs);
            assistant::init(app.handle(), assistant_prefs);
            island::start(app.handle());
            finder::init(app.handle(), finder_prefs);
            speech::init(app.handle(), speech_prefs);
            wake::init(app.handle(), wake_prefs);
            capture::watch_foreground();
            agent::auto::start(app.handle());
            mail::start(app.handle());
            closing::init(app.handle());
            pulse::start(app.handle(), pulse_enabled);
            control::init(app.handle());
            companion::start(app.handle());
            remote::start(app.handle());
            agent::play::start(app.handle());
            #[cfg(debug_assertions)]
            plugins::install_dev_plugins(app.handle());
            Ok(())
        })
        .on_window_event(|window, event| match (window.label(), event) {
            ("main", WindowEvent::CloseRequested { api, .. }) => {
                // To the tray (hidden, and unless the user keeps it, ended a moment later), or NOVA quits.
                api.prevent_close();
                desktop::on_main_close_requested(window);
            }
            ("main", WindowEvent::Destroyed) => desktop::on_main_destroyed(window.app_handle()),
            // Minimized: stop rendering and polling until it's restored.
            ("main", WindowEvent::Resized(_)) => {
                if let (Ok(minimized), Some(main)) = (window.is_minimized(), window.app_handle().get_webview_window("main")) {
                    desktop::set_page_visible(&main, !minimized);
                }
            }
            (assistant::PANEL_LABEL, WindowEvent::CloseRequested { api, .. }) => {
                // Alt+F4 on the panel collapses it; the window is reused.
                api.prevent_close();
                assistant::request_collapse(window.app_handle());
            }
            (assistant::PANEL_LABEL, WindowEvent::Destroyed) => assistant::on_panel_destroyed(window.app_handle()),
            // The island goes away through its settings, and Windows doesn't get to move it.
            (island::ISLAND_LABEL, WindowEvent::CloseRequested { api, .. }) => api.prevent_close(),
            (island::ISLAND_LABEL, WindowEvent::Moved(position)) => island::on_moved(window.app_handle(), *position),
            (island::ISLAND_LABEL, WindowEvent::ScaleFactorChanged { .. }) => island::on_rescaled(window.app_handle()),
            _ => {}
        })
        .invoke_handler(tauri::generate_handler![
            system::system_info,
            system::system_snapshot,
            system::system_processes,
            system::system_network_interfaces,
            system::system_temperatures,
            system::storage_volumes,
            storage::storage_status,
            tidyup::tidy_scan,
            tidyup::tidy_clear,
            tidyup::tidy_set_autostart,
            pulse::pulse_get_enabled,
            pulse::pulse_set_enabled,
            tidyup::tidy_clear_windows_temp_elevated,
            tidyup::tidy_places,
            tidyup::tidy_place_add,
            tidyup::tidy_place_remove,
            tidyup::tidy_duplicates_start,
            tidyup::tidy_duplicates_status,
            tidyup::tidy_duplicates_cancel,
            tidyup::tidy_duplicates_remove,
            tidyup::tidy_preview,
            tidyup::tidy_show,
            tidyup::tidy_open_bin,
            tidyup::tidy_desktop_plan,
            tidyup::tidy_desktop_apply,
            tidyup::tidy_desktop_undo,
            tidyup::tidy_space_start,
            tidyup::tidy_space_status,
            tidyup::tidy_space_cancel,
            tidyup::tidy_space_folder,
            tidyup::tidy_regular_get,
            tidyup::tidy_regular_set,
            tidyup::tidy_regular_dismiss,
            storage::settings_get,
            storage::settings_set,
            storage::settings_delete,
            storage::dashboard_layouts_list,
            storage::dashboard_layout_save,
            storage::dashboard_layout_delete,
            storage::productivity_load,
            storage::project_save,
            storage::task_save,
            storage::note_save,
            storage::productivity_delete,
            storage::ai_conversations_list,
            storage::ai_conversation_messages,
            storage::ai_conversation_rename,
            storage::ai_conversation_delete,
            wallpaper::wallpaper_info,
            wallpaper::wallpaper_image,
            apps::apps_list,
            apps::app_icon,
            apps::app_launch,
            apps::app_shortcut_add,
            apps::app_shortcut_remove,
            media::media_state,
            media::media_artwork,
            media::media_app_icon,
            media::media_control,
            media::media_volume,
            media::media_volume_set,
            media::media_seek,
            media::media_mixer,
            media::media_mixer_set,
            media::media_outputs,
            media::media_output_set,
            media::media_lyrics,
            agent::everyday::media_sleep,
            agent::media_play,
            agent::auto::media_played,
            agent::auto::media_played_clear,
            agent::auto::automation_list,
            companion::companion_pair_decide,
            agent::auto::automation_run,
            agent::auto::automation_delete_routine,
            agent::auto::automation_delete_watcher,
            agent::auto::automation_save_routine,
            agent::auto::automation_set_enabled,
            agent::auto::automation_test,
            agent::memory::memory_list,
            agent::memory::memory_add,
            agent::memory::memory_delete,
            agent::memory::memory_update,
            agent::memory::memory_search,
            ai::ai_key_status,
            ai::ai_key_set,
            ai::ai_key_delete,
            ai::ai_models,
            ai::ai_chat,
            ai::ai_chat_cancel,
            live::weather_search,
            live::weather_forecast,
            live::news_fetch,
            live::open_url,
            files::files_known_folders,
            files::files_recent,
            files::files_list,
            files::files_search,
            files::files_open,
            files::files_reveal,
            desktop::desktop_set_close_to_tray,
            desktop::desktop_main_ready,
            performance::performance_status,
            performance::performance_configure,
            performance::performance_memory,
            assistant::assistant_panel_retire,
            desktop::autostart_get,
            desktop::autostart_set,
            updates::update_check,
            updates::update_install,
            assistant::assistant_status,
            assistant::assistant_configure,
            assistant::assistant_toggle,
            assistant::assistant_collapse,
            assistant::assistant_panel_hidden,
            assistant::assistant_panel_ready,
            assistant::assistant_dot_menu,
            assistant::assistant_open_main,
            assistant::assistant_appearance,
            agent::assistant_send,
            agent::assistant_prewarm,
            agent::assistant_cancel,
            agent::assistant_confirm,
            agent::assistant_reset,
            agent::assistant_capture_targets,
            agent::assistant_capture,
            agent::assistant_attach_file,
            agent::assistant_clear_attachments,
            agent::assistant_open_path,
            agent::assistant_agent_status,
            agent::assistant_agent_configure,
            agent::assistant_actions,
            agent::assistant_clear_history,
            finder::finder_status,
            finder::finder_pick_folder,
            finder::finder_add_standard_folders,
            finder::finder_add_all_drives,
            assistant::assistant_panel_pin,
            agent::everyday::assistant_timer_cancel,
            agent::everyday::assistant_power_cancel,
            finder::finder_remove_folder,
            finder::finder_set_content,
            finder::finder_reindex,
            finder::finder_search,
            voice::voice_listen,
            voice::voice_prepare,
            voice::voice_stop,
            voice::voice_open_settings,
            tts::tts_status,
            tts::tts_install,
            tts::tts_speak,
            tts::tts_cancel,
            tts::tts_stream,
            online_voice::online_voice_keys,
            online_voice::elevenlabs_key_set,
            online_voice::elevenlabs_key_delete,
            online_voice::elevenlabs_voices_list,
            online_voice::elevenlabs_account,
            online_voice::elevenlabs_library,
            online_voice::elevenlabs_add_voice,
            online_voice::elevenlabs_preview,
            online_voice::elevenlabs_try_voice,
            scan::scan_status,
            scan::scan_cancel,
            scan::scan_open_security,
            backdrop::backdrop_image_pick,
            backdrop::backdrop_image_load,
            assistant::assistant_headless_done,
            wake::wake_status,
            wake::wake_configure,
            wake::wake_test,
            wake::wake_set_speaking,
            wake::barge::wake_output_device,
            turnlog::voice_report_turn,
            speech::speech_status,
            speech::speech_configure,
            speech::speech_install,
            speech::speech_remove,
            speech::speech_warm,
            speech::speech_benchmark,
            speech::setup::speech_setup,
            speech::setup::speech_prepare,
            speech::setup::speech_prepare_cancel,
            pronunciation::pronunciation_list,
            pronunciation::pronunciation_save,
            pronunciation::pronunciation_delete,
            pronunciation::pronunciation_listen,
            pronunciation::pronunciation_preview,
            replay::replay_status,
            replay::replay_configure,
            replay::replay_install,
            replay::replay_open_folder,
            replay::replay_discord_set,
            discord::discord_bot_status,
            discord::discord_chat_set,
            discord::discord_bot_set,
            discord::discord_bot_check,
            discord_shot::discord_shot_options,
            discord_shot::discord_shot_take,
            discord_shot::discord_shot_current,
            discord_shot::discord_shot_drop,
            discord_shot::discord_shot_send,
            discord_shot::discord_shot_check,
            discord_shot::dock_discord_shot,
            discord_shot::discord_shot_edit_asked,
            devkey::dev_key_status,
            devkey::dev_key_set,
            relay::relay_status,
            relay::relay_set,
            relay::relay_check,
            relay::relay_channels,
            relay::relay_link,
            relay::relay_unlink,
            relay::relay_aliases_set,
            remote::remote_status,
            control::control_status,
            control::control_configure,
            control::control_stop,
            control::minecraft_install,
            control::minecraft_add_folder,
            control::minecraft_remove_folder,
            control::control_allow_server,
            control::overlay::guide_ready,
            remote::remote_configure,
            remote::remote_wol_check,
            remote::remote_wake_key,
            remote::remote_wake_forget,
            closing::closing_status,
            closing::closing_configure,
            closing::closing_delete,
            closing::closing_clear,
            telemetry::telemetry_status,
            telemetry::telemetry_decide,
            telemetry::telemetry_track,
            telemetry::telemetry_recent,
            telemetry::telemetry_set_name,
            plugins::plugins_list,
            plugins::plugins_pick,
            plugins::plugins_catalog,
            plugins::plugins_catalog_install,
            plugins::plugins_install_confirm,
            plugins::plugins_install_cancel,
            plugins::plugins_uninstall,
            plugins::plugins_set_enabled,
            plugins::plugins_set_permission,
            plugins::plugin_call,
            plugins::plugin_report_crash,
            island::island_ready,
            island::island_resize,
            island::island_meter,
            island::island_call_action,
            island::island_listen,
            island::island_send,
            nova_live::nova_live_start,
            nova_live::nova_live_stop,
            nova_live::nova_live_status,
            faultlog::fault_log_status,
            faultlog::fault_log_set,
            faultlog::fault_log_show,
            island::island_nova,
            island::island_shown,
            island::island_status,
            island::island_configure,
            island::island_preview,
            island::island_open_apps,
            desktop_layer::desktop_layer_status,
            desktop_layer::desktop_layer_switch,
            desktop_layer::desktop_layer_arrange,
            desktop_layer::desktop_layer_step,
            desktop_layer::desktop_layer_edit,
            desktop_layer::desktop_layer_preview,
            desktop_layer::desktop_layer_bounds,
            desktop_layer::desktop_layer_keyboard,
            desktop_layer::desktop_layer_wall,
            desktop_layer::desktop_layer_wall_image,
            desktop_layer::desktop_layer_pc,
            dock::dock_status,
            dock::dock_configure,
            dock::dock_apps,
            dock::dock_ready,
            dock::dock_bounds,
            dock::dock_launch,
            dock::dock_start,
            dock::dock_search,
            dock::dock_peek,
            dock::dock_recover,
            dock::dock_preview,
            dock::dock_mode,
            dock::dock_reorder,
            dock::dock_pin,
            dock::dock_arranged,
            dock::dock_pins_reset,
            dock::dock_new_window,
            dock::dock_close_app,
            dock::dock_system_open,
            dock::dock_shelf,
            dock::dock_shelf_open,
            dock::dock_customize,
            dock::dock_widgets_set,
            dock::dock_widget_data,
            dock::dock_keyboard,
            dock::dock_edit,
            dock::dock_find,
            dock::dock_find_open,
            dock::find::dock_find_home,
            dock::find::dock_find_icons,
            dock::find::dock_find_pin,
            dock::find::dock_find_power,
            games_library::games_library,
            games_library::games_art,
            games_library::games_launch,
            games_library::games_running,
            agent::design::design_ask,
            agent::design::design_wish_take,
            mail::commands::mail_status,
            mail::commands::mail_check_bridge,
            mail::commands::mail_account_add,
            mail::commands::mail_account_update,
            mail::commands::mail_account_remove,
            mail::commands::mail_settings_set,
            mail::commands::mail_open_help,
            mail::commands::mail_list,
            mail::commands::mail_search,
            mail::commands::mail_open,
            mail::commands::mail_mark,
            mail::commands::mail_move,
            mail::commands::mail_move_undo,
            mail::commands::mail_attachment_save,
            mail::commands::mail_attachment_show,
            mail::commands::mail_open_link,
            mail::commands::mail_drafts,
            mail::commands::mail_draft_save,
            mail::commands::mail_draft_close,
            mail::commands::mail_draft_delete,
            mail::commands::mail_reply,
            mail::commands::mail_send_preview,
            mail::commands::mail_send,
            mail::commands::mail_send_undo,
            mail::commands::mail_outbox,
            mail::commands::mail_show_take,
            mail::commands::mail_widget,
            mail::commands::mail_show,
            agent::mail::mail_summarize,
            agent::mail::mail_summarize_unread,
            agent::mail::mail_write,
            agent::mail::mail_ai_cancel,
            windows_look::windows_look_status,
            windows_look::windows_look_restore_all,
            windows_look::icons::commands::windows_desktop_scan,
            windows_look::icons::commands::windows_desktop_pictures,
            windows_look::icons::commands::windows_icons_apply,
            windows_look::icons::commands::windows_icons_restore,
            windows_look::icons::commands::windows_icons_auto,
            windows_look::icons::commands::windows_arrows_set,
            windows_look::icons::commands::windows_explorer_restart,
            windows_look::folders::commands::windows_folders_pictures,
            windows_look::folders::commands::windows_folders_apply,
            windows_look::folders::commands::windows_folders_restore,
            windows_look::taskbar::windows_taskbar_state,
            windows_look::taskbar::windows_taskbar_set,
            windows_look::taskbar::windows_taskbar_restore,
            windows_look::taskbar::windows_taskbar_restart,
            windows_look::taskbar::windows_taskbar_open,
            windows_look::windows::windows_frames_state,
            windows_look::windows::windows_frames_set,
            windows_look::windows::windows_frames_restore,
            windows_look::windows::windows_frames_open,
            games_library::games_favourite,
            dock::dock_tool,
            dock::dock_clipboard,
            dock::dock_clipboard_act,
            dock::dock_present,
            dock::dock_alert,
            dock::nova_link::dock_nova_ask,
            dock::nova_link::dock_nova_open,
            dock::claude_usage::dock_claude_usage,
            dock::claude_usage::dock_app_open,
            dock::claude_usage::dock_app_lookup,
            dock::claude_usage::dock_whatsapp_open,
            dock::claude_usage::dock_discord_open,
            dock::steam::dock_steam_library,
            dock::steam::dock_steam_play,
            dock::steam::dock_steam_open,
            dock::tray::dock_tray,
            dock::tray::dock_tray_click,
            dock::dock_show_desktop,
            dock::previews::dock_windows_of,
            dock::previews::dock_preview_show,
            dock::previews::dock_preview_hide,
            dock::previews::dock_window_focus,
            dock::previews::dock_window_close,
            dock::extras::dock_extras_privacy,
            dock::extras::dock_extras_mic,
            dock::extras::dock_extras_pc,
            dock::extras::dock_extras_power,
            dock::extras::dock_extras_page,
            dock::extras::dock_extras_screens,
            dock::extras::dock_extras_brightness,
            dock::extras::dock_extras_shots,
            dock::extras::dock_extras_shot,
            dock::extras::dock_extras_folders,
            dock::extras::dock_extras_folder_open,
            dock::extras::dock_extras_folder_pick,
            dock::extras::dock_extras_game,
            dock::extras::dock_extras_qr,
            dock::ping::dock_ping,
            dock::procs::dock_process_end,
            dock::procs::dock_gpu_sensors,
        ])
        .build(tauri::generate_context!())
        .expect("error while running NOVA")
        .run(|app, event| {
            // With the main window closed for real, no window may be left (no island):
            // NOVA still stays in the tray if that is what closing means.
            if let tauri::RunEvent::ExitRequested { code: None, api, .. } = event {
                if desktop::stays_in_background(app) {
                    api.prevent_exit();
                }
            } else if let tauri::RunEvent::Exit = event {
                let_go(app);
            }
        });
}

/// NOVA ends, or an installer is about to end it: Windows gets back what is only NOVA's while it
/// runs. The taskbar comes back before NOVA is gone.
fn let_go<R: tauri::Runtime>(app: &tauri::AppHandle<R>) {
    // In the middle of a stroke the mouse button would stay pressed, for every program after her.
    control::input::stop("NOVA wird beendet.");
    pulse::shutdown(app);
    desktop_layer::shutdown(app);
    windows_look::windows::shutdown(app);
    dock::shutdown(app);
}

/// NOVA didn't end after all.
fn take_up_again<R: tauri::Runtime>(app: &tauri::AppHandle<R>) {
    dock::resume(app);
    desktop_layer::resume(app);
    windows_look::windows::start(app);
}

#[cfg(test)]
mod tests {
    /// The command names between two markers in a source file, without paths.
    fn names_between<'a>(source: &'a str, start: &str, end: &str) -> Vec<&'a str> {
        let list = source.split_once(start).expect("start marker").1.split_once(end).expect("end marker").0;
        list.split(',').map(|item| item.trim().trim_matches('"')).map(|item| item.rsplit("::").next().unwrap_or(item)).filter(|item| !item.is_empty()).collect()
    }

    /// Tauri refuses a command that isn't declared and allowed for a window, but
    /// only in the real app: tests and the browser preview never get that far.
    #[test]
    fn every_command_is_declared_and_allowed_for_a_window() {
        let lib = include_str!("lib.rs");
        let build = include_str!("../build.rs");
        let main = include_str!("../capabilities/default.json");
        let assistant = include_str!("../capabilities/assistant.json");
        let island = include_str!("../capabilities/island.json");
        let guide = include_str!("../capabilities/guide.json");
        let dock = include_str!("../capabilities/dock.json");
        let desktop = include_str!("../capabilities/desktop.json");
        // Split here so this test doesn't find its own markers first.
        let handlers = names_between(lib, concat!("generate_handler", "!["), "])");
        let declared = names_between(build, "commands(&[", "])");
        assert!(handlers.len() > 100, "found only {}", handlers.len());
        for command in &handlers {
            assert!(declared.contains(command), "{command} is missing from build.rs");
            let permission = format!("\"allow-{}\"", command.replace('_', "-"));
            assert!(main.contains(&permission) || assistant.contains(&permission) || island.contains(&permission) || guide.contains(&permission) || dock.contains(&permission) || desktop.contains(&permission), "{command} is allowed in no capability file");
        }
        for command in &declared {
            assert!(handlers.contains(command), "build.rs declares {command}, which doesn't exist");
        }
    }
}
