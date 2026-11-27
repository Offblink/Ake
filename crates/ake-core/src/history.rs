//! 构建历史：`<data>/logs/<slug>/<target>-<started>.{json,log}`。
//!
//! `.log` 是完整输出，`.json` 是这条构建的元数据（目标、耗时、退出码、产物）。
//! 两者同目录同前缀，prune 一起删，不会出现"列表里有记录但日志已经没了"。

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BuildRecord {
    /// `windows` / `android`。
    pub target: String,
    /// Unix 秒（构建开始）。
    pub started: u64,
    pub elapsed_ms: u64,
    /// 构建进程退出码；`-1` 表示启动阶段就失败了。
    pub code: i32,
    /// 工作区目录。
    pub dir: String,
    /// 构建目录里的原始产物。
    pub artifacts: Vec<String>,
    /// 复制到产物目录后的路径。
    pub copied: Vec<String>,
    /// 日志文件；写不出来时为空。
    pub log: Option<String>,
}

pub fn root(data: &Path) -> PathBuf {
    data.join("logs")
}

pub fn project_dir(data: &Path, slug: &str) -> PathBuf {
    root(data).join(slug)
}

/// 日志文件路径（与 record 同前缀）。
pub fn log_path(data: &Path, slug: &str, target: &str, started: u64) -> PathBuf {
    project_dir(data, slug).join(format!("{target}-{started}.log"))
}

pub fn record_path(data: &Path, slug: &str, target: &str, started: u64) -> PathBuf {
    project_dir(data, slug).join(format!("{target}-{started}.json"))
}

/// 原子写记录（先 `.tmp` 再改名），失败只报错不 panic。
pub fn save(data: &Path, slug: &str, rec: &BuildRecord) -> std::io::Result<PathBuf> {
    let dir = project_dir(data, slug);
    fs::create_dir_all(&dir)?;
    let path = record_path(data, slug, &rec.target, rec.started);
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, serde_json::to_string_pretty(rec)?)?;
    fs::rename(&tmp, &path)?;
    Ok(path)
}

/// 最近 `limit` 条，新的在前。坏记录跳过——历史不该让界面起不来。
pub fn list(data: &Path, slug: &str, limit: usize) -> Vec<BuildRecord> {
    let dir = project_dir(data, slug);
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut recs: Vec<(u64, BuildRecord)> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().and_then(|x| x.to_str()) == Some("json"))
        .filter_map(|p| {
            let raw = fs::read_to_string(&p).ok()?;
            let rec: BuildRecord = serde_json::from_str(&raw).ok()?;
            Some((rec.started, rec))
        })
        .collect();
    recs.sort_by(|a, b| b.0.cmp(&a.0));
    recs.into_iter().take(limit).map(|(_, r)| r).collect()
}

/// 删除一条记录与同名日志。记录不存在也算成功（幂等）；返回实际删掉的文件数。
pub fn remove(data: &Path, slug: &str, target: &str, started: u64) -> std::io::Result<usize> {
    let dir = project_dir(data, slug);
    let mut removed = 0;
    for path in [
        record_path(data, slug, target, started),
        dir.join(format!("{target}-{started}.log")),
    ] {
        match fs::remove_file(path) {
            Ok(()) => removed += 1,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
    }
    Ok(removed)
}

/// 只保留最近 `keep` 条（按 started 倒序），json 与 log 一起删。
pub fn prune(data: &Path, slug: &str, keep: usize) {
    let dir = project_dir(data, slug);
    let Ok(entries) = fs::read_dir(&dir) else {
        return;
    };
    let mut recs: Vec<(u64, PathBuf)> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().and_then(|x| x.to_str()) == Some("json"))
        .filter_map(|p| {
            let raw = fs::read_to_string(&p).ok()?;
            let rec: BuildRecord = serde_json::from_str(&raw).ok()?;
            Some((rec.started, p))
        })
        .collect();
    recs.sort_by(|a, b| b.0.cmp(&a.0));
    for (_, json) in recs.into_iter().skip(keep) {
        let _ = fs::remove_file(&json);
        if let Some(stem) = json.file_stem() {
            let _ = fs::remove_file(dir.join(format!("{}.log", stem.to_string_lossy())));
        }
    }
    prune_orphan_logs(&dir);
}

/// 构建中途被杀会留下没有 `.json` 的日志。只清比最老保留记录还旧的，
/// 免得把"正在写记录"的那次也删了。
fn prune_orphan_logs(dir: &Path) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let files: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    let mut known: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut oldest = u64::MAX;
    for p in &files {
        if p.extension().and_then(|x| x.to_str()) != Some("json") {
            continue;
        }
        let Some(rec) = fs::read_to_string(p)
            .ok()
            .and_then(|raw| serde_json::from_str::<BuildRecord>(&raw).ok())
        else {
            continue;
        };
        oldest = oldest.min(rec.started);
        if let Some(stem) = p.file_stem() {
            known.insert(stem.to_string_lossy().to_string());
        }
    }
    if oldest == u64::MAX {
        return;
    }
    for p in files {
        if p.extension().and_then(|x| x.to_str()) != Some("log") {
            continue;
        }
        let Some(stem) = p.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        if known.contains(stem) {
            continue;
        }
        let started = stem
            .rsplit_once('-')
            .and_then(|(_, n)| n.parse::<u64>().ok())
            .unwrap_or(u64::MAX);
        if started < oldest {
            let _ = fs::remove_file(&p);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rec(target: &str, started: u64, code: i32) -> BuildRecord {
        BuildRecord {
            target: target.into(),
            started,
            elapsed_ms: 1234,
            code,
            dir: r"C:\builds\demo".into(),
            artifacts: vec!["a.exe".into()],
            copied: vec![],
            log: Some("x.log".into()),
        }
    }

    #[test]
    fn saves_lists_and_prunes_pairs() {
        let data = std::env::temp_dir().join(format!("ake-history-{}", std::process::id()));
        let _ = fs::remove_dir_all(&data);
        for i in 1..=3u64 {
            let r = rec("windows", 1000 + i, if i == 2 { 1 } else { 0 });
            save(&data, "demo", &r).unwrap();
            fs::write(log_path(&data, "demo", "windows", 1000 + i), b"log").unwrap();
        }

        let got = list(&data, "demo", 10);
        assert_eq!(got.len(), 3);
        assert_eq!(got[0].started, 1003, "新的在前");
        assert_eq!(got[1].code, 1, "失败记录也要在历史里");

        prune(&data, "demo", 2);
        let got = list(&data, "demo", 10);
        assert_eq!(got.len(), 2);
        assert_eq!(got.last().unwrap().started, 1002);
        assert!(!log_path(&data, "demo", "windows", 1001).exists(), "日志要跟着删");
        assert!(log_path(&data, "demo", "windows", 1002).exists());

        // 不同项目互不影响。
        assert!(list(&data, "other", 10).is_empty());
        let _ = fs::remove_dir_all(&data);
    }

    #[test]
    fn removes_record_and_log_pair() {
        let data = std::env::temp_dir().join(format!("ake-history-del-{}", std::process::id()));
        let _ = fs::remove_dir_all(&data);
        for i in 1..=2u64 {
            save(&data, "demo", &rec("windows", 2000 + i, 0)).unwrap();
            fs::write(log_path(&data, "demo", "windows", 2000 + i), b"log").unwrap();
        }

        assert_eq!(remove(&data, "demo", "windows", 2002).unwrap(), 2);
        assert!(!record_path(&data, "demo", "windows", 2002).exists());
        assert!(!log_path(&data, "demo", "windows", 2002).exists());
        assert_eq!(list(&data, "demo", 10).len(), 1);

        // 重复删 / 删不存在的：幂等，不报错。
        assert_eq!(remove(&data, "demo", "windows", 2002).unwrap(), 0);
        assert_eq!(remove(&data, "demo", "windows", 9999).unwrap(), 0);
        let _ = fs::remove_dir_all(&data);
    }

    #[test]
    fn bad_record_is_skipped() {
        let data = std::env::temp_dir().join(format!("ake-history-bad-{}", std::process::id()));
        let _ = fs::remove_dir_all(&data);
        save(&data, "demo", &rec("android", 5, 0)).unwrap();
        fs::write(record_path(&data, "demo", "android", 6), b"{not json").unwrap();
        let got = list(&data, "demo", 10);
        assert_eq!(got.len(), 1, "坏记录跳过而不是让整个列表失败");
        let _ = fs::remove_dir_all(&data);
    }
}
