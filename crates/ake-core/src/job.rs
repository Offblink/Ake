//! 一次完整构建会话：日志落盘 + 历史记录 + 按 `log_keep` 裁剪。
//!
//! GUI 与 CLI 都走这里——以前这段逻辑只写在 Tauri 命令里，CLI 构建不进历史、
//! 也不读设置，两边行为会漂。壳层只负责把事件转成 UI 消息。

use crate::build::{self, Ctx, Hooks, Report};
use crate::history::{self, BuildRecord};
use crate::model::{Project, Target};
use crate::runner::Canceller;
use crate::workspace::PrepareOptions;
use std::cell::RefCell;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

pub struct Job<'a> {
    pub ctx: &'a Ctx,
    pub project: &'a Project,
    pub target: Target,
    pub opts: &'a PrepareOptions,
    pub canceller: &'a Canceller,
    /// 数据根：日志与历史都写在 `<data>/logs/<slug>/`。
    pub data: &'a Path,
    /// 保留最近多少条历史（来自设置页）。
    pub log_keep: usize,
}

pub struct Events<'a> {
    pub stage: &'a mut dyn FnMut(&str),
    pub line: &'a mut dyn FnMut(String),
}

pub struct Finished {
    /// 启动阶段失败是 `Err`；此时历史里仍有一条 `code:-1`，日志也写了原因。
    pub report: anyhow::Result<Report>,
    pub record: BuildRecord,
}

pub fn run(job: Job<'_>, events: Events<'_>) -> Finished {
    let Events { stage: on_stage, line: on_line } = events;
    let slug = job.project.crate_slug();
    let started = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);

    let (log, log_error) = Log::open(job.data, &slug, job.target, started);
    let log_path = log.path_string();

    let mut stage = |name: &str| {
        log.stage(name);
        on_stage(name);
    };
    let mut line = |text: String| {
        log.line(&text);
        on_line(text);
    };
    if let Some(err) = log_error {
        line(err);
    }

    let began = Instant::now();
    let report = build::build(
        job.ctx,
        job.project,
        job.target,
        job.opts,
        &mut Hooks { stage: &mut stage, line: &mut line },
        job.canceller,
    );

    let record = match &report {
        Ok(r) => BuildRecord {
            target: job.target.slug().to_string(),
            started,
            elapsed_ms: began.elapsed().as_millis() as u64,
            code: r.code,
            dir: r.dir.display().to_string(),
            artifacts: r.artifacts.iter().map(|p| p.display().to_string()).collect(),
            copied: r.copied.iter().map(|p| p.display().to_string()).collect(),
            log: log_path.clone(),
        },
        Err(e) => {
            // 启动阶段就失败（模板缺失、命令不存在…）：也记一条，历史里能看到。
            line(format!("错误：{e}"));
            BuildRecord {
                target: job.target.slug().to_string(),
                started,
                elapsed_ms: began.elapsed().as_millis() as u64,
                code: -1,
                dir: String::new(),
                artifacts: Vec::new(),
                copied: Vec::new(),
                log: log_path.clone(),
            }
        }
    };

    let _ = history::save(job.data, &slug, &record);
    history::prune(job.data, &slug, job.log_keep);
    Finished { report, record }
}

/// 构建日志：与历史记录同前缀；写不出来不影响构建，只往控制台报一句。
struct Log {
    path: Option<PathBuf>,
    file: RefCell<Option<fs::File>>,
}

impl Log {
    fn open(data: &Path, slug: &str, target: Target, started: u64) -> (Self, Option<String>) {
        let path = history::log_path(data, slug, target.slug(), started);
        let opened = (|| -> std::io::Result<fs::File> {
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::File::create(&path)
        })();
        match opened {
            Ok(f) => (
                Self { path: Some(path), file: RefCell::new(Some(f)) },
                None,
            ),
            Err(e) => (
                Self { path: None, file: RefCell::new(None) },
                Some(format!("警告：无法写构建日志：{e}")),
            ),
        }
    }

    fn write(&self, text: &str) {
        if let Some(f) = self.file.borrow_mut().as_mut() {
            let _ = writeln!(f, "{text}");
        }
    }

    fn stage(&self, name: &str) {
        self.write(&format!("\n== {name} =="));
    }

    fn line(&self, text: &str) {
        self.write(text);
    }

    fn path_string(&self) -> Option<String> {
        self.path.as_ref().map(|p| p.display().to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Project;

    fn tmp(tag: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("ake-job-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        p
    }

    fn demo_project(root: &Path) -> Project {
        fs::create_dir_all(root.join("dist")).unwrap();
        fs::write(root.join("index.html"), "<html></html>").unwrap();
        let raw = format!(
            r#"{{"id":"demo","name":"Demo","identifier":"com.x.demo",
                 "sourceDir":{},"targets":{{}}}}"#,
            serde_json::to_string(&root.display().to_string()).unwrap()
        );
        serde_json::from_str(&raw).unwrap()
    }

    #[test]
    fn failed_build_still_writes_log_and_history() {
        let root = tmp("fail");
        let data = root.join("data");
        let project = demo_project(&root);
        let ctx = Ctx {
            // 模板不存在 → workspace::prepare 立即失败。
            template: root.join("missing-template"),
            tauri_bin: root.join("cargo-tauri.exe"),
            build_root: data.join("builds"),
            cache_target: None,
            data_root: data.clone(),
            gradle_home: None,
            artifact_dir: None,
        };
        let canceller = Canceller::new();
        let mut stage = |_: &str| {};
        let mut line = |_: String| {};
        let finished = run(
            Job {
                ctx: &ctx,
                project: &project,
                target: Target::Windows,
                opts: &PrepareOptions::default(),
                canceller: &canceller,
                data: &data,
                log_keep: 20,
            },
            Events { stage: &mut stage, line: &mut line },
        );

        assert!(finished.report.is_err());
        assert_eq!(finished.record.code, -1);
        assert_eq!(finished.record.target, "windows");

        let log = finished.record.log.expect("失败也要有日志路径");
        let log_text = fs::read_to_string(&log).unwrap();
        assert!(log_text.contains("错误："), "{log_text}");

        let records = history::list(&data, &project.crate_slug(), 10);
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].code, -1);
        let _ = fs::remove_dir_all(&root);
    }
}
