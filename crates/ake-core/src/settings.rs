//! 全局设置：`%LOCALAPPDATA%\Ake\settings.json`。
//!
//! 只放**跨项目**的东西（镜像、代理、默认产物目录、日志保留）。
//! 项目级配置一律在 `project.json`，不要往这里塞。

use crate::workspace::PrepareOptions;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

/// Gradle 发行版镜像默认值：`services.gradle.org` 在国内经常不可达。
pub const DEFAULT_GRADLE_MIRROR: &str = "https://mirrors.cloud.tencent.com/gradle";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    /// `system`（继承系统代理）| `custom`（用下面的 proxy）| `off`（显式禁用）。
    pub proxy_mode: String,
    /// `proxy_mode = custom` 时生效，形如 `http://127.0.0.1:7897`。
    pub proxy: String,
    /// cargo 稀疏索引镜像，空 = crates.io 直连。
    pub cargo_mirror: String,
    /// Gradle 发行版镜像前缀，空 = 官方源。
    pub gradle_mirror: String,
    /// 项目没指定产物目录时复制到这里，空 = `桌面\ake-out`。
    pub artifact_dir: String,
    /// 保留最近多少份构建日志。
    pub log_keep: usize,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            proxy_mode: "system".into(),
            proxy: String::new(),
            cargo_mirror: String::new(),
            gradle_mirror: DEFAULT_GRADLE_MIRROR.into(),
            artifact_dir: String::new(),
            log_keep: 20,
        }
    }
}

impl Settings {
    /// 跟着数据根走：`<data>/settings.json`（旧位置由 `paths` 迁移）。
    pub fn default_path() -> PathBuf {
        crate::paths::data_root().join("settings.json")
    }

    /// 读不到 / 坏文件一律回默认值——设置坏了不该让应用起不来。
    pub fn load() -> Self {
        Self::load_from(&Self::default_path())
    }

    pub fn load_from(path: &Path) -> Self {
        fs::read_to_string(path)
            .ok()
            .and_then(|raw| serde_json::from_str(&raw).ok())
            .map(|mut s: Self| {
                s.normalize();
                s
            })
            .unwrap_or_default()
    }

    /// 原子写 + 校验；失败只返回错误，调用方决定怎么提示。
    pub fn save(&self) -> anyhow::Result<()> {
        let mut s = self.clone();
        s.normalize();
        s.validate()?;
        let path = Self::default_path();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, serde_json::to_string_pretty(&s)?)?;
        fs::rename(tmp, &path)?;
        Ok(())
    }

    pub fn normalize(&mut self) {
        self.proxy_mode = match self.proxy_mode.trim() {
            "custom" => "custom",
            "off" => "off",
            _ => "system",
        }
        .to_string();
        self.proxy = self.proxy.trim().to_string();
        self.cargo_mirror = self.cargo_mirror.trim().to_string();
        self.gradle_mirror = self.gradle_mirror.trim().to_string();
        self.artifact_dir = self.artifact_dir.trim().to_string();
        self.log_keep = self.log_keep.clamp(1, 100);
    }

    pub fn validate(&self) -> anyhow::Result<()> {
        if self.proxy_mode == "custom" && self.proxy.is_empty() {
            anyhow::bail!("代理模式为「自定义」时必须填代理地址");
        }
        if !self.proxy.is_empty() && !self.proxy.contains("://") {
            anyhow::bail!("代理地址需带协议头，如 http://127.0.0.1:7897");
        }
        if !self.cargo_mirror.is_empty() && !self.cargo_mirror.starts_with("http") {
            anyhow::bail!("cargo 镜像需是 http(s) 地址");
        }
        if !self.gradle_mirror.is_empty() && !self.gradle_mirror.starts_with("http") {
            anyhow::bail!("Gradle 镜像需是 http(s) 地址");
        }
        Ok(())
    }

    /// 传给 cargo 的代理：`None` 继承系统代理，`Some("")` 显式禁用。
    pub fn proxy_spec(&self) -> Option<String> {
        match self.proxy_mode.as_str() {
            "off" => Some(String::new()),
            "custom" if !self.proxy.is_empty() => Some(self.proxy.clone()),
            _ => None,
        }
    }

    /// 默认产物目录；空串表示用 `build::default_artifact_dir()`。
    pub fn artifact_dir(&self) -> Option<PathBuf> {
        (!self.artifact_dir.is_empty()).then(|| PathBuf::from(&self.artifact_dir))
    }

    pub fn prepare_options(&self) -> PrepareOptions {
        PrepareOptions {
            cargo_source: "crates-io".into(),
            cargo_mirror: (!self.cargo_mirror.is_empty()).then(|| self.cargo_mirror.clone()),
            proxy: self.proxy_spec(),
            gradle_mirror: (!self.gradle_mirror.is_empty()).then(|| self.gradle_mirror.clone()),
            clean: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(tag: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("ake-settings-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&p);
        p
    }

    #[test]
    fn defaults_are_sane() {
        let s = Settings::default();
        assert_eq!(s.proxy_mode, "system");
        assert_eq!(s.proxy_spec(), None, "跟随系统 = 不写代理配置");
        assert_eq!(s.log_keep, 20);
        assert_eq!(s.artifact_dir(), None);
    }

    #[test]
    fn proxy_modes_map_to_cargo_semantics() {
        let mut s = Settings::default();
        s.proxy_mode = "off".into();
        assert_eq!(s.proxy_spec().as_deref(), Some(""), "off 必须显式写空串");

        s.proxy_mode = "custom".into();
        s.proxy = " http://127.0.0.1:7897 ".into();
        s.normalize();
        assert_eq!(s.proxy_spec().as_deref(), Some("http://127.0.0.1:7897"));
        assert!(s.validate().is_ok());

        // 自定义但没填地址是配置错误，不能静默退回系统代理。
        let mut bad = s.clone();
        bad.proxy.clear();
        assert!(bad.validate().is_err());
    }

    #[test]
    fn roundtrip_and_clamp() {
        let dir = tmp("roundtrip");
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");
        let mut s = Settings::default();
        s.cargo_mirror = "https://rsproxy.cn/index/".into();
        s.artifact_dir = "D:/out".into();
        s.log_keep = 0; // 归一化时夹到 1

        fs::write(&path, serde_json::to_string_pretty(&s).unwrap()).unwrap();
        let loaded = Settings::load_from(&path);
        assert_eq!(loaded.cargo_mirror, "https://rsproxy.cn/index/");
        assert_eq!(loaded.artifact_dir(), Some(PathBuf::from("D:/out")));
        assert_eq!(loaded.log_keep, 1);

        let opts = loaded.prepare_options();
        assert_eq!(opts.cargo_mirror.as_deref(), Some("https://rsproxy.cn/index/"));
        assert!(opts.cargo_source == "crates-io");

        // 坏文件回默认值，不能 panic。
        fs::write(&path, b"{ not json").unwrap();
        assert_eq!(Settings::load_from(&path), Settings::default());
        let _ = fs::remove_dir_all(&dir);
    }
}
