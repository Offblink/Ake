use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// 构建目标。iOS/macOS 有意不实现：Tauri 要求 macOS + Xcode + 开发者账号签名。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Target {
    Windows,
    Android,
}

impl Target {
    pub const ALL: [Target; 2] = [Target::Windows, Target::Android];

    pub fn slug(self) -> &'static str {
        match self {
            Target::Windows => "windows",
            Target::Android => "android",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Target::Windows => "Windows",
            Target::Android => "Android",
        }
    }

    pub fn parse(s: &str) -> Option<Target> {
        match s.trim().to_ascii_lowercase().as_str() {
            "windows" | "win" | "desktop" => Some(Target::Windows),
            "android" | "apk" => Some(Target::Android),
            _ => None,
        }
    }
}

fn default_true() -> bool {
    true
}

fn default_width() -> u32 {
    1200
}

fn default_height() -> u32 {
    800
}

fn default_version() -> String {
    "0.1.0".into()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowConf {
    #[serde(default = "default_width")]
    pub width: u32,
    #[serde(default = "default_height")]
    pub height: u32,
    #[serde(default = "default_true")]
    pub resizable: bool,
    #[serde(default = "default_true")]
    pub decorations: bool,
    #[serde(default)]
    pub transparent: bool,
}

impl Default for WindowConf {
    fn default() -> Self {
        Self {
            width: default_width(),
            height: default_height(),
            resizable: true,
            decorations: true,
            transparent: false,
        }
    }
}

/// 构建前命令：在用户源目录里跑，例如 `pnpm build`。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreBuild {
    #[serde(default)]
    pub enabled: bool,
    pub command: String,
    /// 缺省时用 `project.source_dir` 的父目录。
    #[serde(default)]
    pub cwd: Option<PathBuf>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AndroidConf {
    /// `apk` 或 `aab`
    #[serde(default = "default_android_output")]
    pub output: String,
    #[serde(default)]
    pub keystore_profile: Option<String>,
    /// 要编的 ABI。默认只编 arm64——四种全编等于把 LTO 链接重复四次，
    /// 手机端 99% 用不上 x86/x86_64。
    #[serde(default = "default_abis")]
    pub abis: Vec<String>,
}

fn default_abis() -> Vec<String> {
    vec!["aarch64".into()]
}

/// tauri-cli 接受的 ABI 名。
pub const ANDROID_ABIS: [&str; 4] = ["aarch64", "armv7", "i686", "x86_64"];

fn default_android_output() -> String {
    "apk".into()
}

impl Default for AndroidConf {
    fn default() -> Self {
        Self {
            output: default_android_output(),
            keystore_profile: None,
            abis: default_abis(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowsConf {
    /// 打包格式。msi 由 WiX 生成，比 nsis 慢一个数量级，默认不出。
    #[serde(default = "default_win_bundles")]
    pub bundles: Vec<String>,
}

fn default_win_bundles() -> Vec<String> {
    vec!["nsis".into()]
}

impl Default for WindowsConf {
    fn default() -> Self {
        Self { bundles: default_win_bundles() }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TargetsConf {
    #[serde(default)]
    pub android: AndroidConf,
    #[serde(default)]
    pub windows: WindowsConf,
}

fn default_capabilities() -> Vec<String> {
    vec!["core:default".into()]
}

/// 注入到打包产物 `dist/index.html` 的 JS/CSS（只改工作区副本）。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InjectConf {
    #[serde(default)]
    pub js: String,
    #[serde(default)]
    pub css: String,
    /// 预设片段 id（见 `INJECT_PRESETS`）。存 id 不存代码：改预设文案/实现后
    /// 老项目跟着更新，也不用担心用户把预设文本改坏。
    #[serde(default)]
    pub presets: Vec<String>,
}

/// 一项开箱即用的注入修饰。
pub struct InjectPreset {
    pub id: &'static str,
    pub label: &'static str,
    /// true = 写进 CSS，false = 写进 JS。
    pub css: bool,
    pub code: &'static str,
}

/// 桌面壳常见需求：网页是按浏览器写的，这几项把浏览器行为关掉。
pub const INJECT_PRESETS: [InjectPreset; 5] = [
    InjectPreset {
        id: "no-context-menu",
        label: "禁用右键菜单",
        css: false,
        code: "window.addEventListener('contextmenu', (e) => e.preventDefault());",
    },
    InjectPreset {
        id: "no-file-drop",
        label: "拦截拖入文件",
        css: false,
        code: "for (const t of ['dragover', 'drop']) document.addEventListener(t, (e) => e.preventDefault());",
    },
    InjectPreset {
        id: "no-zoom",
        label: "禁用 Ctrl 缩放",
        css: false,
        code: "addEventListener('wheel', (e) => { if (e.ctrlKey) e.preventDefault(); }, { passive: false });\naddEventListener('keydown', (e) => {\n  if ((e.ctrlKey || e.metaKey) && ['+', '=', '-', '0'].includes(e.key)) e.preventDefault();\n});",
    },
    InjectPreset {
        id: "no-select",
        label: "禁用文本选择",
        css: true,
        code: "* { user-select: none }\ninput, textarea, [contenteditable] { user-select: text }",
    },
    InjectPreset {
        id: "hide-scrollbar",
        label: "隐藏滚动条",
        css: true,
        code: "::-webkit-scrollbar { width: 0; height: 0 }",
    },
];

pub fn inject_preset(id: &str) -> Option<&'static InjectPreset> {
    INJECT_PRESETS.iter().find(|p| p.id == id)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Project {
    pub id: String,
    /// 展示名，进 `productName` 与窗口标题。
    pub name: String,
    /// 反向域名标识，如 `com.offblink.myapp`。
    pub identifier: String,
    #[serde(default = "default_version")]
    pub version: String,
    /// 前端目录（含 index.html）。
    pub source_dir: PathBuf,
    #[serde(default)]
    pub pre_build: PreBuild,
    /// 1024×1024 PNG。
    #[serde(default)]
    pub icon_source: Option<PathBuf>,
    #[serde(default)]
    pub window: WindowConf,
    /// capabilities 白名单枚举，不是自由文本。
    #[serde(default = "default_capabilities")]
    pub capabilities: Vec<String>,
    #[serde(default)]
    pub single_instance: bool,
    #[serde(default)]
    pub inject: InjectConf,
    #[serde(default)]
    pub artifact_dir: Option<PathBuf>,
    #[serde(default)]
    pub targets: TargetsConf,
}

#[derive(Debug, thiserror::Error)]
pub enum ProjectError {
    #[error("应用名不能为空")]
    EmptyName,
    #[error("应用名不能包含引号或控制字符：{0}")]
    InvalidName(String),
    #[error("identifier 不合法：{0}（需 ≥2 段、每段以字母开头、只允许小写字母/数字/下划线）")]
    InvalidIdentifier(String),
    #[error("版本号不合法：{0}（需要 x.y.z）")]
    InvalidVersion(String),
    #[error("前端目录不存在：{0}")]
    MissingSource(String),
    #[error("前端目录里没有 index.html：{0}")]
    MissingIndex(String),
    #[error("图标必须是 1024×1024 PNG：{0}")]
    InvalidIcon(String),
}

impl Project {
    /// 保存时校验，而不是构建时——错误早暴露。
    pub fn validate(&self) -> Result<(), ProjectError> {
        if self.name.trim().is_empty() {
            return Err(ProjectError::EmptyName);
        }
        if self.name.chars().any(|c| c == '"' || c.is_control()) {
            return Err(ProjectError::InvalidName(self.name.clone()));
        }
        validate_identifier(&self.identifier)?;
        if !is_semver_like(&self.version) {
            return Err(ProjectError::InvalidVersion(self.version.clone()));
        }
        if !self.source_dir.is_dir() {
            return Err(ProjectError::MissingSource(display(&self.source_dir)));
        }
        let index = self.source_dir.join("index.html");
        if !index.is_file() {
            return Err(ProjectError::MissingIndex(display(&index)));
        }
        if let Some(icon) = &self.icon_source {
            if icon.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase)
                != Some("png".into())
            {
                return Err(ProjectError::InvalidIcon(display(icon)));
            }
        }
        Ok(())
    }

    /// Rust crate 名：小写、字母数字下划线、不以数字开头。
    pub fn crate_slug(&self) -> String {
        slug_of(&self.name)
    }

    /// 从已有前端目录建一个项目：名字取目录名，identifier 用 `com.ake.<slug>`。
    pub fn from_source_dir(dir: &Path) -> Result<Self, ProjectError> {
        if !dir.is_dir() {
            return Err(ProjectError::MissingSource(display(dir)));
        }
        let index = dir.join("index.html");
        if !index.is_file() {
            return Err(ProjectError::MissingIndex(display(&index)));
        }
        let raw_name = dir
            .file_name()
            .map(|n| n.to_string_lossy().trim().to_string())
            .unwrap_or_default();
        let name = if raw_name.is_empty() { "我的应用".to_string() } else { raw_name };
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let mut p = Self {
            id: format!("prj_{nanos}"),
            identifier: format!("com.ake.{}", slug_of(&name)),
            name,
            version: default_version(),
            source_dir: dir.to_path_buf(),
            pre_build: PreBuild::default(),
            icon_source: None,
            window: WindowConf::default(),
            capabilities: default_capabilities(),
            single_instance: false,
            inject: InjectConf::default(),
            artifact_dir: None,
            targets: TargetsConf::default(),
        };
        p.normalize();
        p.validate()?;
        Ok(p)
    }

    /// 空串路径按 "没填" 处理。前端输入框删空后绑的是 `""`，直接当 `Some("")` 会让
    /// `tauri icon ""` 这类调用失败。
    pub fn normalize(&mut self) {
        fn blank(p: &Option<PathBuf>) -> bool {
            p.as_ref().map(|x| x.as_os_str().is_empty()).unwrap_or(false)
        }
        if blank(&self.icon_source) {
            self.icon_source = None;
        }
        if blank(&self.artifact_dir) {
            self.artifact_dir = None;
        }
        if blank(&self.pre_build.cwd) {
            self.pre_build.cwd = None;
        }
        self.name = self.name.trim().to_string();
        self.identifier = self.identifier.trim().to_string();
        self.version = self.version.trim().to_string();
        // 预设只存已知 id，且去重：手改 project.json 或旧版本留下的脏值不该带进构建。
        let mut seen: Vec<String> = Vec::new();
        self.inject.presets.retain(|id| {
            if inject_preset(id).is_none() || seen.iter().any(|x| x == id) {
                return false;
            }
            seen.push(id.clone());
            true
        });
    }

    pub fn lib_slug(&self) -> String {
        format!("{}_lib", self.crate_slug())
    }

    /// 最终写进 `ake-inject.js` 的内容：预设（按 `INJECT_PRESETS` 顺序）+ 自定义。
    pub fn inject_js(&self) -> Option<String> {
        self.compose_inject(false)
    }

    /// 最终写进 `ake-inject.css` 的内容：预设 + 自定义。
    pub fn inject_css(&self) -> Option<String> {
        self.compose_inject(true)
    }

    fn compose_inject(&self, css: bool) -> Option<String> {
        let mut out = String::new();
        for p in INJECT_PRESETS.iter().filter(|p| p.css == css) {
            if self.inject.presets.iter().any(|id| id == p.id) {
                out.push_str(p.code);
                out.push('\n');
            }
        }
        let custom = if css { self.inject.css.trim() } else { self.inject.js.trim() };
        if !custom.is_empty() {
            out.push_str(custom);
            out.push('\n');
        }
        (!out.trim().is_empty()).then_some(out)
    }
}

/// crate / identifier 用的 slug：小写、字母数字下划线、不以数字开头。
pub fn slug_of(name: &str) -> String {
    let mut s: String = name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '_' })
        .collect();
    while s.contains("__") {
        s = s.replace("__", "_");
    }
    let s = s.trim_matches('_').to_string();
    let s = if s.is_empty() { "ake_app".to_string() } else { s };
    if s.chars().next().map(|c| c.is_ascii_digit()).unwrap_or(true) {
        format!("app_{s}")
    } else {
        s
    }
}

/// Android 包名规则同时满足 iOS bundle id（后者允许 `-`，更宽松）。
pub fn validate_identifier(id: &str) -> Result<(), ProjectError> {
    let parts: Vec<&str> = id.split('.').collect();
    if parts.len() < 2 {
        return Err(ProjectError::InvalidIdentifier(id.into()));
    }
    for part in parts {
        let mut chars = part.chars();
        let first = match chars.next() {
            Some(c) => c,
            None => return Err(ProjectError::InvalidIdentifier(id.into())),
        };
        if !first.is_ascii_lowercase() {
            return Err(ProjectError::InvalidIdentifier(id.into()));
        }
        if !chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_') {
            return Err(ProjectError::InvalidIdentifier(id.into()));
        }
    }
    Ok(())
}

fn is_semver_like(v: &str) -> bool {
    let core = v.split(['-', '+']).next().unwrap_or("");
    let nums: Vec<&str> = core.split('.').collect();
    nums.len() == 3 && nums.iter().all(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
}

pub fn display(p: &std::path::Path) -> String {
    p.to_string_lossy().replace('\\', "/")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifier_rules() {
        assert!(validate_identifier("com.offblink.ake").is_ok());
        assert!(validate_identifier("com.offblink.my_app2").is_ok());
        assert!(validate_identifier("ake").is_err(), "需至少两段");
        assert!(validate_identifier("com.1ake").is_err(), "段不能以数字开头");
        assert!(validate_identifier("com.Ake").is_err(), "不允许大写");
        assert!(validate_identifier("com.ake-app").is_err(), "不允许连字符");
    }

    #[test]
    fn version_rules() {
        assert!(is_semver_like("1.2.3"));
        assert!(is_semver_like("0.1.0-beta.1"));
        assert!(!is_semver_like("1.2"));
        assert!(!is_semver_like("v1.2.3"));
    }

    #[test]
    fn slug_rules() {
        let mut p: Project = serde_json::from_str(
            r#"{"id":"x","name":"My App!","identifier":"com.a.b","sourceDir":"."}"#,
        )
        .unwrap();
        assert_eq!(p.crate_slug(), "my_app");
        assert_eq!(p.lib_slug(), "my_app_lib");
        p.name = "3D 相册".into();
        assert_eq!(p.crate_slug(), "app_3d");
    }

    #[test]
    fn builds_project_from_directory() {
        let dir = std::env::temp_dir().join(format!("ake-newprj-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("index.html"), b"<html></html>").unwrap();

        let p = Project::from_source_dir(&dir).unwrap();
        assert!(p.id.starts_with("prj_"));
        assert_eq!(p.identifier, format!("com.ake.{}", slug_of(&dir.file_name().unwrap().to_string_lossy())));
        assert_eq!(p.source_dir, dir);
        assert!(validate_identifier(&p.identifier).is_ok());

        // 没有 index.html 的目录不是前端产物目录。
        let empty = dir.join("empty");
        std::fs::create_dir_all(&empty).unwrap();
        assert!(Project::from_source_dir(&empty).is_err());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn normalizes_blank_paths() {
        let mut p: Project = serde_json::from_str(
            r#"{"id":"x","name":"  Demo  ","identifier":"com.a.b","sourceDir":".",
                "iconSource":"","artifactDir":"","preBuild":{"enabled":true,"command":"x","cwd":""}}"#,
        )
        .unwrap();
        p.normalize();
        assert_eq!(p.name, "Demo");
        assert!(p.icon_source.is_none());
        assert!(p.artifact_dir.is_none());
        assert!(p.pre_build.cwd.is_none());
    }

    #[test]
    fn inject_presets_compose_by_kind() {
        let mut p: Project = serde_json::from_str(
            r#"{"id":"x","name":"D","identifier":"com.a.b","sourceDir":".",
                "inject":{"presets":["no-context-menu","no-select","no-context-menu","bogus"],
                          "js":"customJs();","css":"customCss{}"}}"#,
        )
        .unwrap();
        p.normalize();
        assert_eq!(
            p.inject.presets,
            vec!["no-context-menu", "no-select"],
            "归一化要丢掉未知 id 并去重"
        );

        let js = p.inject_js().unwrap();
        assert!(js.contains("contextmenu"), "{js}");
        assert!(js.contains("customJs();"), "自定义要留在预设后面：{js}");
        assert!(!js.contains("user-select"), "CSS 预设不能混进 JS：{js}");

        let css = p.inject_css().unwrap();
        assert!(css.contains("user-select: none"), "{css}");
        assert!(css.contains("customCss{}"), "{css}");
        assert!(!css.contains("contextmenu"), "JS 预设不能混进 CSS：{css}");

        // 只留自定义。
        p.inject.presets.clear();
        assert_eq!(p.inject_js().unwrap().trim(), "customJs();");

        // 全关 = 不注入，构建时不写文件。
        p.inject.js.clear();
        p.inject.css.clear();
        assert!(p.inject_js().is_none() && p.inject_css().is_none());
    }
}
