//! 路径：数据根与安装根分开。
//!
//! 历史教训：NSIS 默认把程序装到 `%LOCALAPPDATA%\Ake`，而 Ake 的数据（toolchain、
//! 共享 target 缓存、builds、logs、keystores）也摊在同一个目录里——覆盖安装与卸载
//! 跟用户数据互相踩。现在数据统一收到 `%LOCALAPPDATA%\Ake\data`，首次启动把旧位置
//! 的条目 rename 进来（同卷瞬时；失败就留在原地，不阻断启动）。

use std::fs;
use std::path::{Path, PathBuf};

/// 数据子目录名（相对安装根）。
pub const DATA_DIR: &str = "data";

/// 旧版摊在安装根下的条目，迁移时搬进 `data/`。
const LEGACY_ITEMS: [&str; 6] = [
    "toolchain",
    "cache",
    "builds",
    "logs",
    "keystores",
    "settings.json",
];

pub fn local_appdata() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

/// 程序目录（也是 NSIS 安装目录）：`%LOCALAPPDATA%\Ake`。
pub fn install_root() -> PathBuf {
    local_appdata().join("Ake")
}

/// 数据根：`%LOCALAPPDATA%\Ake\data`。纯计算，不碰磁盘。
pub fn data_root() -> PathBuf {
    install_root().join(DATA_DIR)
}

/// 启动时调用一次：建目录 + 把旧位置的数据搬进来。
///
/// 迁移**不能**塞在 `data_root()` 里——那样单测、CLI 的一次路径查询就会
/// 去改用户磁盘。调用方是 `ake-app` 的 `run()` 与 `ake-cli` 的 `main()`。
pub fn prepare() -> PathBuf {
    let root = data_root();
    migrate_into(&install_root(), &root);
    root
}

/// 把 `src` 下的旧条目搬进 `dest`。幂等：目标已存在就跳过，源不存在也跳过。
pub fn migrate_into(src: &Path, dest: &Path) {
    if src == dest {
        return;
    }
    let _ = fs::create_dir_all(dest);
    for name in LEGACY_ITEMS {
        let from = src.join(name);
        if !from.exists() {
            continue;
        }
        let to = dest.join(name);
        if to.exists() {
            // 两边都有（迁移到一半崩过）：保留新位置，旧的不动，留给人工处置。
            continue;
        }
        let _ = fs::rename(&from, &to);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn data_root_is_below_install_root() {
        let install = install_root();
        assert_eq!(data_root(), install.join(DATA_DIR));
        assert_ne!(data_root(), install, "数据根不能等于程序目录");
        // 纯路径计算：不建目录、不迁移（单测不该碰用户磁盘）。
    }

    /// 迁移只搬已知条目；程序文件不动；目标已存在时源保留。
    #[test]
    fn migration_moves_known_items_only() {
        let root = std::env::temp_dir().join(format!("ake-paths-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let src = root.join("install");
        let dest = src.join(DATA_DIR);
        fs::create_dir_all(src.join("logs")).unwrap();
        fs::create_dir_all(src.join("cache")).unwrap();
        fs::write(src.join("ake-app.exe"), b"exe").unwrap();
        fs::write(src.join("settings.json"), b"{}").unwrap();
        fs::write(src.join("logs").join("a.log"), b"x").unwrap();
        // 目标里已经有 cache：不能把旧的搬进来覆盖。
        fs::create_dir_all(&dest).unwrap();
        fs::write(dest.join("cache"), b"keep").unwrap();

        migrate_into(&src, &dest);

        assert!(!src.join("logs").exists(), "logs 应被搬走");
        assert!(dest.join("logs").join("a.log").is_file());
        assert!(!src.join("settings.json").exists(), "settings.json 也要搬");
        assert!(src.join("cache").exists(), "目标已存在时源不搬");
        assert!(src.join("ake-app.exe").is_file(), "程序文件不搬");

        // 幂等：再跑一次不报错也不改结果。
        migrate_into(&src, &dest);
        assert!(dest.join("logs").join("a.log").is_file());
        let _ = fs::remove_dir_all(&root);
    }
}
