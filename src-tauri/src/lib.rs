//! Ake 桌面壳：把 shell 命令转成 `ake-core` 调用，把 core 事件转成前端 Channel 消息。
//! 壳层只做转发，业务逻辑一律在 core 里——GUI 出问题不影响 CLI。

mod commands;

use commands::AppState;

pub fn run() {
    // 数据根迁移/建目录放在这里：只做一次，且不藏在路径函数里。
    let _ = ake_core::paths::prepare();

    tauri::Builder::default()
        // 单实例插件必须最先注册：第二次启动只把已有窗口唤到前面。
        .plugin(tauri_plugin_single_instance::init(|app, _argv, _cwd| {
            use tauri::Manager;
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.show();
                let _ = w.unminimize();
                let _ = w.set_focus();
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .manage(AppState::default())
        .invoke_handler(tauri::generate_handler![
            commands::doctor,
            commands::validate_project,
            commands::build,
            commands::cancel_build,
            commands::default_artifact_dir,
            commands::list_projects,
            commands::save_project,
            commands::delete_project,
            commands::create_project,
            commands::pick_directory,
            commands::pick_file,
            commands::inject_presets,
            commands::load_settings,
            commands::save_settings,
            commands::app_info,
            commands::build_gates,
            commands::list_builds,
            commands::delete_build,
            commands::list_artifacts,
            commands::reveal_path,
            commands::adb_devices,
            commands::adb_install,
            commands::emulator_avds,
            commands::boot_emulator,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Ake");
}
