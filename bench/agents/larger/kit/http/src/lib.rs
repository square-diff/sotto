//! A small blocking HTTP client. Like common HTTP crates, it follows up to 5 redirects of GET and HEAD
//! requests and drops the `authorization` header when one leads to another host.
use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::Duration;

#[derive(Debug, Clone)]
pub struct Response {
    pub status: u16,
    /// Names are in lower case.
    pub headers: Vec<(String, String)>,
    pub body: String,
}
impl Response {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|h| h.0 == name.to_lowercase()).map(|h| &h.1[..])
    }
}

/// Sends a request to an `http://` URL. Any status is `Ok`; `Err` means that no complete response came.
pub fn send(method: &str, url: &str, headers: &[(&str, &str)], body: &str, timeout: Duration) -> Result<Response, String> {
    let mut url = url.to_string();
    let first = split(&url)?.0;
    for _ in 0..6 {
        let (host, path) = split(&url)?;
        let r = once(method, &host, &path, headers, body, host == first, timeout).map_err(|e| format!("{} {}: {}", method, url, e))?;
        let to = match (method, r.status, r.header("location")) {
            ("GET" | "HEAD", 301 | 302 | 303 | 307 | 308, Some(l)) => l.to_string(),
            _ => return Ok(r),
        };
        url = if to.starts_with('/') { format!("http://{}{}", host, to) } else { to };
    }
    Err(format!("{} {}: too many redirects", method, url))
}

fn split(url: &str) -> Result<(String, String), String> {
    if url.chars().any(|c| c <= ' ' || c == '\x7f') {
        return Err(format!("bad URL {:?}", url));
    }
    let rest = url.strip_prefix("http://").ok_or_else(|| format!("not an http URL: {}", url))?;
    let end = rest.find(|c| c == '/' || c == '?').unwrap_or(rest.len());
    let path = &rest[end..];
    let path = if path.starts_with('/') { path.to_string() } else { format!("/{}", path) };
    Ok((rest[..end].to_string(), path.split('#').next().unwrap().to_string()))
}

fn once(method: &str, host: &str, path: &str, headers: &[(&str, &str)], body: &str, same: bool, timeout: Duration) -> Result<Response, String> {
    let addr = if host.contains(':') { host.to_string() } else { format!("{}:80", host) };
    let e = |e: std::io::Error| e.to_string();
    let to = std::net::ToSocketAddrs::to_socket_addrs(&addr).map_err(e)?.next().ok_or("unknown host")?;
    let mut s = TcpStream::connect_timeout(&to, timeout).map_err(e)?;
    s.set_read_timeout(Some(timeout)).map_err(e)?;
    let mut req = format!("{} {} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\n", method, path, host);
    for (k, v) in headers {
        if k.is_empty() || k.chars().any(|c| c <= ' ' || c == ':') || v.chars().any(|c| c.is_control()) {
            return Err(format!("bad header {:?}", k));
        }
        if same || !k.eq_ignore_ascii_case("authorization") {
            req += &format!("{}: {}\r\n", k, v);
        }
    }
    if !body.is_empty() || !matches!(method, "GET" | "HEAD") {
        req += &format!("Content-Length: {}\r\n", body.len());
    }
    req += "\r\n";
    s.write_all(req.as_bytes()).and_then(|_| s.write_all(body.as_bytes())).map_err(e)?;
    let mut raw = vec![];
    s.read_to_end(&mut raw).map_err(e)?;
    let at = raw.windows(4).position(|w| w == b"\r\n\r\n").ok_or("incomplete response")?;
    let head = String::from_utf8_lossy(&raw[..at]).to_string();
    let mut data = raw[at + 4..].to_vec();
    let mut lines = head.split("\r\n");
    let status = lines.next().and_then(|l| l.split(' ').nth(1)).and_then(|c| c.parse().ok()).ok_or("bad status line")?;
    let headers: Vec<(String, String)> =
        lines.filter_map(|l| l.split_once(':')).map(|(k, v)| (k.trim().to_lowercase(), v.trim().to_string())).collect();
    let get = |n: &str| headers.iter().find(|h| h.0 == n).map(|h| h.1.clone());
    if method != "HEAD" && status != 204 && status != 304 {
        if get("transfer-encoding").map_or(false, |v| v.eq_ignore_ascii_case("chunked")) {
            let (mut out, mut rest) = (vec![], &data[..]);
            loop {
                let nl = rest.windows(2).position(|w| w == b"\r\n").ok_or("incomplete response")?;
                let size = String::from_utf8_lossy(&rest[..nl]).split(';').next().unwrap().trim().to_string();
                let n = usize::from_str_radix(&size, 16).map_err(|_| "bad chunk")?;
                rest = &rest[nl + 2..];
                if n == 0 { break; }
                if rest.len() < n + 2 { return Err("incomplete response".into()); }
                out.extend_from_slice(&rest[..n]);
                rest = &rest[n + 2..];
            }
            data = out;
        } else if let Some(n) = get("content-length").and_then(|v| v.parse::<usize>().ok()) {
            if data.len() < n { return Err("incomplete response".into()); }
            data.truncate(n);
        }
    }
    Ok(Response { status, headers, body: String::from_utf8_lossy(&data).to_string() })
}
