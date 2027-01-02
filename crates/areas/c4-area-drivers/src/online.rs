//! The public driver database (no login): search, newest version, download.
//!
//! A port of the online half of `engine/driver_library.py`. Only two places are ever asked:
//! the database itself and the file address it hands out, both over checked HTTPS. A file is
//! kept only when it matches the checksum the database gave for it.

use crate::{driverfile, library, shelf};
use c4_ctx::c4_core::http::{self, quote, urlencode, Reply, Request};
use c4_ctx::{json, AreaError, AreaResult, Ctx, Value};
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Semaphore;
use tokio::task::JoinSet;

const HOST: &str = "resources.snapone.com";
const BASE: &str = "/api/v1/public/drivers/";
/// Where the database keeps its files.
const FILE_DOMAINS: &[&str] = &["snapone.com", "control4.com"];
/// Used when no controller is open.
const DEFAULT_OS: &str = "4.3.0";

fn offline(what: impl std::fmt::Display) -> AreaError {
    let why = what.to_string();
    let alone = ["lookup address", "name resolution", "unreachable"].iter().any(|w| why.contains(w));
    let said = if alone { "This computer has no internet right now, so the online driver database cannot be asked." } else { "The online driver database did not answer." };
    AreaError::new(502, "offline", format!("{said} Drivers on this computer and on the controller still work.")).with_detail(json!({ "why": why }))
}

fn split_url(url: &str) -> Result<(String, String), AreaError> {
    let rest = url.strip_prefix("https://").ok_or_else(|| AreaError::new(502, "unsafe_download", "The database gave a download address that is not https. It was not used."))?;
    let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
    let host = host.to_ascii_lowercase();
    if !FILE_DOMAINS.iter().any(|d| host == *d || host.ends_with(&format!(".{d}"))) {
        return Err(AreaError::new(502, "unsafe_download", "The database gave a download address at a place this program does not know. It was not used."));
    }
    Ok((host, format!("/{path}")))
}

async fn get(host: &str, path: &str, limit: Duration) -> Result<Reply, AreaError> {
    let work = async {
        let tcp = tokio::net::TcpStream::connect((host, 443)).await.map_err(offline)?;
        let ssl = c4_ctx::c4_core::trust::connector()
            .and_then(|c| c.configure())
            .and_then(|c| c.into_ssl(host))
            .map_err(offline)?;
        let mut s = tokio_openssl::SslStream::new(ssl, tcp).map_err(offline)?;
        Pin::new(&mut s).connect().await.map_err(offline)?;
        let req = Request::new("GET", host, path).header("User-Agent", "c4composer/0.1").header("Connection", "close");
        http::send(&mut s, &req).await.map_err(offline)
    };
    tokio::time::timeout(limit, work).await.map_err(|_| offline("no answer in time"))?
}

async fn api(path: &str, os: &str, query: &[(&str, &str)]) -> Result<Option<Value>, AreaError> {
    let mut q = vec![("osVersion", os)];
    q.extend_from_slice(query);
    let r = get(HOST, &format!("{BASE}{path}?{}", urlencode(&q)), Duration::from_secs(30)).await?;
    match r.status {
        200 => r.json().map(Some).map_err(offline),
        404 => Ok(None),
        // Who asks too fast is refused for a while. It is no fault of the line.
        n @ (403 | 429) => Err(AreaError::new(502, SLOW, "The online driver database wants to be asked more slowly. Wait a few minutes, then try again.").with_detail(json!({ "why": format!("answer {n}") }))),
        n => Err(offline(format!("answer {n}"))),
    }
}
/// The code of the error when the database was asked too fast.
pub const SLOW: &str = "slow_down";
/// One page of the search, as the database gives it.
pub(crate) async fn page(os: &str, query: &[(&str, &str)]) -> Result<Value, AreaError> { Ok(api("search", os, query).await?.unwrap_or(Value::Null)) }
/// The row of exactly this file name, with a download address that works now.
pub(crate) async fn by_name(os: &str, file: &str) -> Result<Option<Value>, AreaError> {
    Ok(api(&format!("by-filename/{}", quote(file)), os, &[]).await?.map(|r| ["result", "resource"].iter().find_map(|k| r.get(*k).filter(|x| x.is_object())).cloned().unwrap_or(r)))
}

/// The controller's own version when one is open, so only drivers it can run are offered.
pub(crate) fn os_of(ctx: &Ctx, asked: Option<&str>) -> String {
    if let Some(o) = asked.map(str::trim).filter(|o| !o.is_empty()) {
        return o.to_string();
    }
    let v = ctx.status();
    let v = v.pointer("/director/version").and_then(Value::as_str).unwrap_or("");
    let parts: Vec<&str> = v.split('.').take(3).collect();
    if parts.len() == 3 && parts.iter().all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit())) {
        parts.join(".")
    } else {
        DEFAULT_OS.into()
    }
}

fn text(v: &Value, k: &str) -> String {
    match v.get(k) {
        Some(Value::String(s)) => s.trim().to_string(),
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    }
}
fn texts(v: &Value, k: &str) -> Vec<String> {
    v.get(k).and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect()).unwrap_or_default()
}

/// A note of the database as plain lines: it comes with the marks of a web page (`<br>`, `<b>`).
pub fn plain(note: &str) -> String {
    let mut out = String::new();
    let mut rest = note;
    while let Some(at) = rest.find('<') {
        out.push_str(&rest[..at]);
        let after = &rest[at + 1..];
        // A mark of a page begins with a letter or a slash right after the sign. Anything else ("level < 5") is text.
        let end = if after.starts_with(|c: char| c.is_ascii_alphabetic() || c == '/' || c == '!') { after.find('>') } else { None };
        let Some(end) = end else { out.push('<'); rest = after; continue };
        let name: String = after[..end].trim_start_matches('/').chars().take_while(|c| c.is_ascii_alphanumeric()).collect::<String>().to_ascii_lowercase();
        if matches!(name.as_str(), "br" | "p" | "div" | "li" | "tr" | "h1" | "h2" | "h3") { out.push('\n') }
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    let out = out.replace("&nbsp;", " ").replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&#39;", "'").replace("&amp;", "&");
    out.lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join("\n")
}

/// One database row in the same words as a library row.
fn row(r: &Value, lib: Option<&library::Library>) -> Value {
    let file = text(r, "filename");
    let local = lib.and_then(|l| library::find(l, &file)).filter(|e| e.source == "file").map(|e| e.latest.version.clone());
    let newer = local.as_ref().map(|v| library::compare_versions(&text(r, "version"), v).is_gt());
    json!({
        "file": file, "name": text(r, "name"), "manufacturer": text(r, "manufacturer"), "model": text(r, "model"),
        "creator": text(r, "creator"), "version": text(r, "version"), "control": text(r, "control"),
        "proxies": texts(r, "proxy"), "categories": texts(r, "composerCategory"), "search_types": texts(r, "searchType"),
        "connections": texts(r, "connectionNames"), "replaces": texts(r, "replaces"),
        "notes": texts(r, "notes").iter().map(|n| plain(n)).filter(|n| !n.is_empty()).collect::<Vec<_>>(),
        "agent": r["isAgent"] == true, "certified": r["certified"] == true, "beta": r["isBeta"] == true,
        "min_os": text(r, "minimumOSVersion"), "modified": text(r, "dateLastModified").get(..10).unwrap_or("").to_string(),
        "sha256": text(r, "sha256").to_lowercase(), "local_version": local, "newer_than_local": newer,
    })
}

/// `online_search`.
pub async fn search(ctx: &Ctx, a: &c4_ctx::Args) -> AreaResult {
    let os = os_of(ctx, a.opt_str("os")?);
    let (from, size) = (a.i64_or("from", 0)?.max(0).to_string(), a.i64_or("size", 50)?.clamp(1, 200).to_string());
    let mut q: Vec<(&str, String)> = vec![("from", from.clone()), ("size", size.clone())];
    for (ours, theirs) in [("q", "q"), ("manufacturer", "manufacturer"), ("model", "model"), ("proxy", "primaryProxy")] {
        if let Some(v) = a.opt_str(ours)?.map(str::trim).filter(|v| !v.is_empty()) {
            q.push((theirs, v.to_string()));
        }
    }
    for (ours, theirs) in [("agents", "isAgent"), ("certified", "certified")] {
        if let Some(v) = a.opt_bool(ours)? {
            q.push((theirs, v.to_string()));
        }
    }
    let q: Vec<(&str, &str)> = q.iter().map(|(k, v)| (*k, v.as_str())).collect();
    let key = format!("drivers:online:{os}:{}", urlencode(&q));
    let got = ctx
        .cached(&key, Duration::from_secs(600), || async { Ok(api("search", &os, &q).await?.unwrap_or(Value::Null)) })
        .await?;
    let lib = library::get(ctx).await.ok();
    let rows: Vec<Value> = got["results"].as_array().map(|a| a.iter().map(|r| row(r, lib.as_deref())).collect()).unwrap_or_default();
    Ok(json!({ "total": got["total"], "from": from.parse::<i64>().unwrap_or(0), "os": os, "results": rows }))
}

/// The database row of one file, or `None` when the database does not have it.
pub async fn lookup(ctx: &Ctx, file: &str, os: Option<&str>) -> Result<Arc<Option<Value>>, AreaError> {
    let os = os_of(ctx, os);
    let key = format!("drivers:onlinefile:{os}:{}", file.to_ascii_lowercase());
    ctx.cached(&key, Duration::from_secs(600), || async {
        if let Some(r) = by_name(&os, file).await? { return Ok(Some(r)) }
        // That lookup minds capital letters; the search does not.
        let stem = file.rsplit_once('.').map_or(file, |(s, _)| s);
        let r = api("search", &os, &[("q", stem), ("from", "0"), ("size", "50")]).await?.unwrap_or(Value::Null);
        Ok(r["results"].as_array().and_then(|a| a.iter().find(|x| text(x, "filename").eq_ignore_ascii_case(file))).cloned())
    })
    .await
}

/// Fetch the newest version of a file and keep it in the library. `None`: the database does not have it.
pub async fn fetch(ctx: &Ctx, file: &str, os: Option<&str>) -> Result<Option<library::Added>, AreaError> {
    if !driverfile::is_driver_name(file) || file.contains(['/', '\\']) {
        return Err(AreaError::bad_request("Give the driver's file name, ending in .c4i or .c4z."));
    }
    let found = match lookup(ctx, file, os).await {
        // Without internet the Driver Library may have it, and then its own list says which one it is.
        Err(e) => match shelf::row(ctx, file).await { Some(r) => Arc::new(Some(r)), None => return Err(e) },
        Ok(f) => f,
    };
    let Some(r) = found.as_ref() else { return Ok(None) };
    let name = text(r, "filename");
    if let Some(b) = shelf::bytes_of(ctx, &name, &text(r, "sha256")).await { return library::add_bytes(ctx, &name, b, "online").await.map(Some) }
    let body = body(r).await.inspect_err(|e| if e.code == "offline" { ctx.invalidate("drivers:onlinefile:") })?;
    let added = library::add_bytes(ctx, &name, body, "online").await?;
    Ok(Some(added))
}

/// The file of a database row, whole and checked.
pub(crate) async fn body(r: &Value) -> Result<Vec<u8>, AreaError> {
    let (sha, name) = (text(r, "sha256").to_lowercase(), text(r, "filename"));
    if sha.len() != 64 {
        return Err(AreaError::new(502, "no_checksum", format!("The database gives no checksum for {name}, so the file cannot be trusted. It was not downloaded.")));
    }
    let url = text(r, "downloadUrl");
    let mut at = split_url(&url)?;
    let mut reply = get(&at.0, &at.1, Duration::from_secs(90)).await?;
    for _ in 0..3 {
        if !(300..400).contains(&reply.status) { break }
        let Some(to) = reply.header("Location").map(str::to_string) else { break };
        at = split_url(&to)?;
        reply = get(&at.0, &at.1, Duration::from_secs(90)).await?;
    }
    // The address in a stored row runs out after a while: the caller asks for a new one next time.
    if reply.status != 200 { return Err(offline(format!("download of {name}: answer {}", reply.status))) }
    if library::sha256_hex(&reply.body) != sha {
        return Err(AreaError::new(502, "damaged_download", format!("{name} did not arrive whole: it does not match its checksum. Nothing was kept.")));
    }
    Ok(reply.body)
}

/// `download`.
pub async fn download(ctx: &Ctx, file: &str, os: Option<&str>) -> AreaResult {
    match fetch(ctx, file, os).await? {
        Some(a) => Ok(json!(a)),
        None => Err(AreaError::not_found(format!("{file} is not in the online database."))),
    }
}

/// `check_online`: the newest online version of each file. Six at a time.
pub async fn check(ctx: &Ctx, files: Vec<String>, os: Option<String>) -> AreaResult {
    let gate = Arc::new(Semaphore::new(6));
    let mut set = JoinSet::new();
    for f in files {
        let (ctx, gate, os) = (ctx.clone(), gate.clone(), os.clone());
        set.spawn(async move {
            let _turn = gate.acquire_owned().await;
            let r = lookup(&ctx, &f, os.as_deref()).await;
            (f, r)
        });
    }
    let (mut out, mut failed, mut last) = (serde_json::Map::new(), 0, None);
    while let Some(r) = set.join_next().await {
        let Ok((f, r)) = r else { continue };
        match r {
            Ok(v) => {
                out.insert(f, v.as_ref().as_ref().map_or(Value::Null, |v| row(v, None)));
            }
            Err(e) => { failed += 1; last = Some(e) }
        }
    }
    match last {
        // Nothing worked: that is no answer, not "no updates".
        Some(e) if out.is_empty() => Err(e),
        _ => Ok(json!({ "os": os_of(ctx, os.as_deref()), "files": out, "failed": failed })),
    }
}

/// The driver for a device that announced itself, from the database: `(file, how)`.
pub async fn by_type(ctx: &Ctx, device_type: &str, model: &str, manufacturer: &str) -> Result<Option<String>, AreaError> {
    if device_type.is_empty() { return Ok(None) }
    let os = os_of(ctx, None);
    for words in [model, manufacturer].into_iter().filter(|w| !w.is_empty()) {
        let r = api("search", &os, &[("q", words), ("from", "0"), ("size", "200")]).await?.unwrap_or(Value::Null);
        let hit = r["results"].as_array().and_then(|a| a.iter().find(|x| texts(x, "searchType").iter().any(|t| t.eq_ignore_ascii_case(device_type))));
        if let Some(h) = hit { return Ok(Some(text(h, "filename"))) }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Nothing listens where the driver database should be (a port of this computer that is closed again): the quiet
    /// kind, a warning in the log. A file that does not match its checksum is a fault.
    #[tokio::test]
    async fn a_database_that_cannot_be_reached_is_no_fault() {
        let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let e = offline(tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap_err());
        assert_eq!((e.status, e.code.as_str(), e.only_reach()), (502, "offline", true), "{e:?}");
        assert!(e.message.starts_with("The online driver database did not answer."), "{e:?}");
        assert!(!AreaError::new(502, "damaged_download", "It did not arrive whole.").only_reach() && !AreaError::new(502, SLOW, "slowly").only_reach());
    }

    #[test]
    fn only_known_places_over_https() {
        assert_eq!(split_url("https://resource.snapone.com/a/b.c4z?x=1").unwrap(), ("resource.snapone.com".into(), "/a/b.c4z?x=1".into()));
        assert!(split_url("http://resource.snapone.com/a").is_err());
        assert!(split_url("https://snapone.com.example.org/a").is_err());
        assert!(split_url("https://evilsnapone.com/a").is_err());
        assert!(split_url("https://user@snapone.com:99@example.org/a").is_err());
    }
    #[test]
    fn a_note_is_plain_text() {
        assert_eq!(plain("<br><b>Certification:</b><br>Tested on OS 3 &amp; 4<br/>"), "Certification:\nTested on OS 3 & 4");
        assert_eq!(plain("Works when level < 5 and > 2"), "Works when level < 5 and > 2");
        assert_eq!(plain("<p>One</p><p>Two</p>"), "One\nTwo");
        let r = row(&json!({ "filename": "tv.c4z", "notes": ["<br><b>Note:</b><br>Use port 2", "<br>"] }), None);
        assert_eq!(r["notes"], json!(["Note:\nUse port 2"]));
    }
    #[test]
    fn a_row_uses_the_words_of_the_library() {
        let r = row(&json!({ "filename": "tv.c4z", "version": "12", "proxy": ["tv"], "composerCategory": ["Audio/Video"], "isAgent": false, "certified": true, "dateLastModified": "2026-09-29T10:00:00Z" }), None);
        assert_eq!((r["file"].as_str(), r["proxies"][0].as_str(), r["modified"].as_str()), (Some("tv.c4z"), Some("tv"), Some("2026-09-29")));
        assert_eq!(r["certified"], true);
        assert!(r["local_version"].is_null());
    }
}
