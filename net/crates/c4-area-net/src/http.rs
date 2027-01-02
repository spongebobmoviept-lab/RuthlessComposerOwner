//! A small HTTP client for devices in a house: old TLS versions, home-made certificates,
//! digest sign-in, and the time every step took. Certificates are shown, not judged.
use c4_ctx::{AreaError, AreaResult};
use md5::{Digest, Md5};
use openssl::asn1::Asn1Time;
use openssl::ssl::{SslConnector, SslMethod, SslVerifyMode, SslVersion};
use openssl::x509::X509Ref;
use serde::Serialize;
use std::net::SocketAddr;
use std::pin::Pin;
use std::time::{Duration, Instant};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::TcpStream;

/// A user name and a password. Prints itself without the password.
#[derive(Clone, PartialEq)]
pub struct Login {
    pub user: String,
    pub password: String,
}
impl std::fmt::Debug for Login {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Login({}, hidden)", self.user)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Url {
    pub tls: bool,
    pub host: String,
    pub port: u16,
    /// With the question mark and what follows.
    pub path: String,
}
impl Url {
    /// `"192.168.1.20"` is taken as `http://192.168.1.20/`. A name and password in the address
    /// are refused: they would end up in logs.
    pub fn parse(s: &str) -> AreaResult<Url> {
        let bad = || AreaError::bad_request(format!("\"{}\" is not a web address.", s.split('@').next_back().unwrap_or("")));
        let (scheme, rest) = s.trim().split_once("://").unwrap_or(("http", s.trim()));
        let tls = match scheme.to_ascii_lowercase().as_str() {
            "http" => false,
            "https" => true,
            _ => return Err(bad()),
        };
        let cut = rest.find(['/', '?']).unwrap_or(rest.len());
        let (host, path) = rest.split_at(cut);
        if host.contains('@') {
            return Err(AreaError::bad_request("Leave the name and password out of the address and fill in the sign-in instead."));
        }
        let (host, port) = match host.rsplit_once(':') {
            Some((h, p)) if !h.ends_with(':') && !p.contains(']') => (h, p.parse().map_err(|_| bad())?),
            _ => (host, if tls { 443 } else { 80 }),
        };
        let host = host.trim_matches(['[', ']']);
        if host.is_empty() || path.chars().chain(host.chars()).any(|c| c.is_whitespace() || c.is_control()) {
            return Err(bad());
        }
        let path = if path.starts_with('/') { path.to_string() } else { format!("/{path}") };
        Ok(Url { tls, host: host.into(), port, path })
    }
    pub fn host_header(&self) -> String {
        if self.port == if self.tls { 443 } else { 80 } { self.host.clone() } else { format!("{}:{}", self.host, self.port) }
    }
    /// Where a `Location` header points.
    pub fn join(&self, to: &str) -> AreaResult<Url> {
        if to.contains("://") {
            return Url::parse(to);
        }
        let path = if to.starts_with('/') { to.to_string() } else { format!("{}/{to}", self.path.rsplit_once('/').map_or("", |p| p.0)) };
        Ok(Url { path, ..self.clone() })
    }
}
impl std::fmt::Display for Url {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}://{}{}", if self.tls { "https" } else { "http" }, self.host_header(), self.path)
    }
}

/// How long each step took, in milliseconds.
#[derive(Clone, Copy, Debug, Default, Serialize)]
pub struct Times {
    pub dns: f32,
    pub connect: f32,
    pub tls: f32,
    pub first_byte: f32,
    pub total: f32,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Cert {
    pub subject: String,
    pub issuer: String,
    pub names: Vec<String>,
    pub from: String,
    pub until: String,
    pub days_left: i64,
    pub self_signed: bool,
    pub key: String,
    pub signature: String,
    pub serial: String,
    pub sha256: String,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Tls {
    pub version: String,
    pub cipher: String,
    /// The certificate of the device first, then the ones above it.
    pub chain: Vec<Cert>,
    /// This computer would trust it, for this name.
    pub trusted: bool,
    pub why_not: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct Reply {
    pub status: u16,
    pub reason: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    /// There was more than was asked for.
    pub cut: bool,
    pub times: Times,
    pub tls: Option<Tls>,
    pub address: String,
    pub url: String,
}
impl Reply {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
}

pub struct Request<'a> {
    pub method: &'a str,
    pub url: Url,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    /// Used only when the device asks for it.
    pub login: Option<&'a Login>,
    /// Stop reading after this many bytes.
    pub most: usize,
    pub limit: Duration,
    /// How many times to follow "it is over there".
    pub follow: u8,
    /// A website that gets a secret: nothing goes out before its certificate was found to be right.
    pub checked: bool,
}
impl<'a> Request<'a> {
    pub fn get(url: Url) -> Request<'a> {
        Request { method: "GET", url, headers: vec![], body: vec![], login: None, most: 4 << 20, limit: Duration::from_secs(8), follow: 0, checked: false }
    }
    pub fn post(url: Url, kind: &str, body: Vec<u8>) -> Request<'a> {
        Request { method: "POST", headers: vec![("Content-Type".into(), kind.into())], body, ..Request::get(url) }
    }
    pub fn custom(method: &'a str, url: Url, headers: Vec<(String, String)>, body: Option<Vec<u8>>) -> Request<'a> {
        Request { method, headers, body: body.unwrap_or_default(), ..Request::get(url) }
    }
    pub fn login(mut self, l: Option<&'a Login>) -> Self {
        self.login = l;
        self
    }
    pub fn limit(mut self, d: Duration) -> Self {
        self.limit = d;
        self
    }
    pub fn most(mut self, n: usize) -> Self {
        self.most = n;
        self
    }
    pub fn follow(mut self, n: u8) -> Self {
        self.follow = n;
        self
    }

    pub fn checked(mut self) -> Self {
        self.checked = true;
        self
    }

    pub async fn send(mut self) -> AreaResult<Reply> {
        let limit = self.limit;
        let host = self.url.host.clone();
        let go = async {
            let mut auth: Option<String> = None;
            loop {
                let r = self.once(auth.as_deref()).await?;
                if r.status == 401
                    && auth.is_none()
                    && let Some(l) = self.login
                    && let Some(a) = answer(&r, l, self.method, &self.url.path)
                {
                    auth = Some(a);
                    continue;
                }
                if matches!(r.status, 301 | 302 | 303 | 307 | 308)
                    && self.follow > 0
                    && let Some(to) = r.header("location")
                {
                    let to = self.url.join(to)?;
                    // The sign-in stays with the device it was typed for.
                    if to.host != self.url.host {
                        self.login = None;
                    }
                    if r.status == 303 {
                        self.method = "GET";
                        self.body.clear();
                    }
                    (self.url, self.follow, auth) = (to, self.follow - 1, None);
                    continue;
                }
                return Ok(r);
            }
        };
        tokio::time::timeout(limit, go).await.map_err(|_| slow(&host))?
    }

    async fn once(&self, auth: Option<&str>) -> AreaResult<Reply> {
        let u = &self.url;
        let start = Instant::now();
        let mut c = if self.checked && u.tls { trusted(&u.host, u.port).await? } else { connect(&u.host, u.port, u.tls).await? };
        let mut head = format!("{} {} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\n", self.method, u.path, u.host_header());
        let has = |n: &str| self.headers.iter().any(|(k, _)| k.eq_ignore_ascii_case(n));
        if !has("user-agent") {
            head += "User-Agent: Mozilla/5.0 (network tools)\r\n";
        }
        if !has("accept") {
            head += "Accept: */*\r\n";
        }
        for (k, v) in &self.headers {
            if [k, v].iter().any(|s| s.contains(['\r', '\n'])) {
                return Err(AreaError::bad_request("A header cannot have a line break in it."));
            }
            head += &format!("{k}: {v}\r\n");
        }
        if !self.body.is_empty() || matches!(self.method, "POST" | "PUT" | "PATCH") {
            head += &format!("Content-Length: {}\r\n", self.body.len());
        }
        if let Some(a) = auth {
            head += &format!("Authorization: {a}\r\n");
        }
        head += "\r\n";
        let mut out = head.into_bytes();
        out.extend_from_slice(&self.body);
        c.stream.write_all(&out).await.map_err(|e| broken(&u.host, &e))?;
        let _ = c.stream.flush().await;
        let mut r = read_reply(&mut c.stream, self.method == "HEAD", self.most, &u.host).await?;
        r.times = Times { first_byte: r.times.first_byte, total: ms(start), ..c.times };
        (r.tls, r.address, r.url) = (c.tls, c.address.to_string(), u.to_string());
        Ok(r)
    }
}

fn ms(from: Instant) -> f32 {
    from.elapsed().as_secs_f32() * 1000.0
}
pub fn slow(host: &str) -> AreaError {
    AreaError::new(504, "no_answer", format!("{host} did not answer in time."))
}
/// A network error in words. That a device or the internet is not there right now is no fault in the project: these
/// codes are of the quiet kind (`AreaError::only_reach`), a warning in the log. "refused" is not used for a closed
/// port: it also stands for a device that answered and said no, which is a finding.
pub fn broken(host: &str, e: &std::io::Error) -> AreaError {
    use std::io::ErrorKind as K;
    let (code, text) = match e.kind() {
        K::ConnectionRefused => ("nothing_listens", format!("{host} is there, but nothing listens on that port.")),
        K::TimedOut => ("no_answer", format!("{host} did not answer in time.")),
        K::HostUnreachable | K::NetworkUnreachable => ("unreachable", format!("{host} cannot be reached from this computer.")),
        K::ConnectionReset | K::ConnectionAborted | K::BrokenPipe | K::UnexpectedEof => ("closed", format!("{host} closed the connection.")),
        _ => ("network", format!("{host}: {e}")),
    };
    AreaError::new(502, code, text)
}

pub trait Stream: AsyncRead + AsyncWrite + Send + Unpin {}
impl<T: AsyncRead + AsyncWrite + Send + Unpin> Stream for T {}

pub struct Connection {
    pub stream: Box<dyn Stream>,
    pub times: Times,
    pub tls: Option<Tls>,
    pub address: SocketAddr,
}

fn secure(host: &str) -> Result<openssl::ssl::Ssl, openssl::error::ErrorStack> {
    let mut b = SslConnector::builder(SslMethod::tls_client())?;
    // Old cameras and controllers speak nothing newer.
    b.set_min_proto_version(Some(SslVersion::TLS1))?;
    b.set_cipher_list("ALL:!aNULL:!eNULL:@SECLEVEL=0")?;
    // Shown to the user instead of refused: devices in a house sign their own.
    b.set_verify(SslVerifyMode::NONE);
    // Without this no website is trusted on a Mac and on Windows, and `Tls::trusted` is always false there.
    c4_ctx::c4_core::trust::teach(&mut b);
    b.build().configure()?.verify_hostname(true).into_ssl(host)
}
/// Does this port speak TLS? True also when it breaks off after it has shown its certificate,
/// because it wants to see one of ours. Nothing when no connection came about.
pub async fn speaks_tls(host: &str, port: u16) -> Option<bool> {
    let limit = Duration::from_secs(6);
    let tcp = tokio::time::timeout(limit, TcpStream::connect((host, port))).await.ok()?.ok()?;
    let mut s = tokio_openssl::SslStream::new(secure(host).ok()?, tcp).ok()?;
    let done = tokio::time::timeout(limit, Pin::new(&mut s).connect()).await;
    Some(matches!(done, Ok(Ok(()))) || s.ssl().peer_certificate().is_some())
}

/// Look a name up; a house speaks IPv4, so that comes first.
pub async fn resolve(host: &str, port: u16) -> AreaResult<SocketAddr> {
    let none = || AreaError::new(502, "no_such_name", format!("No device is called \"{host}\"."));
    let all: Vec<SocketAddr> = tokio::net::lookup_host((host, port)).await.map_err(|_| none())?.collect();
    all.iter().find(|a| a.is_ipv4()).or(all.first()).copied().ok_or_else(none)
}

pub async fn connect(host: &str, port: u16, tls: bool) -> AreaResult<Connection> {
    let mut times = Times::default();
    let t = Instant::now();
    let address = resolve(host, port).await?;
    times.dns = ms(t);
    let t = Instant::now();
    let tcp = tokio::time::timeout(Duration::from_secs(6), TcpStream::connect(address))
        .await
        .map_err(|_| slow(host))?
        .map_err(|e| broken(host, &e))?;
    let _ = tcp.set_nodelay(true);
    crate::sys::short_queue(&tcp);
    times.connect = ms(t);
    if !tls {
        return Ok(Connection { stream: Box::new(tcp), times, tls: None, address });
    }
    let t = Instant::now();
    let failed = |e: String| AreaError::new(502, "tls", format!("{host} did not agree on a secure connection. {e}"));
    let ssl = secure(host).map_err(|e| failed(e.to_string()))?;
    let mut s = tokio_openssl::SslStream::new(ssl, tcp).map_err(|e| failed(e.to_string()))?;
    tokio::time::timeout(Duration::from_secs(8), Pin::new(&mut s).connect())
        .await
        .map_err(|_| slow(host))?
        .map_err(|e| failed(e.to_string()))?;
    times.tls = ms(t);
    let ssl = s.ssl();
    let verdict = ssl.verify_result();
    let ok = verdict == openssl::x509::X509VerifyResult::OK;
    let tls = Tls {
        version: ssl.version_str().into(),
        cipher: ssl.current_cipher().map(|c| c.name().to_string()).unwrap_or_default(),
        chain: ssl.peer_cert_chain().map(|c| c.iter().map(cert).collect()).unwrap_or_default(),
        trusted: ok,
        why_not: (!ok).then(|| verdict.error_string().to_string()),
    };
    Ok(Connection { stream: Box::new(s), times, tls: Some(tls), address })
}

/// Only with a certificate that this computer trusts, for this name.
async fn trusted(host: &str, port: u16) -> AreaResult<Connection> {
    let address = resolve(host, port).await?;
    let go = async {
        let tcp = TcpStream::connect(address).await.map_err(|e| broken(host, &e))?;
        c4_ctx::c4_core::trust::secure(host, tcp).await.map_err(|why| AreaError::new(502, "not_trusted", format!("{host}: {why}")))
    };
    let s = tokio::time::timeout(Duration::from_secs(12), go).await.map_err(|_| slow(host))??;
    Ok(Connection { stream: Box::new(s), times: Times::default(), tls: None, address })
}

fn name(n: &openssl::x509::X509NameRef) -> String {
    let all: Vec<String> = n
        .entries()
        .filter_map(|e| Some(format!("{}={}", e.object().nid().short_name().ok()?, e.data().to_string().ok()?)))
        .collect();
    all.join(", ")
}
fn cert(c: &X509Ref) -> Cert {
    use openssl::pkey::Id;
    let left = Asn1Time::days_from_now(0).ok().and_then(|now| now.diff(c.not_after()).ok()).map_or(0, |d| d.days as i64);
    let mut names = vec![];
    for n in c.subject_alt_names().iter().flatten() {
        if let Some(d) = n.dnsname() {
            names.push(d.to_string());
        } else if let Some(ip) = n.ipaddress() {
            names.push(<[u8; 4]>::try_from(ip).map_or_else(|_| hex::encode(ip), |v4| std::net::Ipv4Addr::from(v4).to_string()));
        }
    }
    let key = c.public_key().map_or(String::new(), |k| {
        let kind = match k.id() {
            Id::RSA => "RSA",
            Id::EC => "EC",
            Id::ED25519 => "Ed25519",
            Id::DSA => "DSA",
            _ => "key",
        };
        format!("{kind} {} bit", k.bits())
    });
    Cert {
        subject: name(c.subject_name()),
        issuer: name(c.issuer_name()),
        names,
        from: c.not_before().to_string(),
        until: c.not_after().to_string(),
        days_left: left,
        self_signed: name(c.subject_name()) == name(c.issuer_name()),
        key,
        signature: c.signature_algorithm().object().nid().long_name().unwrap_or("").into(),
        serial: c.serial_number().to_bn().ok().and_then(|b| b.to_hex_str().ok().map(|s| s.to_string())).unwrap_or_default(),
        sha256: c.digest(openssl::hash::MessageDigest::sha256()).map(|d| crate::vendor::mac_text(&d)).unwrap_or_default(),
    }
}

async fn read_reply(s: &mut Box<dyn Stream>, head_only: bool, most: usize, host: &str) -> AreaResult<Reply> {
    let start = Instant::now();
    let odd = || AreaError::new(502, "not_http", format!("{host} answered, but not as a web page."));
    let mut buf = Vec::with_capacity(8192);
    let mut first = 0.0;
    let (mut r, at) = loop {
        let n = s.read_buf(&mut buf).await.map_err(|e| broken(host, &e))?;
        if first == 0.0 {
            first = ms(start);
        }
        if n == 0 {
            return Err(if buf.is_empty() { broken(host, &std::io::ErrorKind::UnexpectedEof.into()) } else { odd() });
        }
        let mut headers = [httparse::EMPTY_HEADER; 100];
        let mut p = httparse::Response::new(&mut headers);
        let end = match p.parse(&buf) {
            Ok(httparse::Status::Complete(at)) => {
                let headers = p.headers.iter().map(|h| (h.name.to_string(), String::from_utf8_lossy(h.value).into_owned())).collect();
                (Reply { status: p.code.unwrap_or(0), reason: p.reason.unwrap_or("").into(), headers, ..Default::default() }, at)
            }
            Ok(_) if buf.len() < 65_536 => continue,
            _ => return Err(odd()),
        };
        if end.0.status != 100 {
            break end;
        }
        buf.drain(..end.1);
    };
    r.times.first_byte = first;
    let mut raw = buf.split_off(at);
    if head_only || r.status == 204 || r.status == 304 {
        return Ok(r);
    }
    let chunked = r.header("transfer-encoding").is_some_and(|t| t.to_ascii_lowercase().contains("chunked"));
    let length = r.header("content-length").and_then(|l| l.trim().parse::<usize>().ok());
    let done = |raw: &Vec<u8>| match (chunked, length) {
        (true, _) => raw.ends_with(b"\r\n\r\n") && unchunk(raw).1,
        (_, Some(n)) => raw.len() >= n,
        _ => false,
    };
    while !done(&raw) {
        if raw.len() >= most {
            r.cut = true;
            break;
        }
        // Old devices close without a proper goodbye; what came is what there is.
        match s.read_buf(&mut raw).await {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
    }
    r.body = if chunked { unchunk(&raw).0 } else { raw };
    if let Some(n) = length.filter(|_| !chunked) {
        r.body.truncate(n);
    }
    if r.body.len() > most {
        r.body.truncate(most);
        r.cut = true;
    }
    Ok(r)
}

/// The body without the chunk marks, and whether the last chunk was there.
fn unchunk(mut b: &[u8]) -> (Vec<u8>, bool) {
    let mut out = Vec::with_capacity(b.len());
    loop {
        let Some(end) = b.windows(2).position(|w| w == b"\r\n") else { return (out, false) };
        let size = std::str::from_utf8(&b[..end]).ok().and_then(|s| usize::from_str_radix(s.split(';').next()?.trim(), 16).ok());
        let Some(size) = size.filter(|s| *s > 0) else { return (out, true) };
        b = &b[end + 2..];
        if b.len() < size.saturating_add(2) {
            out.extend_from_slice(&b[..b.len().min(size)]);
            return (out, false);
        }
        out.extend_from_slice(&b[..size]);
        b = &b[size + 2..];
    }
}

/// The parts of a `WWW-Authenticate: Digest ...` header.
fn parts(h: &str) -> Vec<(String, String)> {
    let mut out = vec![];
    let mut rest = h.trim();
    while let Some((k, v)) = rest.split_once('=') {
        let v = v.trim_start();
        let (v, after) = match v.strip_prefix('"') {
            Some(q) => q.split_once('"').unwrap_or((q, "")),
            None => v.split_once(',').unwrap_or((v, "")),
        };
        out.push((k.trim_matches([',', ' ']).to_ascii_lowercase(), v.trim().to_string()));
        rest = after;
    }
    out
}

/// The `Authorization` that answers a 401 of a web page or of a video stream.
pub fn authorize(asked: &[&str], l: &Login, method: &str, uri: &str) -> Option<String> {
    let is = |h: &str, kind: &str| h.get(..kind.len()).is_some_and(|k| k.eq_ignore_ascii_case(kind));
    let mut digests: Vec<_> = asked.iter().filter(|h| is(h, "digest")).map(|h| parts(&h[6..])).collect();
    let sha = |p: &[(String, String)]| p.iter().any(|(k, v)| k == "algorithm" && v.to_ascii_uppercase().starts_with("SHA-256"));
    digests.sort_by_key(|p| sha(p));
    let Some(p) = digests.first() else {
        use base64::Engine;
        let both = base64::engine::general_purpose::STANDARD.encode(format!("{}:{}", l.user, l.password));
        return asked.iter().any(|h| is(h, "basic")).then(|| format!("Basic {both}"));
    };
    let get = |k: &str| p.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
    let h = |s: String| if sha(p) { hex::encode(openssl::sha::sha256(s.as_bytes())) } else { hex::encode(Md5::digest(s.as_bytes())) };
    let (realm, nonce) = (get("realm").unwrap_or(""), get("nonce")?);
    let a1 = h(format!("{}:{realm}:{}", l.user, l.password));
    let a2 = h(format!("{method}:{uri}"));
    let mut out = format!("Digest username=\"{}\", realm=\"{realm}\", nonce=\"{nonce}\", uri=\"{uri}\"", l.user);
    if get("qop").is_some_and(|q| q.split(',').any(|q| q.trim() == "auth")) {
        let c = hex::encode(rand::random::<[u8; 8]>());
        out += &format!(", qop=auth, nc=00000001, cnonce=\"{c}\", response=\"{}\"", h(format!("{a1}:{nonce}:00000001:{c}:auth:{a2}")));
    } else {
        out += &format!(", response=\"{}\"", h(format!("{a1}:{nonce}:{a2}")));
    }
    if let Some(o) = get("opaque") {
        out += &format!(", opaque=\"{o}\"");
    }
    if let Some(a) = get("algorithm") {
        out += &format!(", algorithm={a}");
    }
    Some(out)
}
fn answer(r: &Reply, l: &Login, method: &str, uri: &str) -> Option<String> {
    let asked: Vec<&str> = r.headers.iter().filter(|(k, _)| k.eq_ignore_ascii_case("www-authenticate")).map(|(_, v)| v.as_str()).collect();
    authorize(&asked, l, method, uri)
}

/// The title of a page, in one line.
pub fn title(html: &str) -> Option<String> {
    let low = html.to_ascii_lowercase();
    let a = low.find("<title")?;
    let a = a + low[a..].find('>')? + 1;
    let b = a + low[a..].find("</title")?;
    let t = html.get(a..b)?.split_whitespace().collect::<Vec<_>>().join(" ");
    let t = [("&lt;", "<"), ("&gt;", ">"), ("&quot;", "\""), ("&#39;", "'"), ("&nbsp;", " "), ("&reg;", ""), ("&trade;", ""), ("&amp;", "&")]
        .iter()
        .fold(t, |t, (a, b)| t.replace(a, b));
    let t: String = t.trim().chars().take(80).collect();
    (!t.is_empty()).then_some(t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_addresses() {
        let u = Url::parse("192.168.1.20").unwrap();
        assert_eq!((u.tls, u.port, u.path.as_str()), (false, 80, "/"));
        let u = Url::parse("https://cam.local:8443/a?b=c").unwrap();
        assert_eq!(u.to_string(), "https://cam.local:8443/a?b=c");
        assert_eq!(u.join("/x").unwrap().path, "/x");
        let e = Url::parse("http://me:made-up@10.0.0.1/").unwrap_err();
        assert!(!e.message.contains("made-up"));
        assert!(Url::parse("ftp://x").is_err() && Url::parse("http://a b/").is_err());
    }

    /// A camera, a router or a server that is not there: a port of this computer that is closed, and one that hangs
    /// up. The quiet kind, as a camera is asked for a picture. What answers with something else is a finding.
    #[tokio::test]
    async fn what_is_not_there_is_no_fault() {
        let picture = |port: u16| async move { Request::get(Url::parse(&format!("http://127.0.0.1:{port}/snapshot.jpg")).unwrap()).most(12 << 20).limit(Duration::from_secs(10)).follow(1).send().await.unwrap_err() };
        let gone = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let e = picture(gone).await;
        assert_eq!((e.status, e.code.as_str(), e.only_reach()), (502, "nothing_listens", true), "{e:?}");
        let serve = |says: &'static [u8]| async move {
            let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let port = l.local_addr().unwrap().port();
            tokio::spawn(async move { while let Ok((mut s, _)) = l.accept().await { if !says.is_empty() { let mut q = [0u8; 2048]; let _ = tokio::io::AsyncReadExt::read(&mut s, &mut q).await; let _ = tokio::io::AsyncWriteExt::write_all(&mut s, says).await; } } });
            port
        };
        let e = picture(serve(b"").await).await;
        assert_eq!((e.code.as_str(), e.only_reach()), ("closed", true), "{e:?}");
        assert!(slow("10.77.0.3").only_reach() && broken("10.77.0.3", &std::io::ErrorKind::HostUnreachable.into()).only_reach() && broken("10.77.0.3", &std::io::ErrorKind::TimedOut.into()).only_reach());
        let e = picture(serve(b"220 this is no web page\r\n").await).await;
        assert_eq!((e.code.as_str(), e.only_reach()), ("not_http", false), "{e:?}");
        assert!(!broken("10.77.0.3", &std::io::ErrorKind::PermissionDenied.into()).only_reach());
    }
    #[test]
    fn unchunks() {
        assert_eq!(unchunk(b"4\r\nWiki\r\n5;x=1\r\npedia\r\n0\r\n\r\n"), (b"Wikipedia".to_vec(), true));
        assert_eq!(unchunk(b"4\r\nWi"), (b"Wi".to_vec(), false));
    }

    #[test]
    fn digest_as_in_the_standard() {
        // The example of RFC 2617, in the older form without qop.
        let l = Login { user: "Mufasa".into(), password: "Circle Of Life".into() };
        let ask = "Digest realm=\"testrealm@host.com\", nonce=\"dcd98b7102dd2f0e8b11d0f600bfb0c093\", opaque=\"5ccc069c403ebaf9f0171e9517f40e41\"";
        let a = authorize(&[ask], &l, "GET", "/dir/index.html").unwrap();
        assert!(a.contains("response=\"670fd8c2df070c60b045671b8b24ff02\""), "{a}");
        assert!(a.contains("opaque=") && !a.contains("Circle"));
        assert!(authorize(&["Basic realm=\"x\""], &l, "GET", "/").unwrap().starts_with("Basic "));
        assert!(authorize(&["Bearer"], &l, "GET", "/").is_none());
        assert_eq!(format!("{l:?}"), "Login(Mufasa, hidden)");
    }

    #[test]
    fn titles() {
        assert_eq!(title("<HTML><Title lang=x>\n Lobby &amp; Gate\n camera</TITLE>").as_deref(), Some("Lobby & Gate camera"));
        assert_eq!(title("<title></title>"), None);
    }
}
