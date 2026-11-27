//! 子进程执行：流式输出、ANSI 剥离、整棵进程树取消。
//!
//! Ake 的取消语义是"杀掉这次构建的所有后代"——gradle 会 fork java、cargo 会 fork
//! rustc/link，只杀父进程会留一堆孤儿。Windows 上用 Job Object（KILL_ON_JOB_CLOSE），
//! 而不是 `taskkill /T`：后者在孙进程快速 fork 时可能漏。

use std::io::{BufRead, BufReader, Read};
use std::path::Path;
use std::process::{Child, Stdio};
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;

/// 取消句柄：与某一次构建绑定。
#[derive(Clone)]
pub struct Canceller {
    inner: Arc<Inner>,
}

struct Inner {
    #[cfg(windows)]
    job: Mutex<usize>,
    #[cfg(not(windows))]
    child: Mutex<Option<u32>>,
    cancelled: Mutex<bool>,
}

unsafe impl Send for Inner {}
unsafe impl Sync for Inner {}

impl Canceller {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(Inner {
                #[cfg(windows)]
                job: Mutex::new(0),
                #[cfg(not(windows))]
                child: Mutex::new(None),
                cancelled: Mutex::new(false),
            }),
        }
    }

    pub fn cancel(&self) {
        if let Ok(mut c) = self.inner.cancelled.lock() {
            *c = true;
        }
        #[cfg(windows)]
        {
            let job = *self.inner.job.lock().unwrap();
            if job != 0 {
                unsafe {
                    windows_sys::Win32::System::JobObjects::TerminateJobObject(
                        job as *mut std::ffi::c_void,
                        1,
                    );
                }
            }
        }
    }

    pub fn is_cancelled(&self) -> bool {
        *self.inner.cancelled.lock().unwrap()
    }
}

pub struct RunOptions<'a> {
    pub program: &'a Path,
    pub args: Vec<String>,
    pub cwd: &'a Path,
    pub envs: Vec<(String, String)>,
}

/// 执行命令并把每一行交给 `on_line`（已剥离 ANSI）。返回退出码。
pub fn run_streaming(
    opts: RunOptions<'_>,
    canceller: &Canceller,
    mut on_line: impl FnMut(String),
) -> anyhow::Result<i32> {
    let mut cmd = crate::spawn::command(opts.program);
    cmd.args(&opts.args)
        .current_dir(opts.cwd)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .stdin(Stdio::null());
    for (k, v) in &opts.envs {
        cmd.env(k, v);
    }

    let mut child = cmd.spawn().map_err(|e| {
        anyhow::anyhow!(
            "启动失败：{}（{}）",
            opts.program.to_string_lossy(),
            e
        )
    })?;

    #[cfg(windows)]
    attach_job(&child, canceller);

    let (tx, rx) = mpsc::channel::<String>();
    if let Some(out) = child.stdout.take() {
        pump(out, tx.clone());
    }
    if let Some(err) = child.stderr.take() {
        pump(err, tx.clone());
    }
    drop(tx);

    // 注意：子进程的孙进程（如 gradle daemon）会继承 stdout 管道，
    // 于是子进程退出后管道仍然不 EOF。必须"子进程退出 + 宽限期"就收工，
    // 否则调用方会永远等下去——表现为构建完成但界面一直转圈。
    let mut exit: Option<i32> = None;
    let mut exited_at: Option<std::time::Instant> = None;
    loop {
        match rx.recv_timeout(Duration::from_millis(120)) {
            Ok(line) => on_line(line),
            Err(mpsc::RecvTimeoutError::Timeout) => {
                if exit.is_none() {
                    if let Ok(Some(status)) = child.try_wait() {
                        exit = Some(status.code().unwrap_or(-1));
                        exited_at = Some(std::time::Instant::now());
                    }
                } else if let Some(at) = exited_at {
                    // 给残留输出 400ms 排空时间，然后不再等管道。
                    if at.elapsed() > Duration::from_millis(400) {
                        break;
                    }
                }
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }

    let code = match exit {
        Some(c) => c,
        None => child.wait()?.code().unwrap_or(-1),
    };

    #[cfg(windows)]
    unsafe {
        let job = *canceller.inner.job.lock().unwrap();
        if job != 0 {
            windows_sys::Win32::Foundation::CloseHandle(job as *mut std::ffi::c_void);
            *canceller.inner.job.lock().unwrap() = 0;
        }
    }

    Ok(code)
}

fn pump<R: Read + Send + 'static>(src: R, tx: mpsc::Sender<String>) {
    std::thread::spawn(move || {
        let reader = BufReader::new(src);
        for line in reader.split(b'\n') {
            match line {
                Ok(bytes) => {
                    let text = String::from_utf8_lossy(&bytes);
                    let clean = strip_ansi(text.trim_end_matches('\r'));
                    // 丢弃空行，但保留仅含空白的行（进度条刷新用）
                    if !clean.is_empty() && tx.send(clean).is_err() {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
    });
}

/// 剥离 ANSI 转义序列（CSI / OSC）。日志落盘时先保留原文由调用方决定。
pub fn strip_ansi(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\u{1b}' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('[') => {
                // CSI ::= ESC [ 参数* 终止字节(0x40-0x7E)
                for c2 in chars.by_ref() {
                    if ('\u{40}'..='\u{7e}').contains(&c2) {
                        break;
                    }
                }
            }
            Some(']') => {
                // OSC ::= ESC ] ... (BEL | ESC \)
                while let Some(c2) = chars.next() {
                    if c2 == '\u{07}' {
                        break;
                    }
                    if c2 == '\u{1b}' && chars.peek() == Some(&'\\') {
                        chars.next();
                        break;
                    }
                }
            }
            _ => {}
        }
    }
    out
}

#[cfg(windows)]
fn attach_job(child: &Child, canceller: &Canceller) {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
        SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    };
    unsafe {
        let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        if job.is_null() {
            return;
        }
        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        let ok = SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            &info as *const _ as *const std::ffi::c_void,
            std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        );
        if ok == 0 {
            windows_sys::Win32::Foundation::CloseHandle(job);
            return;
        }
        let handle = child.as_raw_handle() as *mut std::ffi::c_void;
        if AssignProcessToJobObject(job, handle) != 0 {
            *canceller.inner.job.lock().unwrap() = job as usize;
        } else {
            // 父进程可能已在某个 job 里，赋值失败就退化为只等 child 退出。
            windows_sys::Win32::Foundation::CloseHandle(job);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_color_codes() {
        let s = "\u{1b}[32mCompiling\u{1b}[0m tauri v2.12.1";
        assert_eq!(strip_ansi(s), "Compiling tauri v2.12.1");
    }

    #[test]
    fn strips_osc_and_progress() {
        let s = "\u{1b}]0;title\u{07}done 100%\r";
        assert_eq!(strip_ansi(s).trim_end(), "done 100%");
    }

    /// 取消必须在秒级生效：Job Object 会连同子进程一起终止。
    /// 用 `ping -n 20`（约 19 秒）作为长任务，600ms 后取消。
    #[cfg(windows)]
    #[test]
    fn cancel_terminates_child() {
        use std::time::{Duration, Instant};

        let canceller = Canceller::new();
        let killer = canceller.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(600));
            killer.cancel();
        });

        let start = Instant::now();
        let _code = run_streaming(
            RunOptions {
                program: Path::new("cmd"),
                args: vec!["/C".into(), "ping -n 20 127.0.0.1".into()],
                cwd: Path::new("."),
                envs: vec![],
            },
            &canceller,
            |_| {},
        )
        .expect("spawn cmd");
        let elapsed = start.elapsed();

        assert!(canceller.is_cancelled(), "取消标记应被置位");
        assert!(
            elapsed < Duration::from_secs(6),
            "取消后应在秒级退出，实际用时 {elapsed:?}"
        );
    }
}
