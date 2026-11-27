use ake_core::adb::{self, Device, InstallOutcome};
use ake_core::artifacts::{self, Artifact};
use ake_core::build::{self, Ctx};
use ake_core::doctor::{Check, DoctorCtx};
use ake_core::model::{Project, Target};
use ake_core::history::BuildRecord;
use ake_core::runner::Canceller;
use ake_core::settings::Settings;
use ake_core::store::Store;
use serde::Serialize;
use std::path::PathBuf;
use std::sync::Mutex;
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager, State};

/// 受管 tauri-cli 版本，与构建期校验保持一致。
const TAURI_CLI_VERSION: &str = "2.12.6";

#[derive(Default)]
pub struct AppState {
    canceller: Mutex<Option<Canceller>>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum BuildEvent {
    Stage { name: String },
    Line { text: String },
    Done { code: i32, dir: String, artifacts: Vec<String> },
}

#[derive(Serialize)]
pub struct BuildSummary {
    pub code: i32,
    pub dir: String,
    pub artifacts: Vec<String>,
    pub copied: Vec<String>,
    /// 这次构建的日志文件；写不出来时为 `None`。
    pub log: Option<String>,
}

/// 数据根：`%LOCALAPPDATA%\Ake\data`（与安装目录分开，见 `ake_core::paths`）。
fn data_dir() -> PathBuf {
    ake_core::paths::data_root()
}

/// 随安装包分发的 sidecar 名称（`externalBin` 会在打包时去掉 target triple 后缀）。
const SIDECAR_NAME: &str = "cargo-tauri.exe";

/// 受管 toolchain 里的 `cargo-tauri.exe`：开发期与没打 sidecar 的旧安装包用它。
fn managed_tauri_bin() -> PathBuf {
    data_dir()
        .join("toolchain")
        .join("tauri-cli")
        .join(TAURI_CLI_VERSION)
        .join(SIDECAR_NAME)
}

/// 优先用 Ake.exe 同目录的 sidecar（安装后自带，不依赖 `%LOCALAPPDATA%` 里的下载副本）；
/// 开发期 `target/debug` 没有它，退回受管 toolchain。
fn resolve_tauri_bin(exe_dir: Option<&std::path::Path>, managed: PathBuf) -> PathBuf {
    if let Some(dir) = exe_dir {
        let sidecar = dir.join(SIDECAR_NAME);
        if sidecar.is_file() {
            return sidecar;
        }
    }
    managed
}

fn tauri_bin() -> PathBuf {
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(std::path::Path::to_path_buf));
    resolve_tauri_bin(exe_dir.as_deref(), managed_tauri_bin())
}

/// 打包进安装包时模板在 resource 目录；开发期用仓库里的 `template/`。
fn template_dir(app: &AppHandle) -> PathBuf {
    if let Ok(res) = app.path().resource_dir() {
        let p = res.join("template");
        if p.is_dir() {
            return p;
        }
    }
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../template")
}

fn ctx(app: &AppHandle) -> Ctx {
    let settings = Settings::load();
    Ctx {
        template: template_dir(app),
        tauri_bin: tauri_bin(),
        build_root: data_dir().join("builds"),
        // 共享编译产物：没有它每个项目都要重编 500 个 crate。
        cache_target: Some(data_dir().join("cache").join("target")),
        data_root: data_dir(),
        gradle_home: Some(data_dir().join("cache").join("gradle")),
        artifact_dir: settings.artifact_dir(),
    }
}

#[tauri::command]
pub async fn doctor(app: AppHandle) -> Result<Vec<Check>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        ake_core::doctor::run(&DoctorCtx { tauri_bin: tauri_bin_for(&app) })
    })
    .await
    .map_err(|e| e.to_string())
}

fn tauri_bin_for(_app: &AppHandle) -> PathBuf {
    tauri_bin()
}

#[tauri::command]
pub fn validate_project(project: Project) -> Result<(), String> {
    project.validate().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn default_artifact_dir() -> String {
    Settings::load()
        .artifact_dir()
        .unwrap_or_else(build::default_artifact_dir)
        .to_string_lossy()
        .to_string()
}

#[tauri::command]
pub async fn build(
    app: AppHandle,
    state: State<'_, AppState>,
    project: Project,
    target: String,
    on_event: Channel<BuildEvent>,
) -> Result<BuildSummary, String> {
    let target = Target::parse(&target).ok_or_else(|| format!("未知目标：{target}"))?;
    let ctx = ctx(&app);
    let settings = Settings::load();
    let opts = settings.prepare_options();
    let canceller = Canceller::new();
    *state.canceller.lock().map_err(|e| e.to_string())? = Some(canceller.clone());

    let data = data_dir();
    let log_keep = settings.log_keep;
    let events = on_event.clone();

    // 日志 + 历史 + 裁剪都在 core 的 job 里；CLI 走同一条路，两边不会漂。
    let finished = tauri::async_runtime::spawn_blocking(move || {
        let mut stage = |name: &str| {
            let _ = events.send(BuildEvent::Stage { name: name.into() });
        };
        let mut line = |text: String| {
            let _ = events.send(BuildEvent::Line { text });
        };
        ake_core::job::run(
            ake_core::job::Job {
                ctx: &ctx,
                project: &project,
                target,
                opts: &opts,
                canceller: &canceller,
                data: &data,
                log_keep,
            },
            ake_core::job::Events { stage: &mut stage, line: &mut line },
        )
    })
    .await
    .map_err(|e| e.to_string())?;

    match finished.report {
        Ok(report) => {
            let dir = report.dir.display().to_string();
            let artifacts: Vec<String> =
                report.artifacts.iter().map(|p| p.display().to_string()).collect();
            let copied: Vec<String> =
                report.copied.iter().map(|p| p.display().to_string()).collect();
            let _ = on_event.send(BuildEvent::Done {
                code: report.code,
                dir: dir.clone(),
                artifacts: artifacts.clone(),
            });
            if report.code != 0 {
                return Err(format!(
                    "构建失败，退出码 {}（日志：{}）",
                    report.code,
                    finished.record.log.clone().unwrap_or_default()
                ));
            }
            Ok(BuildSummary { code: report.code, dir, artifacts, copied, log: finished.record.log })
        }
        Err(e) => Err(e.to_string()),
    }
}

#[tauri::command]
pub fn list_builds(project: Project, limit: Option<usize>) -> Vec<BuildRecord> {
    ake_core::history::list(data_dir().as_path(), &project.crate_slug(), limit.unwrap_or(50))
}

/// 删除一条构建历史：记录 json 与同名日志一起删（条目不存在也算成功）。
#[tauri::command]
pub fn delete_build(project: Project, target: String, started: u64) -> Result<(), String> {
    ake_core::history::remove(&data_dir(), &project.crate_slug(), &target, started)
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn cancel_build(state: State<'_, AppState>) -> Result<(), String> {
    if let Some(c) = state.canceller.lock().map_err(|e| e.to_string())?.as_ref() {
        c.cancel();
    }
    Ok(())
}

fn store() -> Store {
    Store::new(Store::default_root())
}

#[tauri::command]
pub fn list_projects() -> Vec<Project> {
    store().list()
}

#[tauri::command]
pub fn save_project(project: Project) -> Result<(), String> {
    store().save(&project).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn delete_project(id: String) -> Result<(), String> {
    store().delete(&id).map_err(|e| e.to_string())
}

/// 从已有前端目录新建项目。
#[tauri::command]
pub fn create_project(source_dir: String) -> Result<Project, String> {
    let project = Project::from_source_dir(std::path::Path::new(&source_dir))
        .map_err(|e| e.to_string())?;
    store().save(&project).map_err(|e| e.to_string())?;
    Ok(project)
}

/// 选目录（Rust 侧弹框，前端不用引 dialog 的 JS 包）。
#[tauri::command]
pub async fn pick_directory(app: AppHandle) -> Option<String> {
    use tauri_plugin_dialog::DialogExt;
    app.dialog()
        .file()
        .blocking_pick_folder()
        .map(|p| p.to_string())
}

/// 选文件。`filters` 是扩展名白名单（如 `["png"]`），空 = 不过滤。
#[tauri::command]
pub async fn pick_file(
    app: AppHandle,
    filters: Option<Vec<String>>,
    title: Option<String>,
) -> Option<String> {
    use tauri_plugin_dialog::DialogExt;
    let mut dialog = app.dialog().file();
    if let Some(t) = title {
        dialog = dialog.set_title(t);
    }
    if let Some(exts) = filters.filter(|v| !v.is_empty()) {
        let refs: Vec<&str> = exts.iter().map(String::as_str).collect();
        dialog = dialog.add_filter("可选文件", &refs);
    }
    dialog.blocking_pick_file().map(|p| p.to_string())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InjectPresetInfo {
    pub id: String,
    pub label: String,
    /// true = CSS 片段，false = JS 片段。
    pub css: bool,
}

/// 预设目录由 core 提供，前端不复制文案/代码，避免两边漂移。
#[tauri::command]
pub fn inject_presets() -> Vec<InjectPresetInfo> {
    ake_core::model::INJECT_PRESETS
        .iter()
        .map(|p| InjectPresetInfo {
            id: p.id.to_string(),
            label: p.label.to_string(),
            css: p.css,
        })
        .collect()
}

#[tauri::command]
pub fn load_settings() -> Settings {
    Settings::load()
}

/// 保存设置并回传归一化后的副本（前端据此把输入框改成实际落盘值）。
#[tauri::command]
pub fn save_settings(settings: Settings) -> Result<Settings, String> {
    let mut s = settings;
    s.normalize();
    s.validate().map_err(|e| e.to_string())?;
    s.save().map_err(|e| e.to_string())?;
    Ok(s)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    pub data_root: String,
    pub build_root: String,
    pub log_dir: String,
    /// 实际使用的 `cargo-tauri.exe` 路径——必须让用户看见，才知道用的哪份。
    pub tauri_bin: String,
    pub tauri_version: String,
    /// true = 用的是随安装包分发的 sidecar；false = `%LOCALAPPDATA%` 里的受管副本。
    pub tauri_bundled: bool,
}

#[tauri::command]
pub fn app_info() -> AppInfo {
    let bin = tauri_bin();
    let bundled = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join(SIDECAR_NAME).is_file()))
        .unwrap_or(false);
    AppInfo {
        data_root: data_dir().display().to_string(),
        build_root: data_dir().join("builds").display().to_string(),
        log_dir: ake_core::history::root(&data_dir()).display().to_string(),
        tauri_bin: bin.display().to_string(),
        tauri_version: TAURI_CLI_VERSION.to_string(),
        tauri_bundled: bundled,
    }
}

#[derive(Serialize)]
pub struct Gates {
    pub windows: Vec<Check>,
    pub android: Vec<Check>,
}

/// 一次体检拆成两套门禁：目标页与构建前检查都用它，避免重复跑 doctor。
#[tauri::command]
pub async fn build_gates(app: AppHandle) -> Result<Gates, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let (windows, android) = build::gates(&ctx(&app));
        Gates { windows, android }
    })
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn list_artifacts(dir: String) -> Vec<Artifact> {
    artifacts::scan(std::path::Path::new(&dir))
}

/// 打开路径：文件用资源管理器选中它，目录直接打开。`explorer /select` 对单个
/// argv 接受带空格的路径。
#[tauri::command]
pub fn reveal_path(path: String) -> Result<(), String> {
    let p = PathBuf::from(&path);
    // 目录（日志/构建根）可能还没建过；给个空目录比报错有用。
    if !p.exists() && p.extension().is_none() {
        std::fs::create_dir_all(&p).map_err(|e| format!("创建目录失败：{e}"))?;
    }
    if !p.exists() {
        return Err(format!("路径不存在：{path}"));
    }
    #[cfg(windows)]
    {
        let arg = if p.is_dir() {
            build::win_path(&p)
        } else {
            format!("/select,{}", build::win_path(&p))
        };
        std::process::Command::new("explorer.exe")
            .arg(arg)
            .spawn()
            .map_err(|e| format!("无法打开资源管理器：{e}"))?;
        Ok(())
    }
    #[cfg(not(windows))]
    {
        Err("当前平台未实现".into())
    }
}

/// 列已连接设备。没装 SDK / 没连设备都返回空列表，UI 负责提示，不弹错误框。
#[tauri::command]
pub async fn adb_devices() -> Result<Vec<Device>, String> {
    tauri::async_runtime::spawn_blocking(|| {
        let Some(adb) = ake_core::adb::adb_path() else {
            return Err("未找到 adb：需要 ANDROID_HOME 下的 platform-tools".to_string());
        };
        ake_core::adb::devices(&adb).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn adb_install(apk: String, serial: Option<String>) -> Result<InstallOutcome, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let adb = ake_core::adb::adb_path()
            .ok_or_else(|| "未找到 adb：需要 ANDROID_HOME 下的 platform-tools".to_string())?;
        adb::install(&adb, std::path::Path::new(&apk), serial.as_deref())
            .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn emulator_avds() -> Result<Vec<String>, String> {
    tauri::async_runtime::spawn_blocking(|| {
        let emulator = adb::emulator_path()
            .ok_or_else(|| "未找到模拟器：需要 Android SDK 的 emulator 组件".to_string())?;
        adb::list_avds(&emulator).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

/// 启动（或复用）虚拟机并等到系统起好，返回可安装的 serial。
#[tauri::command]
pub async fn boot_emulator(avd: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let adb = adb::adb_path().ok_or_else(|| "未找到 adb".to_string())?;
        let emulator = adb::emulator_path().ok_or_else(|| "未找到 Android 模拟器组件".to_string())?;
        adb::ensure_emulator(&adb, &emulator, &avd, std::time::Duration::from_secs(300))
            .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    /// sidecar 与受管副本同时存在时必须选 sidecar——安装后的 Ake 不能偷偷用
    /// `%LOCALAPPDATA%` 里的旧下载。
    #[test]
    fn prefers_bundled_sidecar() {
        let root = std::env::temp_dir().join(format!("ake-sidecar-{}", std::process::id()));
        let app_dir = root.join("app");
        std::fs::create_dir_all(&app_dir).unwrap();
        let sidecar = app_dir.join(SIDECAR_NAME);
        std::fs::write(&sidecar, b"fake").unwrap();
        let managed = root.join("managed").join(SIDECAR_NAME);

        assert_eq!(resolve_tauri_bin(Some(&app_dir), managed.clone()), sidecar);
        // 没有 sidecar 的目录（开发期 target/debug）退回受管副本。
        let empty = root.join("empty");
        std::fs::create_dir_all(&empty).unwrap();
        assert_eq!(resolve_tauri_bin(Some(&empty), managed.clone()), managed);
        assert_eq!(resolve_tauri_bin(None, managed.clone()), managed);

        let _ = std::fs::remove_dir_all(&root);
    }
}

