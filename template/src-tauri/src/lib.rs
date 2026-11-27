fn builder() -> tauri::Builder<tauri::Wry> {
    #[allow(unused_mut)]
    let mut builder = tauri::Builder::default();

    // single-instance 是桌面专属插件：移动端没有 `init`，必须用 cfg 关掉，
    // 否则 Android 构建会在编译期报 `not found in tauri_plugin_single_instance`。
    #[cfg(all(feature = "single-instance", desktop))]
    {
        builder = builder.plugin(tauri_plugin_single_instance::init(|_app, _argv, _cwd| {}));
    }

    builder
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    builder()
        .run(tauri::generate_context!())
        .expect("error while running the application");
}
