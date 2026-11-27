//! Android 签名：没有签名配置，`tauri android build --apk` 只会产出
//! `app-universal-release-unsigned.apk`——装不上。这里负责：
//!
//! 1. 首次构建时用 `keytool` 生成一个自签名 keystore（每个项目一个）；
//! 2. 写 `gen/android/keystore.properties`；
//! 3. 把 `signingConfigs` / `signingConfig` 注入 `app/build.gradle.kts`。
//!
//! 自签名 ≠ 上架用的 upload key。Play 商店要单独的 upload key，这里只保证
//! `adb install` 能装上、能发给朋友测。

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KeystoreProfile {
    pub store_file: String,
    pub alias: String,
    pub password: String,
}

/// keystore 与密码放一起：两者都不加密时，泄露面就是"这个用户"。
/// 目录用 icacls 收紧到当前用户，够用于自签名密钥。
pub fn profile_dir(data_root: &Path) -> PathBuf {
    data_root.join("keystores")
}

pub fn ensure_keystore(
    data_root: &Path,
    project_id: &str,
    java_home: Option<&Path>,
) -> anyhow::Result<KeystoreProfile> {
    let dir = profile_dir(data_root);
    fs::create_dir_all(&dir)?;
    let store = dir.join(format!("{project_id}.p12"));
    let meta = dir.join(format!("{project_id}.json"));

    if store.is_file() && meta.is_file() {
        let raw = fs::read_to_string(&meta)?;
        return Ok(serde_json::from_str(&raw)?);
    }

    let keytool = java_home
        .map(|h| h.join("bin").join("keytool.exe"))
        .filter(|p| p.is_file())
        .unwrap_or_else(|| PathBuf::from("keytool"));

    let password = random_password(24);
    let alias = "ake".to_string();
    let out = crate::spawn::command(&keytool)
        .args([
            "-genkeypair",
            "-keystore",
            &store.to_string_lossy(),
            "-storetype",
            "PKCS12",
            "-alias",
            &alias,
            "-keyalg",
            "RSA",
            "-keysize",
            "2048",
            "-validity",
            "10000",
            "-storepass",
            &password,
            "-keypass",
            &password,
            "-dname",
            "CN=Ake, O=Ake, C=CN",
        ])
        .output()?;
    if !out.status.success() {
        anyhow::bail!(
            "keytool 生成 keystore 失败：{}",
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }

    let profile = KeystoreProfile {
        store_file: store.to_string_lossy().replace('\\', "/"),
        alias,
        password,
    };
    fs::write(&meta, serde_json::to_string_pretty(&profile)?)?;
    restrict_to_current_user(&dir);
    Ok(profile)
}

/// 写 `gen/android/keystore.properties` 并改 gradle 脚本。
pub fn apply(gen_android: &Path, profile: &KeystoreProfile) -> anyhow::Result<()> {
    let props = gen_android.join("keystore.properties");
    // 同样只在变化时写：Gradle 的配置缓存会看输入文件的 mtime。
    crate::workspace::write_if_changed(
        &props,
        format!(
            "password={}\nkeyAlias={}\nstoreFile={}\n",
            profile.password, profile.alias, profile.store_file
        )
        .as_bytes(),
    )?;

    let gradle = gen_android.join("app").join("build.gradle.kts");
    let text = fs::read_to_string(&gradle)?;
    let patched = patch_gradle(&text);
    if patched != text {
        fs::write(&gradle, patched)?;
    }
    Ok(())
}

/// 纯文本注入，便于单测。
pub fn patch_gradle(text: &str) -> String {
    let mut out = text.to_string();

    // 模板本身已经 import 了 java.util.Properties（AGP 生成），
    // 只补缺失的那一行，否则重复导入会让 Kotlin DSL 编译失败。
    let mut header = String::new();
    if !out.contains("import java.io.FileInputStream") {
        header.push_str("import java.io.FileInputStream\n");
    }
    if !out.contains("import java.util.Properties") {
        header.push_str("import java.util.Properties\n");
    }
    if !header.is_empty() {
        out = format!("{header}{out}");
    }

    if !out.contains("signingConfigs {") {
        let configs = r#"    signingConfigs {
        create("akeRelease") {
            val props = Properties()
            val f = rootProject.file("keystore.properties")
            if (f.exists()) {
                FileInputStream(f).use { props.load(it) }
                storeFile = file(props.getProperty("storeFile"))
                storePassword = props.getProperty("password")
                keyAlias = props.getProperty("keyAlias")
                keyPassword = props.getProperty("password")
            }
        }
    }

"#;
        if let Some(pos) = out.find("    buildTypes {") {
            out.insert_str(pos, configs);
        }
    }

    if !out.contains("signingConfig = signingConfigs.getByName(\"akeRelease\")") {
        if let Some(pos) = out.find("        getByName(\"release\") {") {
            let at = pos + "        getByName(\"release\") {".len();
            out.insert_str(
                at,
                "\n            signingConfig = signingConfigs.getByName(\"akeRelease\")",
            );
        }
    }
    out
}

fn restrict_to_current_user(dir: &Path) {
    // 失败就算了：这是额外的加固，不是正确性前提。
    let user = std::env::var("USERNAME").unwrap_or_default();
    if user.is_empty() {
        return;
    }
    let _ = crate::spawn::command("icacls")
        .arg(dir)
        .arg("/inheritance:r")
        .arg("/grant:r")
        .arg(format!("{user}:(OI)(CI)F"))
        .output();
}

fn random_password(len: usize) -> String {
    const ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz23456789";
    // 不引入 rand crate：用时间 + 进程 id 混合，够做本地自签名口令。
    let mut seed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0)
        ^ (std::process::id() as u64) << 32;
    let mut out = String::with_capacity(len);
    for _ in 0..len {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        out.push(ALPHABET[(seed >> 33) as usize % ALPHABET.len()] as char);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    // 与 tauri-cli 2.12 生成的真实文件一致：已经 import 了 Properties。
    const SAMPLE: &str = r#"import java.util.Properties
import org.jetbrains.kotlin.gradle.dsl.JvmTarget

plugins {
    id("com.android.application")
}

android {
    namespace = "com.ake.hello"

    buildTypes {
        getByName("debug") {
            isDebuggable = true
        }
        getByName("release") {
            optimization {
               enable = true
            }
        }
    }
}
"#;

    #[test]
    fn injects_signing_config() {
        let out = patch_gradle(SAMPLE);
        assert!(out.contains("import java.io.FileInputStream"));
        assert!(out.contains("signingConfigs {"));
        assert!(out.contains("signingConfig = signingConfigs.getByName(\"akeRelease\")"));
        // 插入位置：signingConfigs 必须在 buildTypes 之前
        let cfg = out.find("signingConfigs {").unwrap();
        let bt = out.find("    buildTypes {").unwrap();
        assert!(cfg < bt, "signingConfigs 必须在 buildTypes 之前");
        // release 里的 signingConfig 不能跑进 debug 块
        let rel = out.find("getByName(\"release\") {").unwrap();
        let sig = out.find("signingConfig = signingConfigs").unwrap();
        assert!(sig > rel);
    }

    #[test]
    fn no_duplicate_properties_import() {
        let out = patch_gradle(SAMPLE);
        assert_eq!(
            out.matches("import java.util.Properties").count(),
            1,
            "模板已有 Properties 导入，不能再加一行"
        );
        assert_eq!(out.matches("import java.io.FileInputStream").count(), 1);
    }

    #[test]
    fn idempotent() {
        let once = patch_gradle(SAMPLE);
        let twice = patch_gradle(&once);
        assert_eq!(once, twice, "重复注入必须无副作用");
    }

    #[test]
    fn password_shape() {
        let p = random_password(24);
        assert_eq!(p.len(), 24);
        assert!(p.chars().all(|c| c.is_ascii_alphanumeric()));
        assert_ne!(p, random_password(24));
    }
}
