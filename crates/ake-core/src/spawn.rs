//! 子进程创建的统一入口。
//!
//! Windows 上，GUI 进程（`windows_subsystem = "windows"`）spawn 控制台程序时，
//! 系统会给子进程分配一个新控制台窗口——表现为点一下「体检」就弹一串黑框
//! （cargo / rustup / reg / adb / keytool 各弹一个）。统一加 `CREATE_NO_WINDOW`。
//!
//! 注意：只影响子进程的控制台窗口，不影响它自己的 GUI 窗口（如 emulator 的 Qt 窗口）；
//! stdout/stderr 仍可照常管道读取。

use std::ffi::OsStr;
use std::process::Command;

/// `CREATE_NO_WINDOW`：不创建控制台窗口。
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub fn command(program: impl AsRef<OsStr>) -> Command {
    let mut cmd = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 参数透传正常；Windows 上真的跑一个子进程且不弹窗（无法在此断言没有窗口，
    /// 但能证明 flag 不影响执行与输出捕获）。
    #[test]
    fn runs_with_hidden_console() {
        let out = command("cmd").args(["/C", "echo", "ake"]).output().unwrap();
        assert!(out.status.success());
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "ake");
    }
}
