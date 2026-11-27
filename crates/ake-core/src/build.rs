//! 构建编排：校验 → 工作区 → 构建前命令 → 图标 → 初始化 → 构建 → 收集产物。

use crate::model::{Project, Target};
use crate::runner::{run_streaming, Canceller, RunOptions};
use crate::{doctor, workspace};
use std::path::{Path, PathBuf};

pub struct Ctx {
    /// 内嵌模板目录（开发期为仓库 `template/`，安装期为资源目录）。
    pub template: PathBuf,
    /// 受管 `cargo-tauri.exe`。
    pub tauri_bin: PathBuf,
    /// 构建根目录，每次构建在其下重建 `<slug>/<target>`。
    pub build_root: PathBuf,
    /// 共享 `CARGO_TARGET_DIR`。跨项目复用编译产物，没它每个项目都要重编 500 个 crate。
    pub cache_target: Option<PathBuf>,
    /// Ake 的数据根（keystore、项目配置都在这里）。
    pub data_root: PathBuf,
    /// Ake 自己的 `GRADLE_USER_HOME`。用户级 gradle.properties 里常有指向已停用代理的
    /// `systemProp.https.proxyHost`，直接继承会让 Gradle 下载全部失败。
    pub gradle_home: Option<PathBuf>,
    /// 全局默认产物目录（设置页）。项目自己的 `artifact_dir` 优先；
    /// 都没有才用 `桌面\ake-out`。
    pub artifact_dir: Option<PathBuf>,
}

pub struct Report {
    pub dir: PathBuf,
    pub code: i32,
    /// 构建目录里的原始产物。
    pub artifacts: Vec<PathBuf>,
    /// 复制到用户产物目录后的路径。
    pub copied: Vec<PathBuf>,
}

pub struct Hooks<'a> {
    pub stage: &'a mut dyn FnMut(&str),
    pub line: &'a mut dyn FnMut(String),
}

pub fn build(
    ctx: &Ctx,
    project: &Project,
    target: Target,
    opts: &workspace::PrepareOptions,
    hooks: &mut Hooks<'_>,
    canceller: &Canceller,
) -> anyhow::Result<Report> {
    let t = std::time::Instant::now();
    (hooks.stage)("校验项目");
    project.validate()?;
    (hooks.line)(format!("· 校验 {:.2}s", t.elapsed().as_secs_f32()));

    // 镜像/代理是死的时 cargo 会自己重试到 60s 才报错；先花 2s 说清楚。
    // 只探测用户显式配置的镜像——crates.io 直连是他自己的选择，不额外加延迟。
    if let Some(url) = &opts.cargo_mirror {
        if crate::net::skip_requested() {
            (hooks.line)("· 跳过网络预检（AKE_SKIP_NET_CHECK）".into());
        } else {
            let proxy = crate::net::effective_proxy(opts.proxy.as_deref());
            if let Some(p) = proxy.as_deref().filter(|p| !crate::net::proxy_is_probeable(p)) {
                (hooks.line)(format!("· 代理 {p} 不是 http(s)，跳过网络预检"));
            } else {
                let t = std::time::Instant::now();
                (hooks.stage)("探测 cargo 镜像");
                match crate::net::reachable(url, proxy.as_deref(), std::time::Duration::from_secs(2)) {
                    Ok(()) => (hooks.line)(format!(
                        "· 镜像可达 {:.2}s（{}）",
                        t.elapsed().as_secs_f32(),
                        url
                    )),
                    Err(e) => anyhow::bail!(
                        "cargo 镜像 {url} 不可达：{e}。\
                         检查网络/代理，或在设置里换镜像；确认能构建可设 AKE_SKIP_NET_CHECK=1 跳过预检。"
                    ),
                }
            }
        }
    }

    let t = std::time::Instant::now();
    (hooks.stage)("准备构建目录");
    let dir = workspace::prepare(project, &ctx.template, &ctx.build_root, target, opts)?;
    (hooks.line)(format!("· 工作区 {:.2}s（增量同步，内容没变不重写）", t.elapsed().as_secs_f32()));

    {
        let pre = &project.pre_build;
        if pre.enabled && !pre.command.trim().is_empty() {
            (hooks.stage)("执行构建前命令");
            let cwd = pre
                .cwd
                .clone()
                .or_else(|| project.source_dir.parent().map(Path::to_path_buf))
                .unwrap_or_else(|| project.source_dir.clone());
            let code = run_streaming(
                RunOptions {
                    program: Path::new("cmd"),
                    args: vec!["/C".into(), pre.command.clone()],
                    cwd: &cwd,
                    envs: vec![],
                },
                canceller,
                &mut *hooks.line,
            )?;
            // 前端构建失败还继续跑 tauri build = 拿旧 dist 打出个能装但内容过期的包，
            // 必须停在这里。
            anyhow::ensure!(code == 0, "构建前命令失败（退出码 {code}），已中止");
        }
    }

    if let Some(icon) = &project.icon_source {
        // 源图没变就不重跑：`tauri icon` 会重写整套图标，mtime 一变就触发重编。
        let stamp = dir.join("src-tauri").join("icons").join(".ake-stamp");
        let fingerprint = format!(
            "{}|{}",
            icon.display(),
            std::fs::metadata(icon).map(|m| m.len()).unwrap_or(0)
        );
        if std::fs::read_to_string(&stamp).ok().as_deref() == Some(fingerprint.as_str()) {
            (hooks.line)("· 图标未变，跳过".into());
        } else {
        (hooks.stage)("生成图标");
        run_streaming(
            RunOptions {
                program: &ctx.tauri_bin,
                args: vec!["icon".into(), win_path(icon)],
                cwd: &dir,
                envs: vec![],
            },
            canceller,
            &mut *hooks.line,
        )?;
        let _ = crate::workspace::write_if_changed(&stamp, fingerprint.as_bytes());
        }
    }

    let env = build_env(target, ctx.cache_target.as_deref(), ctx.gradle_home.as_deref(), &ctx.tauri_bin);

    let (args, stage) = match target {
        Target::Windows => {
            let bundles: Vec<String> = project
                .targets
                .windows
                .bundles
                .iter()
                .filter(|b| matches!(b.as_str(), "nsis" | "msi" | "app" | "dmg" | "deb" | "appimage"))
                .cloned()
                .collect();
            let bundles = if bundles.is_empty() { "nsis".to_string() } else { bundles.join(",") };
            (
                vec!["build".to_string(), "--bundles".into(), bundles],
                "构建 Windows 安装包",
            )
        }
        Target::Android => {
            if let Some(home) = &ctx.gradle_home {
                ensure_gradle_home(home, &mut *hooks.line);
            }
            // `android init` 会重新生成 Gradle 工程并让配置缓存失效；
            // gen/android 已经在了就跳过——这是"每次构建都要 reconfigure"的主因。
            let gradle_kts = dir.join("src-tauri/gen/android/app/build.gradle.kts");
            if gradle_kts.is_file() {
                (hooks.line)("· 复用已有 Android 工程（跳过 android init）".into());
            } else {
                let t = std::time::Instant::now();
                (hooks.stage)("初始化 Android 工程");
                run_streaming(
                    RunOptions {
                        program: &ctx.tauri_bin,
                        args: vec!["android".into(), "init".into(), "--ci".into()],
                        cwd: &dir,
                        envs: env.clone(),
                    },
                    canceller,
                    &mut *hooks.line,
                )?;
                (hooks.line)(format!("· android init {:.1}s", t.elapsed().as_secs_f32()));
            }
            // 未签名 APK 装不上，所以每次构建都确保签名配置就位。
            (hooks.stage)("配置签名");
            let java_home = std::env::var_os("JAVA_HOME").map(PathBuf::from);
            match crate::signing::ensure_keystore(&ctx.data_root, &project.id, java_home.as_deref()) {
                Ok(profile) => {
                    if let Err(e) = crate::signing::apply(&dir.join("src-tauri/gen/android"), &profile) {
                        (hooks.line)(format!("警告：写入签名配置失败：{e}"));
                    }
                }
                Err(e) => (hooks.line)(format!(
                    "警告：生成 keystore 失败，产物将是 unsigned（装不上）：{e}"
                )),
            }

            // services.gradle.org 在部分网络下完全不可达；init 生成的 wrapper 默认指向它。
            if let Some(mirror) = &opts.gradle_mirror {
                if let Err(e) = patch_gradle_wrapper(&dir, mirror) {
                    (hooks.line)(format!("警告：改写 Gradle 镜像失败：{e}"));
                }
            }
            let mode = match project.targets.android.output.as_str() {
                "aab" | "bundle" => "--aab",
                _ => "--apk",
            };
            let mut args = vec!["android".to_string(), "build".into(), mode.into()];
            let abis: Vec<String> = project
                .targets
                .android
                .abis
                .iter()
                .filter(|a| crate::model::ANDROID_ABIS.contains(&a.as_str()))
                .cloned()
                .collect();
            if !abis.is_empty() {
                args.push("--target".into());
                args.extend(abis);
            }
            (args, "构建 Android 安装包")
        }
    };

    let t = std::time::Instant::now();
    (hooks.stage)(stage);
    let code = run_streaming(
        RunOptions { program: &ctx.tauri_bin, args, cwd: &dir, envs: env },
        canceller,
        &mut *hooks.line,
    )?;

    (hooks.line)(format!("· {stage} {:.1}s", t.elapsed().as_secs_f32()));

    (hooks.stage)("收集产物");
    let artifacts = collect(&dir, ctx.cache_target.as_deref(), target);
    let copied = publish(project, &artifacts, ctx.artifact_dir.as_deref());
    Ok(Report { dir, code, artifacts, copied })
}

fn build_env(
    target: Target,
    cache_target: Option<&Path>,
    gradle_home: Option<&Path>,
    tauri_bin: &Path,
) -> Vec<(String, String)> {
    let mut env = Vec::new();
    // 环境变量没配也能构建：doctor 里那套探测逻辑（SDK/NDK/JDK）在 CLI 里也复用。
    if let Some(home) = doctor::java_home() {
        env.push(("JAVA_HOME".into(), home.display().to_string()));
    }
    if let Some(dir) = cache_target {
        env.push(("CARGO_TARGET_DIR".into(), dir.display().to_string()));
    }
    if target == Target::Android {
        if let Some(home) = gradle_home {
            env.push(("GRADLE_USER_HOME".into(), home.display().to_string()));
        }
    }
    if target == Target::Android {
        // Gradle 的 rust 插件会执行 `cargo tauri android android-studio-script`；
        // cargo 通过 PATH 里的 `cargo-*` 发现子命令，所以受管目录必须在 PATH 上。
        let bindir = tauri_bin.parent().unwrap_or(Path::new("."));
        let old = std::env::var("PATH").unwrap_or_default();
        env.push((
            "PATH".into(),
            format!("{};{}", bindir.display(), old),
        ));
        if let Some(sdk) = doctor::android_home() {
            for key in ["ANDROID_HOME", "ANDROID_SDK_ROOT"] {
                env.push((key.into(), sdk.display().to_string()));
            }
        }
        if let Some(ndk) = doctor::ndk_home() {
            env.push(("NDK_HOME".into(), ndk.display().to_string()));
        }
    }
    env
}

/// 建 Ake 专用的 Gradle 家目录：写死自己的 JVM 参数、不继承用户代理、加国内 Maven 镜像。
fn ensure_gradle_home(home: &Path, log: &mut dyn FnMut(String)) {
    if let Err(e) = (|| -> anyhow::Result<()> {
        std::fs::create_dir_all(home.join("init.d"))?;
        let props = home.join("gradle.properties");
        if !props.exists() {
            std::fs::write(
                &props,
                "org.gradle.jvmargs=-Xmx3072m -Dfile.encoding=UTF-8\norg.gradle.parallel=true\n",
            )?;
        }
        let init = home.join("init.d").join("ake-mirrors.gradle");
        if !init.exists() {
            std::fs::write(&init, GRADLE_MIRRORS_INIT)?;
        }
        Ok(())
    })() {
        log(format!("警告：初始化 Gradle 家目录失败：{e}"));
    }
}

/// Maven 仓库镜像：Google Maven 与 Maven Central 在国内经常拉不动。
const GRADLE_MIRRORS_INIT: &str = r#"
// 由 Ake 生成：优先走国内镜像，保留官方源兜底。
def akeMirrors = [
    'https://maven.aliyun.com/repository/google',
    'https://maven.aliyun.com/repository/public',
]

settingsEvaluated { settings ->
    settings.pluginManagement.repositories {
        akeMirrors.each { m -> maven { url = m } }
        gradlePluginPortal()
        google()
        mavenCentral()
    }
}

allprojects {
    buildscript.repositories {
        akeMirrors.each { m -> maven { url = m } }
    }
    repositories {
        akeMirrors.each { m -> maven { url = m } }
    }
}
"#;

/// 把 `gradle-wrapper.properties` 的 distributionUrl 指向镜像（保留版本号）。
fn patch_gradle_wrapper(dir: &Path, mirror: &str) -> anyhow::Result<()> {
    let path = dir.join("src-tauri/gen/android/gradle/wrapper/gradle-wrapper.properties");
    let text = std::fs::read_to_string(&path)?;
    let Some(version) = gradle_version(&text) else {
        anyhow::bail!("无法从 distributionUrl 解析 Gradle 版本");
    };
    let url = format!("{}/gradle-{version}-bin.zip", mirror.trim_end_matches('/'));
    let escaped = url.replace(':', "\\:");
    let mut out = String::with_capacity(text.len());
    for line in text.lines() {
        if line.starts_with("distributionUrl=") {
            out.push_str(&format!("distributionUrl={escaped}\n"));
        } else {
            out.push_str(line);
            out.push('\n');
        }
    }
    std::fs::write(&path, out)?;
    Ok(())
}

fn gradle_version(properties: &str) -> Option<String> {
    let start = properties.find("gradle-")? + "gradle-".len();
    let rest = &properties[start..];
    let end = rest.find('-')?;
    let v = &rest[..end];
    v.chars().next().filter(|c| c.is_ascii_digit())?;
    Some(v.to_string())
}

/// Windows 程序对 `C:/...` 与 `\` 都接受，但不能吃 MSYS 的 `/c/...`。
pub fn win_path(p: &Path) -> String {
    p.to_string_lossy().replace('/', "\\")
}

/// 把产物复制到用户指定的目录（项目 → 全局设置 → `桌面\ake-out`）。
/// 复制而不是移动：构建目录保留原始产物便于排查。
fn publish(project: &Project, artifacts: &[PathBuf], fallback: Option<&Path>) -> Vec<PathBuf> {
    if artifacts.is_empty() {
        return Vec::new();
    }
    let out_dir = project
        .artifact_dir
        .clone()
        .or_else(|| fallback.map(Path::to_path_buf))
        .unwrap_or_else(default_artifact_dir);
    if std::fs::create_dir_all(&out_dir).is_err() {
        return Vec::new();
    }
    let mut copied = Vec::new();
    for a in artifacts {
        let Some(name) = a.file_name() else { continue };
        let dst = out_dir.join(name);
        if std::fs::copy(a, &dst).is_ok() {
            copied.push(dst);
        }
    }
    copied
}

pub fn default_artifact_dir() -> PathBuf {
    let home = std::env::var_os("USERPROFILE")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    let desktop = home.join("Desktop");
    if desktop.is_dir() {
        desktop.join("ake-out")
    } else {
        home.join("ake-out")
    }
}

fn collect(dir: &Path, cache_target: Option<&Path>, target: Target) -> Vec<PathBuf> {
    // 共享 target 目录打开时，产物在缓存目录下；否则在工作区的 src-tauri/target。
    let roots: Vec<PathBuf> = match cache_target {
        Some(t) => vec![t.to_path_buf()],
        None => vec![dir.join("src-tauri/target")],
    };
    let mut found = Vec::new();
    for root in roots {
        match target {
            Target::Windows => walk(&root.join("release/bundle"), &["exe", "msi"], &mut found, 0),
            Target::Android => {
                // cargo 侧产物按 triple 分目录；gradle 侧固定在 gen/android 下。
                for t in ANDROID_TRIPLES {
                    walk(&root.join(t).join("release"), &["apk", "aab"], &mut found, 0);
                }
                walk(&root.join("release"), &["apk", "aab"], &mut found, 0);
                walk(&dir.join("src-tauri/gen/android/app/build/outputs"), &["apk", "aab"], &mut found, 0);
            }
        }
    }
    found.sort();
    found.dedup();
    found
}

const ANDROID_TRIPLES: [&str; 4] = [
    "aarch64-linux-android",
    "armv7-linux-androideabi",
    "i686-linux-android",
    "x86_64-linux-android",
];

fn walk(dir: &Path, ext: &[&str], out: &mut Vec<PathBuf>, depth: usize) {
    if depth > 6 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() {
            walk(&p, ext, out, depth + 1);
        } else if let Some(x) = p.extension().and_then(|s| s.to_str()) {
            if ext.iter().any(|want| want.eq_ignore_ascii_case(x)) {
                out.push(p);
            }
        }
    }
}

/// 一次体检，按目标拆成两套门禁项。GUI 的「目标」页要同时显示两边的就绪状态，
/// 跑两次 doctor 会把网络与 rustup 探测重复一遍。
pub fn gates(ctx: &Ctx) -> (Vec<doctor::Check>, Vec<doctor::Check>) {
    let checks = doctor::run(&doctor::DoctorCtx { tauri_bin: ctx.tauri_bin.clone() });
    let windows = checks
        .iter()
        .filter(|c| !is_android_only(c.key))
        .cloned()
        .collect();
    (windows, checks)
}

fn is_android_only(key: &str) -> bool {
    matches!(key, "android-sdk" | "ndk" | "android-targets" | "java" | "symlink")
}

/// 只跑体检里与给定目标相关的项，全过才允许构建。
pub fn gate(ctx: &Ctx, target: Target) -> Vec<doctor::Check> {
    let (windows, android) = gates(ctx);
    match target {
        Target::Windows => windows,
        Target::Android => android,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_gradle_version() {
        let props = "distributionUrl=https\\://services.gradle.org/distributions/gradle-9.6.1-bin.zip\n";
        assert_eq!(gradle_version(props).as_deref(), Some("9.6.1"));
        assert_eq!(gradle_version("nothing here"), None);
    }

    #[test]
    fn rewrites_wrapper_to_mirror() {
        let root = std::env::temp_dir().join(format!("ake-gradle-test-{}", std::process::id()));
        let wrapper = root.join("src-tauri/gen/android/gradle/wrapper");
        std::fs::create_dir_all(&wrapper).unwrap();
        let file = wrapper.join("gradle-wrapper.properties");
        std::fs::write(
            &file,
            "distributionBase=GRADLE_USER_HOME\ndistributionUrl=https\\://services.gradle.org/distributions/gradle-9.6.1-bin.zip\n",
        )
        .unwrap();

        patch_gradle_wrapper(&root, "https://mirrors.cloud.tencent.com/gradle").unwrap();
        let out = std::fs::read_to_string(&file).unwrap();
        assert!(out.contains("mirrors.cloud.tencent.com/gradle/gradle-9.6.1-bin.zip"), "{out}");
        assert!(out.contains("distributionBase=GRADLE_USER_HOME"), "其它字段要保留");

        let _ = std::fs::remove_dir_all(&root);
    }
}
