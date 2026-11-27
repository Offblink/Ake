//! 工具链体检。
//!
//! 原则（抄 pytaurix 的能力矩阵文化）：每条检查都要能说清"凭什么算过"，
//! 所以 `detail` 写实测值，`hint` 写可复制的修复命令，绝不写"看起来没问题"。

use serde::Serialize;
use std::net::{TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

#[derive(Debug, Clone, Serialize)]
pub struct Check {
    pub key: &'static str,
    pub title: &'static str,
    pub ok: bool,
    /// 不通过时是否阻塞构建。备用 toolchain 损坏这类问题只警告。
    pub blocking: bool,
    pub detail: String,
    pub hint: Option<String>,
}

impl Check {
    fn pass(key: &'static str, title: &'static str, detail: impl Into<String>) -> Self {
        Self { key, title, ok: true, blocking: true, detail: detail.into(), hint: None }
    }
    fn fail(key: &'static str, title: &'static str, detail: impl Into<String>, hint: impl Into<String>) -> Self {
        Self { key, title, ok: false, blocking: true, detail: detail.into(), hint: Some(hint.into()) }
    }
    /// 只警告、不阻塞。
    fn warn(key: &'static str, title: &'static str, detail: impl Into<String>, hint: impl Into<String>) -> Self {
        Self { key, title, ok: false, blocking: false, detail: detail.into(), hint: Some(hint.into()) }
    }
}

pub struct DoctorCtx {
    /// 受管 `cargo-tauri.exe`（sidecar）。
    pub tauri_bin: PathBuf,
}

pub fn run(ctx: &DoctorCtx) -> Vec<Check> {
    let mut out = Vec::new();
    out.push(cargo_check());
    out.push(toolchain_check());
    out.push(targets_check());
    out.push(msvc_check());
    out.push(webview2_check());
    out.push(android_sdk_check());
    out.push(ndk_check());
    out.push(java_check());
    out.push(tauri_cli_check(&ctx.tauri_bin));
    out.push(symlink_check());
    out.push(system_proxy_check());
    out.push(crates_reachable());
    out
}

/// tauri-cli 在 Android 构建时把 `.so` **软链接**进 `jniLibs/`。
/// Windows 默认禁止创建符号链接（除非开了开发者模式或管理员运行），
/// 所以这里真的建一个链接来验证，而不是读注册表猜。
fn symlink_check() -> Check {
    #[cfg(windows)]
    {
        use std::os::windows::fs::symlink_file;
        let base = std::env::temp_dir().join("ake-symlink-probe");
        let _ = std::fs::remove_dir_all(&base);
        let target = base.join("target.txt");
        let link = base.join("link.txt");
        let res = (|| -> std::io::Result<()> {
            std::fs::create_dir_all(&base)?;
            std::fs::write(&target, b"probe")?;
            symlink_file(&target, &link)?;
            Ok(())
        })();
        let ok = res.is_ok();
        let _ = std::fs::remove_dir_all(&base);
        if ok {
            Check::pass("symlink", "符号链接权限", "可创建软链接（Android 构建必需）")
        } else {
            Check::fail(
                "symlink",
                "符号链接权限",
                "不能创建软链接：Android 构建会卡在 jniLibs 链接阶段",
                "设置 → 系统 → 开发者选项 → 开发人员模式（或管理员运行 Ake）",
            )
        }
    }
    #[cfg(not(windows))]
    {
        Check::pass("symlink", "符号链接权限", "非 Windows 平台无需检查")
    }
}

/// 系统代理配着但连不通，是这台机器上踩过的最贵的坑：
/// cargo 与 Gradle 都会静默地"通过代理"去连，然后一路 Connection refused。
/// 这条只警告——Ake 构建时会显式禁用代理绕过它。
fn system_proxy_check() -> Check {
    let out = crate::spawn::command("reg")
        .args([
            "query",
            r"HKCU\Software\Microsoft\Windows\CurrentVersion\Internet Settings",
            "/v",
            "ProxyServer",
        ])
        .output();
    let Ok(out) = out else {
        return Check::pass("proxy", "系统代理", "无法读取（非 Windows 或 reg 不可用）");
    };
    if !out.status.success() {
        return Check::pass("proxy", "系统代理", "未配置");
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let Some(value) = text.split("REG_SZ").nth(1).map(|s| s.trim().to_string()) else {
        return Check::pass("proxy", "系统代理", "未配置");
    };
    // 可能形如 "http=host:port;https=host:port"，也可能只有 "host:port"
    let server = value
        .split(';')
        .filter_map(|part| part.rsplit('=').next())
        .find(|s| s.contains(':'))
        .unwrap_or(value.as_str())
        .trim()
        .to_string();
    let Some((host, port)) = server.rsplit_once(':') else {
        return Check::pass("proxy", "系统代理", value);
    };
    let Ok(port) = port.parse::<u16>() else {
        return Check::pass("proxy", "系统代理", value);
    };
    let addr = format!("{host}:{port}");
    let reachable = addr
        .to_socket_addrs()
        .ok()
        .and_then(|mut it| it.next())
        .map(|a| TcpStream::connect_timeout(&a, Duration::from_millis(800)).is_ok())
        .unwrap_or(false);
    if reachable {
        Check::pass("proxy", "系统代理", format!("{addr} 可连"))
    } else {
        Check::warn(
            "proxy",
            "系统代理",
            format!("配了 {addr} 但连不通（cargo/Gradle 会因此失败）"),
            "关掉系统代理，或把代理端口改成实际在监听的那个（如 7892）",
        )
    }
}

fn first_line(mut cmd: Command) -> Option<String> {
    let out = cmd.output().ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
    let text = if text.is_empty() {
        String::from_utf8_lossy(&out.stderr).trim().to_string()
    } else {
        text
    };
    Some(text.lines().next().unwrap_or("").to_string())
}

fn cargo_check() -> Check {
    match first_line({
        let mut c = crate::spawn::command("cargo");
        c.arg("-V");
        c
    }) {
        Some(v) => Check::pass("cargo", "Rust 工具链", v),
        None => Check::fail(
            "cargo",
            "Rust 工具链",
            "cargo 不可用",
            "安装 Rust：https://rustup.rs 或 winget install Rustlang.Rustup",
        ),
    }
}

/// 只探测 `rustup toolchain list` 不够：本机实测有两个 toolchain 的 cargo 组件损坏，
/// 列表里有、真跑就报 "not applicable"。所以每个 toolchain 都实际执行一次。
fn toolchain_check() -> Check {
    let out = crate::spawn::command("rustup").arg("toolchain").arg("list").output();
    let Ok(out) = out else {
        return Check::fail(
            "rustup",
            "rustup",
            "rustup 不可用",
            "安装 rustup（见 Rust 工具链一项）",
        );
    };
    let list = String::from_utf8_lossy(&out.stdout);
    let names: Vec<&str> = list
        .lines()
        .map(|l| l.split_whitespace().next().unwrap_or(""))
        .filter(|n| !n.is_empty())
        .collect();
    let mut broken = Vec::new();
    for name in &names {
        let ok = crate::spawn::command("rustup")
            .args(["run", name, "cargo", "-V"])
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false);
        if !ok {
            broken.push(*name);
        }
    }
    let hint = format!(
        "rustup toolchain uninstall {} && rustup toolchain install {}",
        broken.first().copied().unwrap_or("stable"),
        broken.first().copied().unwrap_or("stable")
    );
    if broken.is_empty() {
        Check::pass("rustup", "rustup toolchain", format!("{} 个 toolchain 均可执行", names.len()))
    } else {
        let detail = format!("{} 个 toolchain 的 cargo 不可用：{}", broken.len(), broken.join(", "));
        // 默认 toolchain 还能用就不拦构建——坏的是备用工具链，不是构建路径。
        let active_ok = crate::spawn::command("cargo")
            .arg("-V")
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false);
        if active_ok {
            Check::warn("rustup", "rustup toolchain", format!("{detail}（当前 toolchain 可用，不阻塞）"), hint)
        } else {
            Check::fail("rustup", "rustup toolchain", detail, hint)
        }
    }
}

const ANDROID_TARGETS: [&str; 4] = [
    "aarch64-linux-android",
    "armv7-linux-androideabi",
    "i686-linux-android",
    "x86_64-linux-android",
];

fn targets_check() -> Check {
    let Ok(out) = crate::spawn::command("rustup").args(["target", "list", "--installed"]).output() else {
        return Check::fail("android-targets", "Android Rust target", "无法读取", "rustup target add aarch64-linux-android");
    };
    let text = String::from_utf8_lossy(&out.stdout);
    let missing: Vec<&str> = ANDROID_TARGETS
        .iter()
        .copied()
        .filter(|t| !text.lines().any(|l| l.trim() == *t))
        .collect();
    if missing.is_empty() {
        Check::pass("android-targets", "Android Rust target", "4 个 target 已安装")
    } else {
        Check::fail(
            "android-targets",
            "Android Rust target",
            format!("缺 {}", missing.join(", ")),
            "rustup target add aarch64-linux-android armv7-linux-androideabi i686-linux-android x86_64-linux-android",
        )
    }
}

fn msvc_check() -> Check {
    for base in [
        r"C:\Program Files (x86)\Microsoft Visual Studio\2022",
        r"C:\Program Files\Microsoft Visual Studio\2022",
    ] {
        let base = Path::new(base);
        let Ok(editions) = std::fs::read_dir(base) else { continue };
        for ed in editions.flatten() {
            let vc = ed.path().join("VC").join("Tools").join("MSVC");
            let Ok(versions) = std::fs::read_dir(&vc) else { continue };
            for ver in versions.flatten() {
                let link = ver.path().join("bin").join("Hostx64").join("x64").join("link.exe");
                if link.is_file() {
                    return Check::pass("msvc", "MSVC 链接器", format!("{}", link.display()));
                }
            }
        }
    }
    Check::fail(
        "msvc",
        "MSVC 链接器",
        "未找到 link.exe",
        "安装 Visual Studio Build Tools，勾选「使用 C++ 的桌面开发」",
    )
}

fn webview2_check() -> Check {
    let candidates = [
        r"C:\Program Files (x86)\Microsoft\EdgeWebView\Application",
        r"C:\Program Files\Microsoft\EdgeWebView\Application",
    ];
    for c in candidates {
        if Path::new(c).is_dir() {
            return Check::pass("webview2", "WebView2 运行时", c);
        }
    }
    Check::fail(
        "webview2",
        "WebView2 运行时",
        "未安装",
        "下载 Evergreen Bootstrapper：https://developer.microsoft.com/microsoft-edge/webview2/",
    )
}

pub fn android_home() -> Option<PathBuf> {
    for key in ["ANDROID_HOME", "ANDROID_SDK_ROOT"] {
        if let Ok(v) = std::env::var(key) {
            let p = PathBuf::from(v);
            if p.is_dir() {
                return Some(p);
            }
        }
    }
    let fallback = PathBuf::from(r"C:\Android\AndroidSDK");
    fallback.is_dir().then_some(fallback)
}

fn android_sdk_check() -> Check {
    match android_home() {
        Some(sdk) => {
            let platforms = count_dirs(&sdk.join("platforms"));
            let tools = count_dirs(&sdk.join("build-tools"));
            Check::pass(
                "android-sdk",
                "Android SDK",
                format!("{}（platforms {platforms} 个，build-tools {tools} 个）", sdk.display()),
            )
        }
        None => Check::fail(
            "android-sdk",
            "Android SDK",
            "未找到（ANDROID_HOME 未设置且默认路径不存在）",
            "安装 Android Studio 或用 sdkmanager 安装 SDK 后设置 ANDROID_HOME",
        ),
    }
}

/// SDK 下 `ndk/` 里版本号最大的那个（Tauri 自己也是这么挑的）。
pub fn ndk_home() -> Option<PathBuf> {
    let sdk = android_home()?;
    let ndk_root = sdk.join("ndk");
    let mut versions: Vec<(Vec<u32>, PathBuf)> = std::fs::read_dir(&ndk_root)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .map(|p| {
            let key = p
                .file_name()
                .map(|n| {
                    n.to_string_lossy()
                        .split('.')
                        .filter_map(|x| x.parse::<u32>().ok())
                        .collect::<Vec<u32>>()
                })
                .unwrap_or_default();
            (key, p)
        })
        .collect();
    versions.sort();
    versions.pop().map(|(_, p)| p)
}

fn ndk_check() -> Check {
    let Some(sdk) = android_home() else {
        return Check::fail("ndk", "Android NDK", "无 SDK，无法定位 NDK", "先修好 Android SDK");
    };
    let ndk_root = sdk.join("ndk");
    let versions: Vec<String> = std::fs::read_dir(&ndk_root)
        .map(|it| {
            it.flatten()
                .filter(|e| e.path().is_dir())
                .map(|e| e.file_name().to_string_lossy().to_string())
                .collect()
        })
        .unwrap_or_default();
    if versions.is_empty() {
        Check::fail(
            "ndk",
            "Android NDK",
            format!("{} 下没有 NDK", ndk_root.display()),
            "sdkmanager --install \"ndk;29.0.14206865\"",
        )
    } else {
        Check::pass("ndk", "Android NDK", versions.join(", "))
    }
}

/// JDK 定位：JAVA_HOME 优先，否则在常见安装位置里找 17/21。
///
/// 用户经常只是没配环境变量；让 CLI/GUI 自己去磁盘上找，比逼他改系统变量友好。
pub fn java_home() -> Option<PathBuf> {
    if let Ok(v) = std::env::var("JAVA_HOME") {
        let p = PathBuf::from(v);
        if p.join("bin").join("java.exe").is_file() {
            return Some(p);
        }
    }
    let mut candidates: Vec<PathBuf> = Vec::new();
    for root in [
        r"C:\Program Files\Java",
        r"C:\Program Files\Eclipse Adoptium",
        r"C:\Program Files\Microsoft",
    ] {
        if let Ok(entries) = std::fs::read_dir(root) {
            candidates.extend(
                entries
                    .flatten()
                    .map(|e| e.path())
                    .filter(|p| p.join("bin").join("java.exe").is_file()),
            );
        }
    }
    if let Ok(entries) = std::fs::read_dir(
        PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default())
            .join(r"Programs\Eclipse Adoptium"),
    ) {
        candidates.extend(
            entries
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.join("bin").join("java.exe").is_file()),
        );
    }
    // Android Studio 自带的 JBR 也能编（21）。
    let jbr = PathBuf::from(r"C:\Program Files\Android\Android Studio\jbr");
    if jbr.join("bin").join("java.exe").is_file() {
        candidates.push(jbr);
    }
    // 名字里带 17/21 的优先，其次版本号大的。
    candidates.sort_by_key(|p| {
        let n = p.file_name().map(|x| x.to_string_lossy().to_string()).unwrap_or_default();
        let score = if n.contains("17") {
            300
        } else if n.contains("21") {
            200
        } else {
            0
        };
        (score, n)
    });
    candidates.pop()
}

fn java_check() -> Check {
    let Some(home) = java_home() else {
        return Check::fail(
            "java",
            "JDK 17",
            "未找到 JDK（JAVA_HOME 未设置，常见安装目录也没有）",
            "安装 JDK 17 或把 JAVA_HOME 指向 jdk-17",
        );
    };
    let exe = home.join("bin").join("java.exe");
    if !exe.is_file() {
        return Check::fail("java", "JDK 17", format!("{} 不存在", exe.display()), "设置 JAVA_HOME 指向 JDK 17");
    }
    let mut c = crate::spawn::command(&exe);
    c.arg("-version");
    let ver = first_line(c).unwrap_or_default();
    if ver.contains("17") || ver.contains("21") {
        Check::pass("java", "JDK", format!("{}（{ver}）", home.display()))
    } else {
        Check::fail(
            "java",
            "JDK 17",
            format!("当前 {ver}"),
            "Gradle 需要 JDK 17+；把 JAVA_HOME 指向 jdk-17",
        )
    }
}

fn tauri_cli_check(bin: &Path) -> Check {
    if !bin.is_file() {
        return Check::fail(
            "tauri-cli",
            "tauri-cli 引擎",
            format!("{} 不存在", bin.display()),
            "重新下载 cargo-tauri-x86_64-pc-windows-msvc.zip 到 toolchain 目录",
        );
    }
    let mut c = crate::spawn::command(bin);
    c.arg("--version");
    match first_line(c) {
        // 带上路径：安装版应指向 Ake.exe 同目录的 sidecar，开发版指向受管 toolchain。
        Some(v) => Check::pass("tauri-cli", "tauri-cli 引擎", format!("{v}（{}）", bin.display())),
        None => Check::fail("tauri-cli", "tauri-cli 引擎", format!("无法执行：{}", bin.display()), "文件损坏，重新下载"),
    }
}

/// 系统代理指向没启动的本地端口时，cargo 会静默连不上——这条必须先查。
fn crates_reachable() -> Check {
    let addr = ("index.crates.io", 443u16)
        .to_socket_addrs()
        .ok()
        .and_then(|mut it| it.next());
    let Some(addr) = addr else {
        return Check::fail("crates", "crates.io 连通性", "DNS 解析失败", "检查网络/DNS，或改用镜像");
    };
    match TcpStream::connect_timeout(&addr, Duration::from_secs(3)) {
        Ok(_) => Check::pass("crates", "crates.io 连通性", format!("{addr} 可连")),
        Err(e) => Check::fail(
            "crates",
            "crates.io 连通性",
            format!("连不上 {addr}：{e}"),
            "检查系统代理设置；Ake 默认显式禁用代理（http.proxy = \"\"）",
        ),
    }
}

fn count_dirs(p: &Path) -> usize {
    std::fs::read_dir(p)
        .map(|it| it.flatten().filter(|e| e.path().is_dir()).count())
        .unwrap_or(0)
}
