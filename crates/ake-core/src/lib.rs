//! Ake 打包引擎。
//!
//! 无 GUI 依赖，可被 CLI 与 Tauri 壳同时使用。
//! 分层：`model`（数据与校验）→ `workspace`（准备构建目录）→ `conf`（生成 tauri.conf.json）
//! → `runner`（子进程 + 日志流）→ `artifacts`（产物扫描）。

pub mod adb;
pub mod artifacts;
pub mod build;
pub mod conf;
pub mod doctor;
pub mod history;
pub mod job;
pub mod model;
pub mod net;
pub mod paths;
pub mod runner;
pub mod settings;
pub mod signing;
pub mod spawn;
pub mod store;
pub mod workspace;

pub use model::{Project, Target, WindowConf};
