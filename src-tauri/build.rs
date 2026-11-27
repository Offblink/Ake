use std::path::Path;

fn main() {
    // sidecar 缺失时打包会在很靠后的阶段失败，这里提前说清楚缺哪个文件。
    if let Ok(target) = std::env::var("TARGET") {
        if target.contains("windows") {
            let name = format!("binaries/cargo-tauri-{target}.exe");
            let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(&name);
            if !path.is_file() {
                panic!(
                    "缺少 sidecar：{name}\n把 cargo-tauri.exe 复制成 {}",
                    path.display()
                );
            }
            println!("cargo:rerun-if-changed={}", path.display());
        }
    }

    tauri_build::build()
}
