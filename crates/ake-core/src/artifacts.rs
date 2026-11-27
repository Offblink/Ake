//! 产物目录扫描：给「产物」视图列出已发布的安装包。
//!
//! 只扫一层——Ake 发布产物时是平铺复制，不递归，避免把构建目录里的中间件也列出来。

use serde::Serialize;
use std::path::Path;
use std::time::UNIX_EPOCH;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Artifact {
    pub path: String,
    pub name: String,
    /// `apk` / `aab` / `nsis` / `msi` / `exe`
    pub kind: String,
    pub size: u64,
    /// 修改时间，Unix 秒；读不到时 0。
    pub modified: u64,
}

/// 目录不存在时返回空列表：还没有构建过是正常状态，不是错误。
pub fn scan(dir: &Path) -> Vec<Artifact> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for e in entries.flatten() {
        let path = e.path();
        if !path.is_file() {
            continue;
        }
        let Some(kind) = kind_of(&path) else { continue };
        let meta = e.metadata().ok();
        let size = meta.as_ref().map(|m| m.len()).unwrap_or(0);
        let modified = meta
            .as_ref()
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
            .unwrap_or(0);
        out.push(Artifact {
            path: path.display().to_string(),
            name: path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(),
            kind: kind.to_string(),
            size,
            modified,
        });
    }
    // 新的在上：刚打完的包就在第一行。
    out.sort_by(|a, b| b.modified.cmp(&a.modified).then_with(|| a.name.cmp(&b.name)));
    out
}

fn kind_of(path: &Path) -> Option<&'static str> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    match ext.as_str() {
        "apk" => Some("apk"),
        "aab" => Some("aab"),
        "msi" => Some("msi"),
        "exe" => {
            let name = path.file_name()?.to_string_lossy().to_ascii_lowercase();
            // NSIS 产物固定叫 `<Product>_<ver>_<arch>-setup.exe`；其它 exe 不一定是安装包。
            Some(if name.ends_with("-setup.exe") || name.contains("setup") { "nsis" } else { "exe" })
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scans_and_sorts() {
        let dir = std::env::temp_dir().join(format!("ake-artifacts-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for (name, bytes) in [
            ("Hello Ake_0.1.0_x64-setup.exe", 100u64),
            ("app-universal-release.apk", 200),
            ("note.txt", 5),
        ] {
            std::fs::write(dir.join(name), vec![0u8; bytes as usize]).unwrap();
        }
        // 让 APK 的 mtime 明确更新，避免同秒写入导致排序不确定。
        let apk = dir.join("app-universal-release.apk");
        let t = std::time::SystemTime::now() + std::time::Duration::from_secs(5);
        std::fs::File::options().write(true).open(&apk).unwrap().set_modified(t).unwrap();

        let list = scan(&dir);
        assert_eq!(list.len(), 2, "txt 不算产物：{list:?}");
        assert_eq!(list[0].kind, "apk");
        assert_eq!(list[0].size, 200);
        assert_eq!(list[1].kind, "nsis");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_dir_is_empty() {
        assert!(scan(Path::new("C:/definitely/not/here")).is_empty());
    }
}
