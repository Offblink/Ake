use ake_core::build::{self, Ctx};
use ake_core::doctor::{self, DoctorCtx};
use ake_core::job::{self, Events, Finished, Job};
use ake_core::model::{Project, Target};
use ake_core::runner::Canceller;
use ake_core::settings::Settings;
use ake_core::store::Store;
use std::path::{Path, PathBuf};

const TAURI_CLI_VERSION: &str = "2.12.6";
const TAURI_CLI_BIN: &str = "cargo-tauri.exe";

fn main() -> anyhow::Result<()> {
    // 与 GUI 一样：启动时做一次数据迁移（旧版把数据摊在安装目录里）。
    let _ = ake_core::paths::prepare();
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("doctor") => doctor_cmd(&args[1..]),
        Some("projects") => projects_cmd(&args[1..]),
        Some("build") => build_cmd(&args[1..]),
        Some("-V") | Some("--version") => {
            println!("ake {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        _ => {
            usage();
            Ok(())
        }
    }
}

fn usage() {
    eprintln!(
        "ake {} — 本地 Tauri 2 打包器\n\n\
         用法：\n  \
         ake doctor [--tauri <path>]\n  \
         ake projects [--root <dir>]\n  \
         ake build --project <project.json> --target windows|android\n    \
         [--template <dir>] [--tauri <path>] [--build-root <dir>] [--cache-target <dir>]\n    \
         [--cargo-source <name>] [--cargo-mirror <url>] [--proxy <url> | --no-proxy] [--clean]\n\n\
         build 读取与 GUI 相同的 settings.json（代理三态、镜像、默认产物目录、日志保留），\n\
         并把日志与历史记录写进同一个数据根；命令行 flag 只覆盖本次。",
        env!("CARGO_PKG_VERSION")
    );
}

fn flag<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1))
        .map(String::as_str)
}

/// 与 GUI 同一个数据根：`%LOCALAPPDATA%\Ake\data`。
fn data_dir() -> PathBuf {
    ake_core::paths::data_root()
}

/// 安装后 `ake.exe` 与 `cargo-tauri.exe`、`template/` 同目录（与 GUI 的查找顺序一致）。
fn sibling(name: &str) -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let p = exe.parent()?.join(name);
    p.exists().then_some(p)
}

fn tauri_bin(args: &[String]) -> PathBuf {
    flag(args, "--tauri").map(PathBuf::from).unwrap_or_else(|| {
        sibling(TAURI_CLI_BIN).unwrap_or_else(|| {
            data_dir()
                .join("toolchain")
                .join("tauri-cli")
                .join(TAURI_CLI_VERSION)
                .join(TAURI_CLI_BIN)
        })
    })
}

fn template_dir(args: &[String]) -> PathBuf {
    flag(args, "--template").map(PathBuf::from).unwrap_or_else(|| {
        // 不用 exe 同目录的副本：Tauri dev 会把 resources 抄到 target/debug，
        // 那是带 `template/template` 死副本的旧快照。开发期取仓库根，安装期用 `--template`。
        let exe = std::env::current_exe().unwrap_or_default();
        exe.ancestors()
            .nth(3)
            .map(|p| p.join("template"))
            .unwrap_or_default()
    })
}

fn projects_cmd(args: &[String]) -> anyhow::Result<()> {
    let store = Store::new(
        flag(args, "--root")
            .map(PathBuf::from)
            .unwrap_or_else(Store::default_root),
    );
    let projects = store.list();
    if projects.is_empty() {
        println!("还没有项目（{}）", store.root().display());
        return Ok(());
    }
    for p in projects {
        println!("{:<24} {:<20} {}", p.id, p.name, p.identifier);
        println!("    {}", p.source_dir.display());
    }
    Ok(())
}

fn doctor_cmd(args: &[String]) -> anyhow::Result<()> {
    let checks = doctor::run(&DoctorCtx { tauri_bin: tauri_bin(args) });
    let width = checks.iter().map(|c| c.title.chars().count()).max().unwrap_or(8);
    for c in &checks {
        println!(
            "{} {:<width$}  {}",
            if c.ok { "[ok]" } else if c.blocking { "[!!]" } else { "[警告]" },
            c.title,
            c.detail,
            width = width
        );
        if let Some(hint) = &c.hint {
            println!("     修复：{hint}");
        }
    }
    let failed = checks.iter().filter(|c| !c.ok && c.blocking).count();
    let warned = checks.iter().filter(|c| !c.ok && !c.blocking).count();
    println!(
        "\n{} 项通过，{} 项需要处理，{} 项仅警告",
        checks.len() - failed - warned,
        failed,
        warned
    );
    if failed > 0 {
        std::process::exit(1);
    }
    Ok(())
}

fn build_cmd(args: &[String]) -> anyhow::Result<()> {
    let project_path = flag(args, "--project")
        .ok_or_else(|| anyhow::anyhow!("缺 --project <project.json>"))?;
    let target_name = flag(args, "--target").unwrap_or("windows");
    let target = Target::parse(target_name)
        .ok_or_else(|| anyhow::anyhow!("未知目标：{target_name}（windows | android）"))?;

    let project: Project = serde_json::from_str(&std::fs::read_to_string(project_path)?)?;

    // 与 GUI 同一份设置：代理三态、cargo/Gradle 镜像、默认产物目录、日志保留。
    // 命令行 flag 只覆盖本次，不回写设置。
    let settings = Settings::load();
    let mut opts = settings.prepare_options();
    if let Some(src) = flag(args, "--cargo-source") {
        opts.cargo_source = src.to_string();
    }
    if let Some(url) = flag(args, "--cargo-mirror") {
        opts.cargo_mirror = Some(url.to_string());
    }
    if let Some(px) = flag(args, "--proxy") {
        opts.proxy = Some(px.to_string());
    }
    if args.iter().any(|a| a == "--no-proxy") {
        opts.proxy = Some(String::new());
    }
    opts.clean = args.iter().any(|a| a == "--clean");

    let data = data_dir();
    let ctx = Ctx {
        template: template_dir(args),
        tauri_bin: tauri_bin(args),
        build_root: flag(args, "--build-root")
            .map(PathBuf::from)
            .unwrap_or_else(|| data.join("builds")),
        // 与 GUI 共用编译缓存：CLI 构建过的 crate 在 GUI 里也是热的。
        cache_target: Some(
            flag(args, "--cache-target")
                .map(PathBuf::from)
                .unwrap_or_else(|| data.join("cache").join("target")),
        ),
        data_root: data.clone(),
        gradle_home: Some(data.join("cache").join("gradle")),
        artifact_dir: settings.artifact_dir(),
    };

    println!("模板：{}", ctx.template.display());
    println!("工具：{}", ctx.tauri_bin.display());
    println!(
        "设置：代理 {}｜cargo 镜像 {}｜产物 {}｜历史保留 {} 条",
        match opts.proxy.as_deref() {
            None => "跟随系统",
            Some("") => "禁用",
            Some(p) => p,
        },
        opts.cargo_mirror.as_deref().unwrap_or("crates.io 直连"),
        ctx.artifact_dir
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "项目设置 / 桌面\\ake-out".into()),
        settings.log_keep
    );

    let blocking: Vec<_> = build::gate(&ctx, target)
        .into_iter()
        .filter(|c| !c.ok && c.blocking)
        .collect();
    if !blocking.is_empty() {
        for c in &blocking {
            eprintln!("[!!] {}：{}", c.title, c.detail);
            if let Some(h) = &c.hint {
                eprintln!("     修复：{h}");
            }
        }
        anyhow::bail!("体检未通过（{} 项），先修环境", blocking.len());
    }

    let canceller = Canceller::new();
    let mut stage = |s: &str| println!("\n== {s} ==");
    let mut line = |l: String| println!("{l}");
    let Finished { report, record } = job::run(
        Job {
            ctx: &ctx,
            project: &project,
            target,
            opts: &opts,
            canceller: &canceller,
            data: &data,
            log_keep: settings.log_keep,
        },
        Events { stage: &mut stage, line: &mut line },
    );

    println!("\n日志：{}", record.log.as_deref().unwrap_or("（写不出来）"));
    println!(
        "历史：{}",
        ake_core::history::record_path(&data, &project.crate_slug(), &record.target, record.started)
            .display()
    );

    let report = report.map_err(|e| anyhow::anyhow!("构建失败：{e}"))?;
    println!("构建目录：{}", report.dir.display());
    if report.artifacts.is_empty() {
        anyhow::bail!("退出码 {}，但没有找到产物", report.code);
    }
    for a in &report.artifacts {
        println!("产物：{}", a.display());
    }
    for c in &report.copied {
        println!("已复制：{}", c.display());
    }
    if report.copied.is_empty() && !report.artifacts.is_empty() {
        println!("（复制到产物目录失败，请检查 artifactDir 权限）");
    }
    if report.code != 0 {
        anyhow::bail!("构建失败，退出码 {}", report.code);
    }
    Ok(())
}

#[allow(dead_code)]
fn ensure_dir(p: &Path) -> anyhow::Result<()> {
    std::fs::create_dir_all(p)?;
    Ok(())
}
