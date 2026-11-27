//! 轻量连通性预判：cargo 镜像/代理是死的时，cargo 自己会重试到 60s 才报错。
//!
//! 这里只做一次 TCP 级探测（设了代理就走 HTTP CONNECT），2s 上限。
//! 目的不是精确测速，而是「明显连不上就立刻说清楚」，不替 cargo 判断证书/索引内容。

use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::mpsc;
use std::time::Duration;

/// 探测结果：`Ok(())` 可达；`Err(人话)` 不可达（带原因，可直接进错误信息）。
pub fn reachable(url: &str, proxy: Option<&str>, timeout: Duration) -> Result<(), String> {
    let url = url.trim().to_string();
    let proxy = proxy.map(str::to_string);
    let (tx, rx) = mpsc::channel();
    // 解析 DNS 也可能挂住，所以连整个探测一起设上限。
    std::thread::spawn(move || {
        let _ = tx.send(probe(&url, proxy.as_deref(), timeout));
    });
    match rx.recv_timeout(timeout + Duration::from_millis(300)) {
        Ok(result) => result,
        Err(_) => Err(format!(
            "{:.1}s 内无响应（DNS 或 TCP 连接挂起）",
            timeout.as_secs_f32()
        )),
    }
}

/// 当前环境是否要求跳过预检（离线/受限网络上确知能构建时用）。
pub fn skip_requested() -> bool {
    match std::env::var("AKE_SKIP_NET_CHECK") {
        Ok(v) => !v.trim().is_empty() && v.trim() != "0",
        Err(_) => false,
    }
}

/// 只有 http(s) 代理能做 CONNECT 预检；socks 之类交给 cargo 自己处理。
pub fn proxy_is_probeable(proxy: &str) -> bool {
    matches!(scheme(proxy), Some("http") | Some("https"))
}

/// `None` 继承环境代理（cargo 也只认环境变量）；`Some("")` 显式禁用；`Some(url)` 自定义。
pub fn effective_proxy(spec: Option<&str>) -> Option<String> {
    match spec {
        Some("") => None,
        Some(p) if !p.trim().is_empty() => Some(p.trim().to_string()),
        Some(_) => None,
        None => ["HTTPS_PROXY", "https_proxy", "ALL_PROXY", "all_proxy", "HTTP_PROXY", "http_proxy"]
            .iter()
            .find_map(|k| std::env::var(k).ok())
            .filter(|v| !v.trim().is_empty()),
    }
}

fn probe(url: &str, proxy: Option<&str>, timeout: Duration) -> Result<(), String> {
    let target = Endpoint::parse(url)?;
    match proxy {
        Some(raw) => {
            let px = Endpoint::parse(raw)?;
            let mut stream = connect(&px, timeout).map_err(|e| format!("代理 {} 连不上：{e}", px.addr()))?;
            let _ = stream.set_read_timeout(Some(timeout));
            let _ = stream.set_write_timeout(Some(timeout));
            // CONNECT 是最贴近「经代理访问 https」的探测：代理存活但上游坏了也能暴露出来。
            let req = format!(
                "CONNECT {}:{} HTTP/1.1\r\nHost: {}:{}\r\nProxy-Connection: keep-alive\r\n\r\n",
                target.host,
                target.port,
                target.host,
                target.port
            );
            stream
                .write_all(req.as_bytes())
                .map_err(|e| format!("向代理写 CONNECT 失败：{e}"))?;
            let mut buf = [0u8; 160];
            let n = stream
                .read(&mut buf)
                .map_err(|e| format!("代理无响应：{e}"))?;
            let head = String::from_utf8_lossy(&buf[..n]);
            let status = head.lines().next().unwrap_or("").trim().to_string();
            if status.contains(" 200") {
                Ok(())
            } else {
                Err(format!("代理拒绝 CONNECT：{status}"))
            }
        }
        None => connect(&target, timeout)
            .map(|_| ())
            .map_err(|e| format!("{}:{} 连不上：{e}", target.host, target.port)),
    }
}

fn connect(ep: &Endpoint, timeout: Duration) -> std::io::Result<TcpStream> {
    let addrs = (ep.host.as_str(), ep.port).to_socket_addrs()?;
    let mut last: Option<std::io::Error> = None;
    for addr in addrs {
        match TcpStream::connect_timeout(&addr, timeout) {
            Ok(s) => return Ok(s),
            Err(e) => last = Some(e),
        }
    }
    Err(last.unwrap_or_else(|| {
        std::io::Error::new(std::io::ErrorKind::NotFound, "解析不到地址")
    }))
}

fn scheme(url: &str) -> Option<&str> {
    match url.split_once("://") {
        Some((s, _)) => Some(s),
        None => None,
    }
}

struct Endpoint {
    host: String,
    port: u16,
}

impl Endpoint {
    /// 接受 `https://host[:port]/path`、`sparse+https://…`、`http://127.0.0.1:7897`。
    fn parse(url: &str) -> Result<Self, String> {
        let url = url.trim().trim_start_matches("sparse+");
        let (scheme, rest) = url
            .split_once("://")
            .ok_or_else(|| format!("地址缺协议头：{url}"))?;
        let default_port = match scheme.to_ascii_lowercase().as_str() {
            "https" => 443,
            "http" => 80,
            other => return Err(format!("不支持的协议：{other}")),
        };
        let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
        let authority = authority.rsplit_once('@').map(|(_, h)| h).unwrap_or(authority);
        if authority.is_empty() {
            return Err(format!("地址里没有主机名：{url}"));
        }
        let (host, port) = if let Some(v6) = authority.strip_prefix('[') {
            // [::1]:7897
            let end = v6.find(']').ok_or_else(|| format!("IPv6 地址不完整：{url}"))?;
            let host = v6[..end].to_string();
            let port = v6[end + 1..]
                .strip_prefix(':')
                .map(|p| p.parse::<u16>())
                .transpose()
                .map_err(|_| format!("端口不合法：{url}"))?
                .unwrap_or(default_port);
            (host, port)
        } else {
            match authority.rsplit_once(':') {
                Some((h, p)) => (
                    h.to_string(),
                    p.parse::<u16>()
                        .map_err(|_| format!("端口不合法：{url}"))?,
                ),
                None => (authority.to_string(), default_port),
            }
        };
        Ok(Self { host, port })
    }

    fn addr(&self) -> String {
        format!("{}:{}", self.host, self.port)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::time::Instant;

    #[test]
    fn parses_registry_and_proxy_urls() {
        let e = Endpoint::parse("https://mirrors.ustc.edu.cn/crates.io-index/").unwrap();
        assert_eq!((e.host.as_str(), e.port), ("mirrors.ustc.edu.cn", 443));

        let e = Endpoint::parse("sparse+http://127.0.0.1:7897/index/").unwrap();
        assert_eq!((e.host.as_str(), e.port), ("127.0.0.1", 7897));

        let e = Endpoint::parse("https://[::1]:8443/x").unwrap();
        assert_eq!((e.host.as_str(), e.port), ("::1", 8443));

        assert!(Endpoint::parse("mirrors.ustc.edu.cn/").is_err());
        assert!(Endpoint::parse("socks5://127.0.0.1:1080").is_err());
    }

    #[test]
    fn listens_are_reachable_and_closed_ports_are_not() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            let _ = listener.accept();
        });
        let url = format!("http://127.0.0.1:{port}/");
        assert!(reachable(&url, None, Duration::from_secs(1)).is_ok());

        // 绑了再放掉：端口确定是关的（Windows 上 connect 会立刻 refused）。
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        drop(listener);
        let url = format!("http://127.0.0.1:{port}/");
        let began = Instant::now();
        let err = reachable(&url, None, Duration::from_secs(2)).unwrap_err();
        assert!(err.contains("连不上"), "{err}");
        // Windows 上连已关闭的本地端口偶尔会吃满 connect_timeout，这里只保证有上限。
        assert!(began.elapsed() < Duration::from_secs(3), "超出探测上限");
    }

    #[test]
    fn proxy_connect_status_decides() {
        // 200 = 通
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let proxy = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
        std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let mut buf = [0u8; 256];
            let _ = s.read(&mut buf);
            let _ = s.write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n");
        });
        assert!(reachable("https://example.com/index/", Some(&proxy), Duration::from_secs(1)).is_ok());

        // 407 = 拒绝
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let proxy = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
        std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let mut buf = [0u8; 256];
            let _ = s.read(&mut buf);
            let _ = s.write_all(b"HTTP/1.1 407 Proxy Authentication Required\r\n\r\n");
        });
        let err =
            reachable("https://example.com/index/", Some(&proxy), Duration::from_secs(1)).unwrap_err();
        assert!(err.contains("407"), "{err}");
    }
}
