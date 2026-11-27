//! adb 装机：把已签名 APK 推到已连接设备。
//!
//! 只做两件事：列设备（含 `unauthorized`/`offline` 这类不可用状态）与
//! `adb install -r`。APK 侧不做校验签名的活——那是 `signing` 的职责。

use serde::Serialize;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Device {
    /// `adb devices` 的 serial，多设备时用于 `-s`。
    pub serial: String,
    /// `device` 表示可装；`unauthorized` 等要原样显示给用户。
    pub state: String,
    pub model: Option<String>,
    /// 模拟器（`emulator-5554`）在 UI 上标一下，便于区分真机。
    pub emulator: bool,
}

impl Device {
    pub fn usable(&self) -> bool {
        self.state == "device"
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallOutcome {
    pub ok: bool,
    /// adb 的原始输出（成功是 `Success`，失败是 `Failure [INSTALL_FAILED_...]`）。
    pub output: String,
}

/// 定位 SDK：`ANDROID_HOME` → `ANDROID_SDK_ROOT` → 本机默认安装路径。
pub fn adb_path() -> Option<PathBuf> {
    let sdk = crate::doctor::android_home()?;
    let name = if cfg!(windows) { "adb.exe" } else { "adb" };
    let p = sdk.join("platform-tools").join(name);
    p.is_file().then_some(p)
}

/// SDK 里的模拟器管理程序（`emulator -list-avds` / `-avd <name>`）。
pub fn emulator_path() -> Option<PathBuf> {
    let sdk = crate::doctor::android_home()?;
    let name = if cfg!(windows) { "emulator.exe" } else { "emulator" };
    let p = sdk.join("emulator").join(name);
    p.is_file().then_some(p)
}

/// 已创建的 AVD 名列表。没装模拟器组件或没建 AVD 时返回空表。
pub fn list_avds(emulator: &Path) -> anyhow::Result<Vec<String>> {
    let out = crate::spawn::command(emulator)
        .arg("-list-avds")
        .output()
        .map_err(|e| anyhow::anyhow!("无法启动 emulator（{}）：{e}", emulator.display()))?;
    Ok(String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(str::to_string)
        .collect())
}

/// 启动 AVD。stdout/stderr 置空并用 `spawn` 不等待：模拟器要比 Ake 活得久，
/// 关掉 Ake 不该把用户正在用的虚拟机一起带走。
pub fn launch_avd(emulator: &Path, avd: &str) -> anyhow::Result<()> {
    crate::spawn::command(emulator)
        .args(["-avd", avd, "-no-boot-anim", "-no-snapshot-save"])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|e| anyhow::anyhow!("启动模拟器失败：{e}"))?;
    Ok(())
}

/// 已启动且可用的模拟器。
pub fn running_emulator(devices: &[Device]) -> Option<&Device> {
    devices.iter().find(|d| d.emulator && d.usable())
}

/// 确保有一个可安装的模拟器：复用已在跑的；否则启动 `avd` 并等到 `sys.boot_completed=1`。
/// 返回真正可以 `-s` 的 serial。
pub fn ensure_emulator(
    adb: &Path,
    emulator: &Path,
    avd: &str,
    timeout: std::time::Duration,
) -> anyhow::Result<String> {
    use std::time::{Duration, Instant};
    let deadline = Instant::now() + timeout;
    let before = devices(adb)?;

    if let Some(running) = running_emulator(&before) {
        let serial = running.serial.clone();
        while Instant::now() < deadline {
            if boot_completed(adb, &serial) {
                return Ok(serial);
            }
            std::thread::sleep(Duration::from_millis(1500));
        }
        anyhow::bail!("已运行的 {serial} 在 {timeout:?} 内未完成启动");
    }

    let known: Vec<String> = before.iter().map(|d| d.serial.clone()).collect();
    launch_avd(emulator, avd)?;

    let mut serial = None;
    while Instant::now() < deadline {
        let now = devices(adb).unwrap_or_default();
        if let Some(s) = pick_new_emulator(&now, &known) {
            serial = Some(s);
            break;
        }
        std::thread::sleep(Duration::from_millis(1500));
    }
    let serial = serial.ok_or_else(|| {
        anyhow::anyhow!(
            "启动 {avd} 后 {timeout:?} 内没有出现新模拟器（检查 system image 与硬件加速）"
        )
    })?;

    while Instant::now() < deadline {
        if boot_completed(adb, &serial) {
            return Ok(serial);
        }
        std::thread::sleep(Duration::from_millis(1500));
    }
    anyhow::bail!("{serial} 在 {timeout:?} 内没有完成启动")
}

fn pick_new_emulator(devices: &[Device], known: &[String]) -> Option<String> {
    devices
        .iter()
        .find(|d| d.emulator && d.usable() && !known.contains(&d.serial))
        .map(|d| d.serial.clone())
}

fn boot_completed(adb: &Path, serial: &str) -> bool {
    crate::spawn::command(adb)
        .args(["-s", serial, "shell", "getprop", "sys.boot_completed"])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim() == "1")
        .unwrap_or(false)
}

/// `adb devices -l`。返回空列表不是错误——表示没有设备连着。
pub fn devices(adb: &Path) -> anyhow::Result<Vec<Device>> {
    let out = crate::spawn::command(adb)
        .args(["devices", "-l"])
        .output()
        .map_err(|e| anyhow::anyhow!("无法启动 adb（{}）：{e}", adb.display()))?;
    // adb 把 "daemon not running; starting now" 写在 stderr，设备表在 stdout。
    let text = String::from_utf8_lossy(&out.stdout);
    Ok(parse_devices(&text))
}

/// 解析 `adb devices -l` 的表体。
///
/// ```text
/// List of devices attached
/// R58M12ABC           device product:o1s model:SM_G991B device:o1s transport_id:1
/// emulator-5554       offline
/// ZY22                unauthorized usb:1-1
/// ```
fn parse_devices(stdout: &str) -> Vec<Device> {
    let mut out = Vec::new();
    for line in stdout.lines().skip(1) {
        let line = line.trim();
        if line.is_empty() || line.starts_with('*') {
            continue;
        }
        let mut parts = line.split_whitespace();
        let Some(serial) = parts.next() else { continue };
        let Some(state) = parts.next() else { continue };
        // 只有 `device` 状态的那一行才带 model: 之类的附加字段。
        let model = line
            .split_whitespace()
            .find_map(|tok| tok.strip_prefix("model:").map(str::to_string));
        out.push(Device {
            serial: serial.to_string(),
            state: state.to_string(),
            model,
            emulator: serial.starts_with("emulator-"),
        });
    }
    out
}

/// `adb install -r`：保留应用数据重装。`serial` 为空时交给 adb 自己挑（单设备）。
pub fn install(adb: &Path, apk: &Path, serial: Option<&str>) -> anyhow::Result<InstallOutcome> {
    anyhow::ensure!(apk.is_file(), "APK 不存在：{}", apk.display());
    anyhow::ensure!(
        apk.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).as_deref() == Some("apk"),
        "只能安装 APK：{}",
        apk.display()
    );

    let mut cmd = crate::spawn::command(adb);
    if let Some(s) = serial {
        cmd.args(["-s", s]);
    }
    let out = cmd
        .arg("install")
        .arg("-r")
        .arg(apk)
        .output()
        .map_err(|e| anyhow::anyhow!("无法启动 adb（{}）：{e}", adb.display()))?;

    let mut text = String::from_utf8_lossy(&out.stdout).trim().to_string();
    let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
    if !err.is_empty() {
        if !text.is_empty() {
            text.push('\n');
        }
        text.push_str(&err);
    }
    // 判成功看 "Success" 而不是只看退出码：个别 adb 版本在设备端失败时仍返回 0。
    let ok = out.status.success() && text.contains("Success") && !text.contains("Failure");
    Ok(InstallOutcome { ok, output: text })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_device_table() {
        let text = "List of devices attached\n\
                    R58M12ABC\tdevice product:o1s model:SM_G991B device:o1s transport_id:1\n\
                    emulator-5554\tdevice product:sdk_gphone64_x86_64 model:sdk_gphone64_x86_64\n\
                    ZY22\tunauthorized usb:1-1\n\
                    ABC\toffline\n\
                    \n\
                    * daemon started successfully\n";
        let ds = parse_devices(text);
        assert_eq!(ds.len(), 4, "{ds:?}");
        assert_eq!(ds[0].serial, "R58M12ABC");
        assert_eq!(ds[0].model.as_deref(), Some("SM_G991B"));
        assert!(ds[0].usable());
        assert!(ds[1].emulator);
        assert_eq!(ds[2].state, "unauthorized");
        assert!(!ds[2].usable());
        assert!(!ds[3].usable());
    }

    #[test]
    fn parse_handles_empty_and_junk() {
        assert!(parse_devices("List of devices attached\n").is_empty());
        assert!(parse_devices("").is_empty());
        // 只有一列的残行不能 panic，也不能产出设备。
        assert!(parse_devices("List of devices attached\nlonecolumn\n").is_empty());
    }

    #[test]
    fn rejects_non_apk() {
        let adb = Path::new("adb");
        let err = install(adb, Path::new("C:/definitely/missing.apk"), None).unwrap_err();
        assert!(err.to_string().contains("APK 不存在"));
    }

    #[test]
    fn picks_only_new_usable_emulator() {
        let dev = |serial: &str, state: &str, emulator: bool| Device {
            serial: serial.into(),
            state: state.into(),
            model: None,
            emulator,
        };
        let known = vec!["emulator-5554".to_string()];
        // 老模拟器、离线模拟器、物理机都不算「刚启动的那个」。
        let all = vec![
            dev("emulator-5554", "device", true),
            dev("emulator-5556", "offline", true),
            dev("R58M12ABC", "device", false),
        ];
        assert_eq!(pick_new_emulator(&all, &known), None);
        let all = vec![
            dev("emulator-5554", "device", true),
            dev("emulator-5558", "device", true),
        ];
        assert_eq!(pick_new_emulator(&all, &known).as_deref(), Some("emulator-5558"));
    }

    /// 真机/模拟器冒烟，手动跑：
    /// `AKE_LIVE_APK=<apk> cargo test -p ake-core live_install -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn live_install() {
        let apk = std::env::var("AKE_LIVE_APK").expect("需要 AKE_LIVE_APK");
        let adb = adb_path().expect("找不到 adb（设 ANDROID_HOME）");
        let ds = devices(&adb).expect("adb devices 失败");
        let serial = ds.iter().find(|d| d.usable()).map(|d| d.serial.clone());
        let serial = serial.unwrap_or_else(|| panic!("没有可用设备：{ds:?}"));
        println!("设备：{serial}");
        let out = install(&adb, Path::new(&apk), Some(&serial)).expect("adb install 失败");
        println!("{}", out.output);
        assert!(out.ok, "安装失败：{}", out.output);
    }

    /// 虚拟机路径冒烟：没在跑就启动并等 boot_completed，再装包。
    /// `AKE_LIVE_APK=<apk> AKE_LIVE_AVD=Small_Phone cargo test -p ake-core live_emulator_install -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn live_emulator_install() {
        use std::time::Duration;
        let apk = std::env::var("AKE_LIVE_APK").expect("需要 AKE_LIVE_APK");
        let avd = std::env::var("AKE_LIVE_AVD").expect("需要 AKE_LIVE_AVD");
        let adb = adb_path().expect("找不到 adb（设 ANDROID_HOME）");
        let emulator = emulator_path().expect("找不到 emulator.exe");
        assert!(list_avds(&emulator).unwrap().contains(&avd), "AVD 不存在：{avd}");
        let serial = ensure_emulator(&adb, &emulator, &avd, Duration::from_secs(300))
            .expect("模拟器没起来");
        println!("模拟器：{serial}");
        let out = install(&adb, Path::new(&apk), Some(&serial)).expect("adb install 失败");
        println!("{}", out.output);
        assert!(out.ok, "安装失败：{}", out.output);
    }
}
