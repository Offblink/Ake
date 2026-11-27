//! 项目存储：`%APPDATA%\Ake\projects\<id>\project.json`。
//!
//! 一个项目一个目录，方便以后把产物、日志放进同目录。

use crate::model::Project;
use std::fs;
use std::path::{Path, PathBuf};

pub struct Store {
    root: PathBuf,
}

impl Store {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    /// 默认位置：`%APPDATA%\Ake\projects`。
    pub fn default_root() -> PathBuf {
        std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."))
            .join("Ake")
            .join("projects")
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    fn path_of(&self, id: &str) -> PathBuf {
        self.root.join(id).join("project.json")
    }

    pub fn list(&self) -> Vec<Project> {
        let Ok(entries) = fs::read_dir(&self.root) else {
            return Vec::new();
        };
        let mut out: Vec<Project> = entries
            .flatten()
            .filter(|e| e.path().is_dir())
            .filter_map(|e| {
                let raw = fs::read_to_string(e.path().join("project.json")).ok()?;
                serde_json::from_str(&raw).ok()
            })
            .collect();
        out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
        out
    }

    pub fn load(&self, id: &str) -> anyhow::Result<Project> {
        let raw = fs::read_to_string(self.path_of(id))?;
        Ok(serde_json::from_str(&raw)?)
    }

    /// 原子写：先写 `.tmp` 再改名，避免半截文件。
    pub fn save(&self, project: &Project) -> anyhow::Result<()> {
        let mut project = project.clone();
        project.normalize();
        project
            .validate()
            .map_err(|e| anyhow::anyhow!("{e}"))?;
        let dir = self.root.join(&project.id);
        fs::create_dir_all(&dir)?;
        let json = serde_json::to_string_pretty(&project)?;
        let tmp = dir.join("project.json.tmp");
        fs::write(&tmp, json)?;
        fs::rename(tmp, dir.join("project.json"))?;
        Ok(())
    }

    pub fn delete(&self, id: &str) -> anyhow::Result<()> {
        fs::remove_dir_all(self.root.join(id))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp_root(tag: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("ake-store-test-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&p);
        p
    }

    fn sample(id: &str) -> Project {
        let src = std::env::temp_dir().join(format!("ake-src-{id}"));
        fs::create_dir_all(&src).unwrap();
        fs::write(src.join("index.html"), b"<html></html>").unwrap();
        serde_json::from_value(serde_json::json!({
            "id": id,
            "name": format!("Demo {id}"),
            "identifier": "com.ake.demo",
            "sourceDir": src.to_string_lossy(),
        }))
        .unwrap()
    }

    #[test]
    fn save_list_load_delete() {
        let root = tmp_root("crud");
        let store = Store::new(&root);

        let a = sample("a");
        let b = sample("b");
        store.save(&b).unwrap();
        store.save(&a).unwrap();

        let listed = store.list();
        assert_eq!(listed.len(), 2);
        assert_eq!(listed[0].id, "a", "按名字排序");

        let loaded = store.load("a").unwrap();
        assert_eq!(loaded.identifier, "com.ake.demo");

        store.delete("a").unwrap();
        assert_eq!(store.list().len(), 1);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn rejects_invalid_project() {
        let root = tmp_root("reject");
        let store = Store::new(&root);
        let mut p = sample("bad");
        p.identifier = "ake".into(); // 只有一段
        assert!(store.save(&p).is_err(), "保存时必须校验 identifier");
        let _ = fs::remove_dir_all(&root);
    }
}
