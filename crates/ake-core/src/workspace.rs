//! 工作区：把模板 + 用户 dist 组装成一个可构建的 Tauri 项目。
//!
//! **增量原则**：内容没变的文件不重写。写入会改 mtime，而 cargo 的指纹与 Gradle 的
//! 输入快照都吃 mtime——每轮全量重拷等于每轮强制全量重编。

use crate::conf;
use crate::model::{Project, Target};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct PrepareOptions {
    /// crates 源名：`crates-io`（直连）或用户配置的镜像键。
    pub cargo_source: String,
    /// 稀疏索引镜像（如 `https://rsproxy.cn/index/`）。给了就替换 crates-io，优先于
    /// `cargo_source`。`sparse+` 前缀可省。
    pub cargo_mirror: Option<String>,
    /// `None` = 不写代理；`Some("")` = 显式禁用（覆盖系统代理这一坑）。
    pub proxy: Option<String>,
    /// Gradle 发行版镜像前缀。`services.gradle.org` 在国内经常不可达。
    pub gradle_mirror: Option<String>,
    /// 删掉工作区从头来。默认复用——首次之外都快得多。
    pub clean: bool,
}

impl Default for PrepareOptions {
    fn default() -> Self {
        Self {
            cargo_source: "crates-io".into(),
            cargo_mirror: None,
            // 继承系统代理：国内访问 crates.io 往往就靠它。坏代理由 Doctor 提前警告；
            // 需要绕开时用 `ake build --no-proxy`。
            proxy: None,
            gradle_mirror: Some("https://mirrors.cloud.tencent.com/gradle".into()),
            clean: false,
        }
    }
}

/// 组装工作区并返回构建目录（含 `src-tauri/` 与 `dist/`）。
pub fn prepare(
    project: &Project,
    template: &Path,
    build_root: &Path,
    target: Target,
    opts: &PrepareOptions,
) -> anyhow::Result<PathBuf> {
    let dest = build_root.join(project.crate_slug()).join(target.slug());
    if opts.clean && dest.exists() {
        fs::remove_dir_all(&dest)?;
    }
    fs::create_dir_all(&dest)?;

    // 不 prune：dest 里有 `gen/android`、`.cargo` 这些模板没有的东西。
    // 占位符文件已存在就不覆盖：模板里是 `__APP_SLUG__` 原文，覆盖回去再替换回来
    // 会让 mtime 每轮变，tauri-build 的 rerun-if-changed 就会每轮重编整个 crate。
    sync_tree(template, &dest, false, &[], &["Cargo.toml", "main.rs", "lib.rs"])?;

    for required in [
        "src-tauri/Cargo.toml",
        "src-tauri/build.rs",
        "src-tauri/src/main.rs",
        "src-tauri/src/lib.rs",
    ] {
        anyhow::ensure!(
            dest.join(required).is_file(),
            "模板缺少 {required}（模板目录：{}）",
            template.display()
        );
    }

    substitute(&dest.join("src-tauri"), project)?;
    conf::write_all(project, &dest.join("src-tauri"))?;

    let dist = dest.join("dist");
    // index.html 单独处理：它会被注入改写过，不能按源文件直接覆盖，否则每轮都变。
    sync_tree(&project.source_dir, &dist, true, &["index.html"], &[])?;
    sync_index(&project.source_dir.join("index.html"), &dist.join("index.html"), project)?;

    write_cargo_config(&dest, opts)?;
    Ok(dest)
}

fn substitute(src_tauri: &Path, p: &Project) -> anyhow::Result<()> {
    let pairs = [
        ("__APP_SLUG__", p.crate_slug()),
        ("__APP_LIB__", p.lib_slug()),
        ("__APP_NAME__", p.name.clone()),
        ("__APP_ID__", p.identifier.clone()),
    ];
    for path in [
        src_tauri.join("Cargo.toml"),
        src_tauri.join("src/main.rs"),
        src_tauri.join("src/lib.rs"),
    ] {
        if !path.is_file() {
            continue;
        }
        let text = fs::read_to_string(&path)?;
        let mut out = text.clone();
        for (from, to) in &pairs {
            out = out.replace(from, to);
        }
        // 单实例是编译期 feature：打开它才把插件编进去。
        if p.single_instance {
            out = out.replace("default = []", "default = [\"single-instance\"]");
        }
        write_if_changed(&path, out.as_bytes())?;
    }
    Ok(())
}

/// 注入文件放在 dist 根目录，与 index.html 同级。
pub const INJECT_CSS: &str = "ake-inject.css";
pub const INJECT_JS: &str = "ake-inject.js";

/// 用户 JS/CSS 注入：只改工作区副本，且结果不变就不落盘。
///
/// 写成**独立文件 + `<link>`/`<script src>`**，不是内联：用户在 JS 里写
/// `"</script>"`、在 CSS 里写 `</style>`（转义正则、模板字符串里很常见）会提前
/// 闭合标签，把整个页面搞坏且没有任何报错。独立文件没有这个转义问题。
fn sync_index(source: &Path, dest: &Path, p: &Project) -> anyhow::Result<()> {
    if !source.is_file() {
        return Ok(());
    }
    let mut html = fs::read_to_string(source)?;
    let dir = dest.parent().unwrap_or_else(|| Path::new("."));

    match p.inject_css() {
        Some(css) => {
            write_if_changed(&dir.join(INJECT_CSS), css.as_bytes())?;
            if let Some(pos) = html.rfind("</head>") {
                html.insert_str(pos, &format!("<link rel=\"stylesheet\" href=\"{INJECT_CSS}\">"));
            }
        }
        // 关掉注入后要清掉旧文件，否则上一轮的样式还生效。
        None => {
            let _ = fs::remove_file(dir.join(INJECT_CSS));
        }
    }

    match p.inject_js() {
        Some(js) => {
            write_if_changed(&dir.join(INJECT_JS), js.as_bytes())?;
            if let Some(pos) = html.rfind("</body>") {
                html.insert_str(pos, &format!("<script src=\"{INJECT_JS}\"></script>"));
            }
        }
        None => {
            let _ = fs::remove_file(dir.join(INJECT_JS));
        }
    }

    write_if_changed(dest, html.as_bytes())?;
    Ok(())
}

/// 稀疏索引地址：`url` 补 `sparse+` 前缀（已带就不动）。
fn registry_url(raw: &str) -> String {
    let t = raw.trim();
    if t.starts_with("sparse+") {
        t.to_string()
    } else {
        format!("sparse+{t}")
    }
}

fn write_cargo_config(dest: &Path, opts: &PrepareOptions) -> anyhow::Result<()> {
    let mut s = String::from("[net]\ngit-fetch-with-cli = true\n");
    match &opts.cargo_mirror {
        // 镜像必须自己写 `[source.*]` 定义：只写 replace-with 会让 cargo 报
        // "source ake-mirror not found"。
        Some(url) => s.push_str(&format!(
            "\n[source.crates-io]\nreplace-with = \"ake-mirror\"\n\n[source.ake-mirror]\nregistry = \"{}\"\n",
            registry_url(url)
        )),
        None if opts.cargo_source != "crates-io" => s.push_str(&format!(
            "\n[source.crates-io]\nreplace-with = \"{}\"\n",
            opts.cargo_source
        )),
        None => {}
    }
    if let Some(proxy) = &opts.proxy {
        // 空串 = 显式禁用代理。系统代理指向没启动的本地端口时，cargo 会静默连不上。
        s.push_str(&format!("\n[http]\nproxy = \"{proxy}\"\n"));
    }
    let dir = dest.join(".cargo");
    write_if_changed(&dir.join("config.toml"), s.as_bytes())?;
    Ok(())
}

/// 内容相同的文件不动（保 mtime）。`exclude` 只对当前层文件名生效。
fn sync_tree(
    src: &Path,
    dst: &Path,
    prune: bool,
    exclude: &[&str],
    preserve: &[&str],
) -> anyhow::Result<()> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let name = entry.file_name();
        let name_s = name.to_string_lossy().to_string();
        if exclude.iter().any(|e| name_s == **e) {
            continue;
        }
        let s = entry.path();
        let d = dst.join(&name);
        if entry.file_type()?.is_dir() {
            sync_tree(&s, &d, prune, &[], preserve)?;
        } else {
            if preserve.iter().any(|e| name_s == **e) && d.exists() {
                continue;
            }
            let content = fs::read(&s)?;
            write_if_changed(&d, &content)?;
        }
    }
    if prune {
        for entry in fs::read_dir(dst)? {
            let entry = entry?;
            let name = entry.file_name();
            if exclude.iter().any(|e| name.to_string_lossy() == *e) {
                continue;
            }
            if !src.join(&name).exists() {
                let p = entry.path();
                if entry.file_type()?.is_dir() {
                    fs::remove_dir_all(p)?;
                } else {
                    fs::remove_file(p)?;
                }
            }
        }
    }
    Ok(())
}

/// 只在内容变化时写盘，返回是否写了。
pub fn write_if_changed(path: &Path, content: &[u8]) -> std::io::Result<bool> {
    if let Ok(existing) = fs::read(path) {
        if existing == content {
            return Ok(false);
        }
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, content)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(tag: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("ake-ws-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&p);
        p
    }

    #[test]
    fn write_if_changed_keeps_mtime() {
        let root = tmp("mtime");
        fs::create_dir_all(&root).unwrap();
        let f = root.join("a.txt");
        fs::write(&f, b"hello").unwrap();
        let t0 = fs::metadata(&f).unwrap().modified().unwrap();

        std::thread::sleep(std::time::Duration::from_millis(20));
        assert!(!write_if_changed(&f, b"hello").unwrap(), "内容相同不该写");
        assert_eq!(fs::metadata(&f).unwrap().modified().unwrap(), t0, "mtime 必须不变");

        assert!(write_if_changed(&f, b"hello2").unwrap(), "内容不同要写");
        let _ = fs::remove_dir_all(&root);
    }

    /// 模板里的占位符文件不能覆盖已生成的版本，否则 mtime 每轮变、crate 每轮重编。
    #[test]
    fn preserves_generated_placeholder_files() {
        let root = tmp("preserve");
        let src = root.join("src-tauri");
        let dst = root.join("dst");
        fs::create_dir_all(&src).unwrap();
        fs::write(src.join("Cargo.toml"), b"name = \"__APP_SLUG__\"").unwrap();
        fs::write(src.join("build.rs"), b"fn main() {}").unwrap();
        fs::create_dir_all(&dst).unwrap();
        fs::write(dst.join("Cargo.toml"), b"name = \"hello_ake\"").unwrap();

        sync_tree(&src, &dst, false, &[], &["Cargo.toml", "main.rs", "lib.rs"]).unwrap();

        assert_eq!(
            fs::read_to_string(dst.join("Cargo.toml")).unwrap(),
            "name = \"hello_ake\"",
            "已生成的 Cargo.toml 不能被模板占位符覆盖"
        );
        assert!(dst.join("build.rs").is_file(), "缺失的文件仍要补");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn sync_prunes_removed_files_but_not_excluded() {
        let root = tmp("prune");
        let src = root.join("src");
        let dst = root.join("dst");
        fs::create_dir_all(&src).unwrap();
        fs::create_dir_all(&dst).unwrap();
        fs::write(src.join("keep.txt"), b"1").unwrap();
        fs::write(src.join("index.html"), b"srchome").unwrap();
        fs::write(dst.join("stale.txt"), b"old").unwrap();
        fs::write(dst.join("index.html"), b"injected").unwrap();

        sync_tree(&src, &dst, true, &["index.html"], &[]).unwrap();

        assert!(dst.join("keep.txt").is_file());
        assert!(!dst.join("stale.txt").exists(), "源里没有的文件要被清掉");
        assert_eq!(
            fs::read_to_string(dst.join("index.html")).unwrap(),
            "injected",
            "被排除的文件不能被覆盖"
        );
        let _ = fs::remove_dir_all(&root);
    }

    fn project_with_inject(js: &str, css: &str) -> Project {
        serde_json::from_value(serde_json::json!({
            "id": "x",
            "name": "Demo",
            "identifier": "com.ake.demo",
            "sourceDir": ".",
            "inject": { "js": js, "css": css },
        }))
        .unwrap()
    }

    /// 注入走独立文件：用户内容里的 `</script>` / `</style>` 不能闭合标签。
    #[test]
    fn inject_uses_external_files() {
        let root = tmp("inject");
        let src = root.join("src/index.html");
        let dst = root.join("dist/index.html");
        fs::create_dir_all(src.parent().unwrap()).unwrap();
        fs::write(
            &src,
            "<html><head><title>x</title></head><body><h1>hi</h1></body></html>",
        )
        .unwrap();

        let js = "document.write(\"</script>\");";
        let css = "body::after{content:\"</style>\"}";
        let p = project_with_inject(js, css);
        sync_index(&src, &dst, &p).unwrap();

        let html = fs::read_to_string(&dst).unwrap();
        assert!(html.contains(&format!(r#"<link rel="stylesheet" href="{INJECT_CSS}">"#)));
        assert!(html.contains(&format!(r#"<script src="{INJECT_JS}"></script>"#)));
        assert!(!html.contains("document.write"), "用户内容不能内联进 html");
        // 标签顺序：样式在 </head> 前，脚本在 </body> 前。
        assert!(html.find("ake-inject.css").unwrap() < html.find("</head>").unwrap());
        assert!(html.find("ake-inject.js").unwrap() < html.find("</body>").unwrap());
        assert_eq!(html.matches("</script>").count(), 1, "只有自己那一个 script 标签");

        let dir = dst.parent().unwrap();
        assert_eq!(fs::read_to_string(dir.join(INJECT_JS)).unwrap().trim(), js);
        assert_eq!(fs::read_to_string(dir.join(INJECT_CSS)).unwrap().trim(), css);

        // 关掉注入：标签和文件都要消失，否则上一轮的样式还在生效。
        let empty = project_with_inject("", "");
        sync_index(&src, &dst, &empty).unwrap();
        let html = fs::read_to_string(&dst).unwrap();
        assert_eq!(html, "<html><head><title>x</title></head><body><h1>hi</h1></body></html>");
        assert!(!dir.join(INJECT_JS).exists());
        assert!(!dir.join(INJECT_CSS).exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn proxy_modes_write_expected_config() {
        let root = tmp("proxy-conf");
        let mut opts = PrepareOptions::default();
        // `Some("")` = 显式禁用：必须写出来，才能覆盖系统代理。
        opts.proxy = Some(String::new());
        write_cargo_config(&root, &opts).unwrap();
        let conf = fs::read_to_string(root.join(".cargo/config.toml")).unwrap();
        assert!(conf.contains("[http]\nproxy = \"\""), "{conf}");

        opts.proxy = Some("http://127.0.0.1:7897".into());
        write_cargo_config(&root, &opts).unwrap();
        let conf = fs::read_to_string(root.join(".cargo/config.toml")).unwrap();
        assert!(conf.contains("proxy = \"http://127.0.0.1:7897\""), "{conf}");

        // None = 跟随系统：不写任何 [http] 段。
        opts.proxy = None;
        write_cargo_config(&root, &opts).unwrap();
        let conf = fs::read_to_string(root.join(".cargo/config.toml")).unwrap();
        assert!(!conf.contains("[http]"), "{conf}");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn sparse_registry_prefix() {
        assert_eq!(registry_url("https://rsproxy.cn/index/"), "sparse+https://rsproxy.cn/index/");
        assert_eq!(
            registry_url(" sparse+https://rsproxy.cn/index/ "),
            "sparse+https://rsproxy.cn/index/"
        );

        let root = tmp("cargo-conf");
        let mut opts = PrepareOptions::default();
        opts.cargo_mirror = Some("https://rsproxy.cn/index/".into());
        write_cargo_config(&root, &opts).unwrap();
        let conf = fs::read_to_string(root.join(".cargo/config.toml")).unwrap();
        assert!(conf.contains("replace-with = \"ake-mirror\""), "{conf}");
        assert!(conf.contains("registry = \"sparse+https://rsproxy.cn/index/\""), "{conf}");
        let _ = fs::remove_dir_all(&root);
    }
}
