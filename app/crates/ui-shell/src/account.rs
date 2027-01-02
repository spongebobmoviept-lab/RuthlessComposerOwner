//! The dealer account and the systems that are reached through it, on top of `c4_core::cloud`.
//!
//! Never tried against the real service from here: the sign-in is the owner's to try. The password is
//! typed by a person and handed over in memory; no op takes it. It is kept only with the person's yes
//! ("Keep me signed in on this computer", on unless switched off), in the password store of the computer
//! or a private scrambled file: the token lasts a day, and the owner decided on Dec 23, 2026 that his own
//! computer shall not sign him out again and again. A kept password that is refused is taken away at once.
use crate::desk::{Remote, Shared, now};
use area::c4_ctx::c4_core::Identity;
use area::log::{Entry, Level, Source, log};
use area::c4_ctx::OTHER;
use area::{AreaError, AreaResult, Ctx, Value, json};
use c4_core::cloud::enroll::{self, Refusal};
use c4_core::cloud::{self, Cloud, CloudError, TokenStore, service_port};

/// The way to an open remote system.
pub struct Link { pub id: String }

pub fn plain(e: CloudError) -> AreaError {
    // Not reaching the account service is no fault: it has the code for that, and the log keeps it as a warning.
    let away = matches!(e, CloudError::Core(c4_core::Error::Io(_) | c4_core::Error::Tls(_) | c4_core::Error::Timeout { .. } | c4_core::Error::Closed(_)));
    let text = match &e {
        CloudError::NotSignedIn => "Sign in to the account first. A sign-in lasts a day.".to_string(),
        CloudError::SignInRefused => "The account name or password was not accepted.".into(),
        CloudError::RemoteAccessOff => "Remote access is switched off for this system. It is switched on in the customer's account.".into(),
        CloudError::WrongController => "Another controller answered than the one that was asked for. Nothing was opened.".into(),
        CloudError::ServiceRefused(_) => "The remote service refused the connection to this controller.".into(),
        CloudError::Http { status, .. } => format!("The account service answered with an error ({status}). Try again in a minute."),
        CloudError::Config(m) => { let mut m = m.clone(); if let Some(f) = m.get_mut(..1) { f.make_ascii_uppercase() } m + "." }
        CloudError::BadReply(m) => format!("The account service gave an answer this program does not know: {m}."),
        CloudError::Core(e) => { let t = e.to_string(); log().push(Entry::new(Level::Warn, Source::App, "account", &format!("could not be reached: {t}"))); unreached(&t).into() }
    };
    if away { AreaError::no_reach(text) } else { AreaError::new(502, "account", text) }
}
/// No answer from the account service, in words that say what to do. What the computer said stands in the log.
fn unreached(e: &str) -> &'static str {
    let e = e.to_lowercase();
    let has = |w: &[&str]| w.iter().any(|w| e.contains(w));
    if has(&["resolve", "lookup", "name or service", "unreachable", "no such host", "not known"]) { "This computer has no internet. Check its connection, then try again." }
    else if has(&["certificate", "ssl", "tls", "handshake"]) { "No safe connection to the account service came about. Check the date and time of this computer; on a hotel or company network, try another one." }
    else if has(&["in time", "timed out", "timeout"]) { "The account service did not answer in time. Check the internet connection, or try again in a minute." }
    else { "The account service could not be reached. Check the internet connection, then try again in a minute." }
}
/// The same one the account of the core has, also for a run with a settings folder of its own.
fn store() -> TokenStore { TokenStore::new() }
async fn blocking<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Result<T, AreaError> { tokio::task::spawn_blocking(f).await.map_err(|e| AreaError::internal(e.to_string())) }

/// How long to wait before signing in again by itself is tried once more.
const AGAIN: std::time::Duration = std::time::Duration::from_secs(300);
/// Somebody was signed in, and the form stands there empty.
fn not_renewed(e: CloudError) -> String { format!("The sign-in from before has run out and could not be renewed by itself. {}", plain(e).message) }
const REFUSED: &str = "The password kept on this computer was not accepted any more. Sign in again.";

/// The account that is signed in, taken from what is kept after a restart. When the token has run out (it lasts
/// a day) and a password is kept, the program signs in again by itself. A refused one is not tried a second time.
async fn signed_in(desk: &Shared) -> Result<Option<Cloud>, AreaError> {
    if let Some(c) = desk.get().cloud.clone().filter(Cloud::is_signed_in) { return Ok(Some(c)) }
    let Ok(key) = cloud::read_app_key() else { return Ok(None) };
    let mut before = None;
    if let Some((kept, _)) = blocking(|| store().load()).await?.map_err(plain)? {
        before = Some(kept.user.clone());
        let mut c = Cloud::new(&key);
        if c.restore(&kept).is_ok() { desk.get().cloud = Some(c.clone()); return Ok(Some(c)) }
    }
    { let d = desk.get(); if d.keeps == Some(false) || d.again.is_some_and(|t| t.elapsed() < AGAIN) { return Ok(None) } }
    let Some(p) = blocking(|| store().load_password()).await? else { desk.get().keeps = Some(false); return Ok(None) };
    // Never by itself as somebody else than the one who was signed in.
    if !p.is_of(before.as_deref()) { let mut d = desk.get(); (d.keeps, d.refused) = (Some(false), Some(OTHER.into())); return Ok(None) }
    { let mut d = desk.get(); d.keeps = Some(true); d.again = Some(std::time::Instant::now()); }
    let mut c = Cloud::new(&key);
    match c.login(&p.user, &p.password).await {
        Ok(_) => {
            if let Some(k) = c.to_stored(None) { let _ = blocking(move || store().save(&k)).await; }
            let mut d = desk.get();
            (d.cloud, d.refused) = (Some(c.clone()), None);
            Ok(Some(c))
        }
        // A wrong password sent again and again locks an account: it is taken away.
        Err(CloudError::SignInRefused) => {
            let _ = blocking(|| store().clear_password()).await;
            let mut d = desk.get();
            (d.keeps, d.refused) = (Some(false), Some(REFUSED.into()));
            Ok(None)
        }
        // The service did not answer: tried again in a few minutes. Until then the form says why it is empty again.
        Err(e) => { desk.get().refused = Some(not_renewed(e)); Ok(None) }
    }
}
pub async fn status(desk: &Shared) -> AreaResult {
    let key = cloud::read_app_key().is_ok();
    let ca = cloud::ca_path().is_file();
    if desk.get().keeps.is_none() { let k = blocking(|| store().load_password().is_some()).await?; desk.get().keeps = Some(k); }
    let c = signed_in(desk).await?;
    let d = desk.get();
    Ok(json!({
        // keep: the program signs in again by itself when the sign-in has run out. sign_why: a kept password was refused.
        "keep": d.keeps == Some(true), "sign_why": d.refused,
        "ready": key, "remote_ready": key && ca,
        "why": if !key { json!("Control4's account service only answers a program that sends a key of its own, and Control4 has given this program none. There is no known place to get one. If somebody gave you the file \"app-key\", choose it here. Opening a remote system then needs a second file, \"control4-ca.pem\".") } else if !ca { json!("The file \"control4-ca.pem\" is missing. With it this program checks that it talks to Control4 and to nobody else. It does not come with this program, and there is no known place to get it. If somebody gave it to you, choose it here.") } else { Value::Null },
        "needs": if !key { json!("app-key") } else if !ca { json!("control4-ca.pem") } else { Value::Null }, "folder": cloud::config_dir().display().to_string(),
        "signed_in": c.is_some(), "user": c.as_ref().and_then(|c| c.user().map(str::to_string)), "expires_at": c.map(|c| c.expires_at()),
        "systems": d.keep.remote, "open": d.link.as_ref().map(|l| l.id.clone()),
    }))
}
/// Keep the file somebody chose for the sign-in in the settings folder. Its content is looked at, never shown or logged.
pub fn take_file(name: &str, from: &std::path::Path, folder: &std::path::Path) -> Result<(), AreaError> {
    let bad = |t: &str| AreaError::bad_request(t.to_string());
    if std::fs::metadata(from).map_err(|e| bad(&format!("The file could not be read: {e}")))?.len() > 1 << 20 { return Err(bad("That is another file: it is much too large.")) }
    let t = std::fs::read(from).map_err(|e| bad(&format!("The file could not be read: {e}")))?;
    let text = String::from_utf8_lossy(&t);
    let fits = if name == "app-key" { let k = text.trim(); !k.is_empty() && k.len() < 500 && !k.contains(char::is_whitespace) } else { text.contains("-----BEGIN CERTIFICATE") && !text.contains("PRIVATE KEY") };
    if !fits { return Err(bad(if name == "app-key" { "That is another file: the key is one line without spaces." } else { "That is another file: it has no certificate in it." })) }
    crate::cert::private(&folder.join(name), &t).map_err(|e| bad(&format!("The file could not be kept: {e}")))
}
/// Not in the list of ops: only the sign-in form can start it, because only it has the password.
pub async fn sign_in(desk: &Shared, ctx: &Ctx, user: &str, keep: bool) -> AreaResult {
    let password = desk.get().password.take().ok_or(AreaError::bad_request("Signing in is done by a person, in the Account window."))?;
    let mut c = Cloud::new(&cloud::read_app_key().map_err(plain)?);
    let r = c.login(user, &password.0).await;
    if let Err(e) = r { drop(password); return Err(plain(e)) }
    let token = c.to_stored(None);
    { let mut d = desk.get(); (d.cloud, d.refused, d.again) = (Some(c), None, None); }
    // The support page takes the same account. It takes some ten requests, so nobody waits for it; Documentation says how it went.
    let (name, word) = (user.to_string(), crate::desk::Secret(password.0.clone()));
    tokio::spawn(async move { let _ = c4_area_docs::support::sign_in(&name, &word.0).await; });
    // Staying signed in after a restart is a comfort: without a place to keep it the sign-in still counts.
    let user = user.to_string();
    let keeps = blocking(move || {
        if let Some(k) = token { let _ = store().save(&k); }
        let kept = if keep { store().save_password(&user, &password.0).is_ok() } else { let _ = store().clear_password(); false };
        drop(password);
        kept
    }).await?;
    desk.get().keeps = Some(keeps);
    let _ = systems(desk, ctx).await;
    status(desk).await
}
/// Not in the list of ops either. Control4 gives this computer its dealer certificate, and the same sign-in opens the account
/// for remote systems where that is set up. `kept`: with the password of the account that is signed in, nothing is typed.
pub async fn certificate(desk: &Shared, ctx: &Ctx, user: &str, keep: bool, kept: bool) -> AreaResult {
    let password = if kept {
        let p = blocking(|| store().load_password()).await?.filter(|p| p.user.eq_ignore_ascii_case(user));
        crate::desk::Secret(p.ok_or(AreaError::bad_request("The password is not kept on this computer any more. Sign out, then sign in again."))?.password)
    } else { desk.get().password.take().ok_or(AreaError::bad_request("Signing in is done by a person, in the window for it."))? };
    let folder = crate::cert::own();
    let got = enroll::enroll(user, &password.0, &folder).await;
    // A password that was turned down is not sent a second time: that locks an account.
    let mut why = Value::Null;
    if !kept && !matches!(got, Err(Refusal::Said(_))) && cloud::read_app_key().is_ok() {
        desk.get().password = Some(password);
        if let Err(e) = sign_in(desk, ctx, user, keep).await { why = json!(e.message) }
    }
    let got = got.map_err(no_certificate)?;
    let (pair, facts) = blocking(move || crate::cert::issued(&got.cert_pem, &got.key_pem, &folder)).await?.map_err(AreaError::internal)?;
    { let mut d = desk.get(); (d.keep.cert, d.keep.key) = pair; d.changed(); }
    Ok(json!({ "until": facts.until, "sign_in": why }))
}
fn no_certificate(e: Refusal) -> AreaError {
    let away = matches!(e, Refusal::Other(c4_core::Error::Io(_) | c4_core::Error::Tls(_) | c4_core::Error::Timeout { .. } | c4_core::Error::Closed(_)));
    let text = match e {
        Refusal::NoLicenseFree => "All Composer Pro licenses of this dealer account are in use. Free one in the dealer account at Control4, then press the button again.".to_string(),
        Refusal::Said(t) => format!("Control4 gave no certificate. It said: {}{}", t.trim(), if t.trim().ends_with('.') { "" } else { "." }),
        Refusal::Other(c4_core::Error::Invalid(t)) => format!("No certificate came back: {t}."),
        Refusal::Other(e) => { let t = e.to_string(); log().push(Entry::new(Level::Warn, Source::App, "certificate", &format!("could not be asked for: {t}"))); unreached(&t).into() }
    };
    if away { AreaError::no_reach(text) } else { AreaError::new(502, "certificate", text) }
}
pub async fn sign_out(desk: &Shared, ctx: &Ctx) -> AreaResult {
    ctx.account().adopt(None, false);
    { let mut d = desk.get(); d.cloud = None; d.password = None; (d.keeps, d.refused, d.again) = (Some(false), None, None); }
    tokio::spawn(async { c4_area_docs::support::page().sign_out().await });
    blocking(|| store().clear()).await?.map_err(plain)?;
    if blocking(|| store().load()).await?.map_err(plain)?.is_some() { return Err(AreaError::not_confirmed("The sign-in is still kept on this computer.")) }
    status(desk).await
}
/// Everything that goes through the account uses the sign-in of this window, not one from before it.
async fn share(desk: &Shared, ctx: &Ctx) -> Result<(), AreaError> {
    let c = signed_in(desk).await?.ok_or_else(|| plain(CloudError::NotSignedIn))?;
    let keeps = desk.get().keeps == Some(true);
    ctx.account().adopt(Some(c), keeps);
    Ok(())
}
/// The other way round: Control4 may have ended the sign-in, and a new one may have been made with the kept password.
async fn after(desk: &Shared, ctx: &Ctx) -> Result<(), AreaError> {
    let now = ctx.account().current().await?;
    let old = std::mem::replace(&mut desk.get().cloud, now.clone());
    if let (None, Some(mut k)) = (now, old.and_then(|c| c.to_stored(None))) {
        k.expires_at = 1;
        desk.get().refused = Some(ctx.account().ended().message);
        let _ = blocking(move || store().save(&k)).await;
    }
    Ok(())
}
/// Ask the account what it knows and pick out what looks like a controller. Which field holds the
/// list of systems is not known, so this only suggests; opening one is what proves it.
pub async fn systems(desk: &Shared, ctx: &Ctx) -> AreaResult {
    share(desk, ctx).await?;
    let got = ctx.account().systems().await;
    after(desk, ctx).await?;
    let mut d = desk.get();
    for s in got? {
        let (Some(id), name) = (s["id"].as_str(), s["name"].as_str().unwrap_or("").trim()) else { continue };
        // A name somebody gave here stays.
        match d.keep.remote.iter_mut().find(|r| r.id == id) {
            Some(r) if r.name.is_empty() && !name.is_empty() => r.name = name.into(),
            Some(_) => continue,
            None => d.keep.remote.push(Remote { id: id.into(), name: name.into() }),
        }
        d.changed()
    }
    Ok(json!({ "systems": d.keep.remote }))
}
pub fn add(desk: &Shared, id: &str, name: &str) -> AreaResult {
    let id = id.trim();
    cloud::check_common_name(id).map_err(|_| AreaError::bad_request("A controller id looks like control4_ea1_000FFF000000. It is on the controller's label and in its System Manager."))?;
    let mut d = desk.get();
    match d.keep.remote.iter_mut().find(|r| r.id == id) { Some(r) => r.name = name.trim().into(), None => d.keep.remote.push(Remote { id: id.into(), name: name.trim().into() }) }
    d.changed();
    Ok(json!({ "systems": d.keep.remote }))
}
pub fn remove(desk: &Shared, id: &str) -> AreaResult {
    let mut d = desk.get();
    let n = d.keep.remote.len();
    d.keep.remote.retain(|r| r.id != id);
    if n == d.keep.remote.len() { return Err(AreaError::not_found("That system is not in the list.")) }
    d.changed();
    Ok(json!({ "systems": d.keep.remote }))
}
/// Open a system of the signed-in account through the relay, by its controller id.
pub async fn open(desk: &Shared, ctx: &Ctx, id: &str, identity: Option<Identity>, look_only: bool, for_now: bool) -> AreaResult {
    share(desk, ctx).await?;
    // Look only is marked by the controller id before connecting, so nothing can be changed from its first
    // moment; the mark goes over to the controller when it answers, and is taken back if it never does.
    let kept = ctx.systems().list()?.iter().any(|s| s.read_only && s.host.eq_ignore_ascii_case(id));
    // created is true only when this call placed the tag; a mark that was already there (a person's) is left alone.
    let created = (look_only || kept) && ctx.systems().look_first(id, service_port::DIRECTOR, for_now && !kept)?;
    // Set before connecting so the open remote system shows at once.
    desk.get().link = Some(Link { id: id.into() });
    // Through the relay, by the controller id: a Remote reaches the Director and the controller's REST over the
    // tunnel, so reads (backups, driver files) and the read-only guard act on the real controller, not on this
    // computer. Connecting to a local forward port instead left REST and System Manager pointing at 127.0.0.1.
    let mut r = ctx.connect_remote(id, identity.clone()).await;
    if r.as_ref().is_err_and(|e| e.message.contains("HTTP 401")) {
        r = if ctx.account().renew().await? { ctx.connect_remote(id, identity).await } else { Err(ctx.account().ended()) };
        after(desk, ctx).await?;
    }
    if r.is_err() {
        ctx.systems().look_undo(id, created)?;
        desk.get().link = None;
    }
    r.map(|s| json!({ "id": id, "opened_at": now(), "session": s }))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn no_internet_is_said_in_plain_words() {
        for (e, w) in [("network error: failed to lookup address information: Temporary failure in name resolution", "no internet"), ("network unreachable", "no internet"), ("connect timed out", "in time"), ("TLS handshake failed", "date and time"), ("connection reset by peer", "try again")] { assert!(unreached(e).contains(w), "{e}: {}", unreached(e)) }
        let said = plain(CloudError::Core(c4_core::Error::Io(std::io::Error::other("failed to lookup address information")))).message;
        assert_eq!(said, "This computer has no internet. Check its connection, then try again.");
        // Nothing listens where the account service should be: a port of this computer that is closed again. The
        // quiet kind, for the sign-in and for the certificate. An answer that came and is wrong is a fault.
        let dead = || { let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port(); c4_core::Error::Io(std::net::TcpStream::connect(("127.0.0.1", port)).unwrap_err()) };
        for e in [plain(CloudError::Core(dead())), no_certificate(Refusal::Other(dead()))] { assert_eq!((e.status, e.code.as_str(), e.only_reach()), (503, "no_reach", true), "{e:?}") }
        for e in [plain(CloudError::BadReply("no token".into())), plain(CloudError::SignInRefused), no_certificate(Refusal::Said("no".into())), no_certificate(Refusal::Other(c4_core::Error::Invalid("no result".into())))] { assert!(!e.only_reach() && e.status == 502, "{e:?}") }
        let said = not_renewed(CloudError::Core(c4_core::Error::Io(std::io::Error::other("failed to lookup address information"))));
        assert_eq!(said, "The sign-in from before has run out and could not be renewed by itself. This computer has no internet. Check its connection, then try again.");
    }
}
