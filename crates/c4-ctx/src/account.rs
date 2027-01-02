//! The Control4 dealer account: sign in, who is signed in, sign out, and the systems it reaches.
//!
//! The token goes into the system keyring (or a private file when the computer has none that lasts)
//! and is never handed out by anything here. The password is kept the same way when the person says
//! "Keep me signed in on this computer" (on unless they switch it off): the token lasts a day, and
//! the owner decided on Dec 23, 2026 that his own computer shall not sign him out again and again. When
//! the token has run out the program signs in again by itself; a password that is refused is taken
//! away at once and never tried twice.
//! **Never run against the real service from this crate**: the chain is the Python client's, the
//! tests use a stand-in.

use crate::{json, AreaError, AreaResult, Value};
use c4_core::cloud::{
    controller_ids_in, read_app_key, Backend, Cloud, CloudError, RelayConfig, Remote, TokenStore, Transport,
};
use std::sync::{Arc, Mutex};

struct State {
    cloud: Option<Cloud>,
    kept_in: Option<Backend>,
    looked: bool,
    /// A password is kept, so the program can sign in again by itself.
    keeps: bool,
    /// When it last tried that, so that a service that does not answer is not asked over and over.
    tried: Option<std::time::Instant>,
    /// When a refused token was last replaced.
    renewed: Option<std::time::Instant>,
    /// Why nobody is signed in although a sign-in was kept.
    why: Option<String>,
    /// Whose sign-in Control4 ended.
    ended: Option<String>,
}

/// How long to wait before signing in again by itself is tried once more.
const AGAIN: std::time::Duration = std::time::Duration::from_secs(300);
const REFUSED: &str = "The password kept on this computer was not accepted any more. Sign in again.";

/// Control4 does not take the token any more, before its day is over.
pub const ENDED: &str = "Control4 has ended this sign-in. Sign in again.";

/// The same, and the password that is kept belongs to somebody else.
pub const OTHER: &str = "This sign-in has ended, and the password kept on this computer is another account's. Sign in again.";

/// The account. See [`Ctx::account`](crate::Ctx::account).
pub struct Account {
    state: Mutex<State>,
    store: TokenStore,
    transport: Option<Arc<dyn Transport>>,
    relay: Option<RelayConfig>,
    /// One at a time looks in the store and signs in again.
    gate: tokio::sync::Mutex<()>,
}

impl From<CloudError> for AreaError {
    fn from(e: CloudError) -> AreaError {
        let (status, code) = match &e {
            CloudError::NotSignedIn => (401, "not_signed_in"),
            CloudError::SignInRefused => (401, "sign_in_refused"),
            CloudError::RemoteAccessOff => (403, "remote_access_off"),
            CloudError::Config(_) => (409, "account_not_set_up"),
            // The account service could not be reached: no fault, see `AreaError::only_reach`.
            CloudError::Core(e) if away(e) => (503, "no_reach"),
            _ => (502, "account_service"),
        };
        let mut m = e.to_string();
        if let Some(c) = m.get(..1) {
            m = c.to_uppercase() + &m[1..];
        }
        AreaError::new(status, code, m + ".")
    }
}

/// The service was not reached at all: the network, the secure connection, or no answer in time. An answer that is
/// wrong is not this.
fn away(e: &c4_core::Error) -> bool {
    use c4_core::Error as E;
    matches!(e, E::Io(_) | E::Tls(_) | E::Timeout { .. } | E::Closed(_))
}

/// Turn an enrollment refusal into an error the connect screen can show.
fn refusal(r: c4_core::cloud::enroll::Refusal) -> AreaError {
    use c4_core::cloud::enroll::Refusal;
    match r {
        Refusal::NoLicenseFree => AreaError::new(409, "no_license_free", "Every Composer Pro license on your dealer account is in use, and this computer has none. Free one in your dealer account, then connect again."),
        Refusal::Said(s) => AreaError::new(502, "licensing_refused", format!("Control4 would not give a certificate: {s}")),
        Refusal::Other(e) if away(&e) => AreaError::no_reach(format!("The certificate could not be fetched from Control4: {e}.")),
        Refusal::Other(e) => AreaError::new(502, "licensing_service", format!("The certificate could not be fetched from Control4: {e}.")),
    }
}

impl Default for Account {
    fn default() -> Self {
        Account::with(TokenStore::new(), None, None)
    }
}

impl Account {
    /// With another store, service and relay (tests).
    pub fn with(store: TokenStore, transport: Option<Arc<dyn Transport>>, relay: Option<RelayConfig>) -> Account {
        Account {
            state: Mutex::new(State {
                cloud: None,
                kept_in: None,
                looked: false,
                keeps: false,
                tried: None,
                renewed: None,
                why: None,
                ended: None,
            }),
            store,
            transport,
            relay,
            gate: tokio::sync::Mutex::new(()),
        }
    }

    /// Get this computer's dealer certificate from Control4 using the sign-in kept on this computer,
    /// and keep it in `folder`. Returns the certificate and key file paths. Enrollment reuses the
    /// computer's identity, so a repeat takes no second Composer Pro license. The password is used
    /// here and never shown or logged. Fails with a clear reason when no kept sign-in is available,
    /// so the caller can ask the person.
    pub async fn dealer_cert(&self, folder: &std::path::Path) -> AreaResult<(std::path::PathBuf, std::path::PathBuf)> {
        let store = self.store.clone();
        let kept = tokio::task::spawn_blocking(move || store.load_password())
            .await
            .map_err(|e| AreaError::internal(e.to_string()))?
            .ok_or_else(|| AreaError::new(401, "no_kept_sign_in",
                "To get a dealer certificate by itself the program needs your dealer sign-in kept on this computer. Sign in under Remote System with \"Keep me signed in\", or choose the certificate files yourself."))?;
        let issued = match &self.transport {
            Some(t) => c4_core::cloud::enroll::enroll_with(t.clone(), &kept.user, &kept.password, folder).await,
            None => c4_core::cloud::enroll::enroll(&kept.user, &kept.password, folder).await,
        }
        .map_err(refusal)?;
        c4_core::cloud::enroll::store_issued(folder, &issued)
            .map_err(|e| AreaError::new(500, "cert_not_saved", format!("Control4 gave a certificate but it could not be saved: {e}.")))
    }

    fn new_cloud(&self) -> AreaResult<Cloud> {
        Ok(match &self.transport {
            Some(t) => Cloud::with_transport("test", t.clone()),
            None => Cloud::new(&read_app_key()?),
        })
    }

    /// The one that is signed in now, or whether there is nothing more to try at the moment.
    fn quick(&self) -> Option<Option<Cloud>> {
        let s = self.state.lock().unwrap();
        if let Some(c) = s.cloud.clone().filter(Cloud::is_signed_in) {
            return Some(Some(c));
        }
        // Looked already, and nothing is kept to sign in with, or that was tried a moment ago.
        let waits = s.tried.is_some_and(|t| t.elapsed() < AGAIN);
        (s.looked && (!s.keeps || waits)).then_some(None)
    }

    /// The signed-in account. Looks in the store the first time, and when the token has run out
    /// (it lasts a day) signs in again with the kept password, if the person let one be kept.
    async fn cloud(&self) -> AreaResult<Option<Cloud>> {
        if let Some(known) = self.quick() {
            return Ok(known);
        }
        let _one = self.gate.lock().await;
        if let Some(known) = self.quick() {
            return Ok(known);
        }
        let store = self.store.clone();
        // The keyring answers over D-Bus and may take a moment.
        let (kept, password) = tokio::task::spawn_blocking(move || (store.load(), store.load_password()))
            .await
            .map_err(|e| AreaError::internal(e.to_string()))?;
        let mut found = None;
        let kept = kept?;
        let before = self.state.lock().unwrap().ended.clone().or_else(|| kept.as_ref().map(|(a, _)| a.user.clone()));
        if let Some((a, backend)) = kept {
            let mut c = self.new_cloud()?;
            if c.restore(&a).is_ok() {
                found = Some((c, Some(backend)));
            }
        }
        let other = found.is_none() && password.as_ref().is_some_and(|p| !p.is_of(before.as_deref()));
        let password = password.filter(|_| !other);
        let (mut keeps, mut why) = (password.is_some(), other.then(|| OTHER.to_string()));
        if let (None, Some(p)) = (&found, password) {
            let mut c = self.new_cloud()?;
            match c.login(&p.user, &p.password).await {
                Ok(_) => {
                    let (store, k) = (self.store.clone(), c.to_stored(None));
                    let saved = tokio::task::spawn_blocking(move || k.map(|k| store.save(&k))).await.ok().flatten();
                    found = Some((c, saved.and_then(Result::ok)));
                }
                // Not tried a second time: a wrong password sent again and again locks an account.
                Err(CloudError::SignInRefused) => {
                    let store = self.store.clone();
                    let _ = tokio::task::spawn_blocking(move || store.clear_password()).await;
                    keeps = false;
                    why = Some(REFUSED.to_string());
                }
                // The service did not answer: tried again in a few minutes.
                Err(_) => {}
            }
        }
        let mut s = self.state.lock().unwrap();
        s.looked = true;
        s.keeps = keeps;
        s.tried = Some(std::time::Instant::now());
        if why.is_some() {
            s.why = why;
        }
        if let Some((c, b)) = found {
            s.cloud = Some(c);
            s.kept_in = b;
            s.why = None;
            s.ended = None;
        }
        Ok(s.cloud.clone().filter(Cloud::is_signed_in))
    }

    /// `{ signed_in, user, expires_ms, kept_in, keep }`, and `why` when a kept sign-in was refused.
    /// `keep`: the program signs in again by itself when the token has run out. Never the token or
    /// the password.
    pub async fn status(&self) -> AreaResult {
        let c = self.cloud().await?;
        let s = self.state.lock().unwrap();
        Ok(match c {
            Some(c) => json!({
                "signed_in": true,
                "user": c.user(),
                "expires_ms": c.expires_at() * 1000,
                "kept_in": s.kept_in,
                "keep": s.keeps,
            }),
            None => match &s.why {
                Some(why) => json!({ "signed_in": false, "why": why }),
                None => json!({ "signed_in": false }),
            },
        })
    }

    /// Sign in. Signing in with another name switches the account. With `keep` the password is
    /// kept on this computer, so that the person is not asked again when the token has run out;
    /// without it a password kept earlier is taken away.
    pub async fn login(&self, user: &str, password: &str, keep: bool) -> AreaResult {
        let user = user.trim();
        if user.is_empty() || password.is_empty() {
            return Err(AreaError::bad_request("The email and the password are both needed."));
        }
        let mut c = self.new_cloud()?;
        c.login(user, password).await?;
        let (store, kept) = (self.store.clone(), c.to_stored(None));
        let (user, password) = (user.to_string(), password.to_string());
        let (saved, keeps) = tokio::task::spawn_blocking(move || {
            let saved = kept.map(|k| store.save(&k));
            let keeps = if keep {
                store.save_password(&user, &password).is_ok()
            } else {
                let _ = store.clear_password();
                false
            };
            (saved, keeps)
        })
        .await
        .map_err(|e| AreaError::internal(e.to_string()))?;
        // Signed in all the same when it cannot be kept: it then lasts until the program closes.
        let kept_in = saved.and_then(Result::ok);
        {
            let mut s = self.state.lock().unwrap();
            s.cloud = Some(c);
            s.kept_in = kept_in;
            s.looked = true;
            s.keeps = keeps;
            s.why = None;
            s.ended = None;
        }
        self.status().await
    }

    /// Sign out: the token and a kept password are forgotten here and in the store.
    pub async fn logout(&self) -> AreaResult {
        let store = self.store.clone();
        tokio::task::spawn_blocking(move || store.clear())
            .await
            .map_err(|e| AreaError::internal(e.to_string()))??;
        let mut s = self.state.lock().unwrap();
        s.cloud = None;
        s.kept_in = None;
        s.looked = true;
        s.keeps = false;
        s.why = None;
        s.ended = None;
        Ok(json!({ "signed_in": false }))
    }

    /// Take over the sign-in a person just made in the window, so that everything that goes through the
    /// account uses that one and not an earlier one. `None`: signed out there.
    pub fn adopt(&self, cloud: Option<Cloud>, keeps: bool) {
        let token = |c: &Option<Cloud>| c.as_ref().and_then(|c| c.to_stored(None)).map(|k| k.token);
        let mut s = self.state.lock().unwrap();
        if token(&s.cloud) != token(&cloud) || cloud.is_none() {
            s.cloud = cloud;
            s.kept_in = None;
            s.renewed = None;
        }
        s.looked = true;
        s.keeps = keeps;
        s.tried = None;
        s.why = None;
        s.ended = None;
    }

    /// The account that is signed in now, if one is.
    pub async fn current(&self) -> AreaResult<Option<Cloud>> {
        self.cloud().await
    }

    /// Control4 refuses the token although its day is not over. It is dropped here and in the store, and
    /// with a kept password of the same account the program signs in once more by itself. False: a person has to
    /// ([`Account::ended`] says why).
    pub async fn renew(&self) -> AreaResult<bool> {
        let old = {
            let mut s = self.state.lock().unwrap();
            // Renewed a moment ago and refused again: another try would not help.
            if s.renewed.is_some_and(|t| t.elapsed() < AGAIN) {
                s.cloud = None;
                s.looked = true;
                s.keeps = false;
                return Ok(false);
            }
            s.renewed = Some(std::time::Instant::now());
            (s.looked, s.keeps, s.tried) = (false, false, None);
            s.ended = s.cloud.as_ref().and_then(|c| c.user().map(str::to_string));
            s.cloud.take()
        };
        if let Some(mut k) = old.and_then(|c| c.to_stored(None)) {
            k.expires_at = 1;
            let store = self.store.clone();
            let _ = tokio::task::spawn_blocking(move || store.save(&k)).await;
        }
        Ok(self.cloud().await?.is_some())
    }

    /// Why a person has to sign in again.
    pub fn ended(&self) -> AreaError {
        AreaError::new(401, "not_signed_in", self.state.lock().unwrap().why.clone().unwrap_or_else(|| ENDED.to_string()))
    }

    /// The controllers named in the account's own replies: `[{ id, name }]`. The replies are not
    /// documented, so this looks for controller ids by their form; a controller that is not found
    /// can still be opened by typing its id.
    pub async fn systems(&self) -> AreaResult<Vec<Value>> {
        match self.systems_now().await {
            Err(CloudError::Http { status: 401, .. }) if self.renew().await? => Ok(self.systems_now().await?),
            Err(CloudError::Http { status: 401, .. }) => Err(self.ended()),
            r => Ok(r?),
        }
    }

    async fn systems_now(&self) -> Result<Vec<Value>, CloudError> {
        let c = self.cloud().await.ok().flatten().ok_or(CloudError::NotSignedIn)?;
        let mut out: Vec<Value> = Vec::new();
        let mut failed = None;
        for reply in [c.account().await, c.customers().await] {
            match reply {
                Ok(v) => {
                    for id in controller_ids_in(&v) {
                        if !out.iter().any(|o| o["id"] == id) {
                            out.push(json!({ "id": id, "name": name_near(&v, &id) }));
                        }
                    }
                }
                Err(e) => failed = Some(e),
            }
        }
        match failed {
            Some(e) if out.is_empty() => Err(e),
            _ => Ok(out),
        }
    }

    /// The way to one controller of the signed-in account. Nothing is sent yet.
    pub(crate) async fn remote(&self, common_name: &str) -> AreaResult<Remote> {
        c4_core::cloud::check_common_name(common_name)?;
        let c = self.cloud().await?.ok_or(CloudError::NotSignedIn)?;
        Ok(Remote::new(
            c,
            common_name,
            self.relay.clone().unwrap_or_else(RelayConfig::from_config),
        ))
    }
}

/// The `name` that stands in the same object as this id, or in the nearest one around it.
fn name_near(v: &Value, id: &str) -> Option<String> {
    fn walk(v: &Value, id: &str, name: Option<&str>) -> Option<Option<String>> {
        match v {
            Value::String(s) if s == id => Some(name.map(str::to_string)),
            Value::Array(a) => a.iter().find_map(|x| walk(x, id, name)),
            Value::Object(m) => {
                let own = ["name", "displayName", "systemName"]
                    .iter()
                    .find_map(|k| m.get(*k)?.as_str())
                    .filter(|n| *n != id);
                m.values().find_map(|x| walk(x, id, own.or(name)))
            }
            _ => None,
        }
    }
    walk(v, id, None).flatten()
}

#[cfg(test)]
mod tests {
    use super::*;
    use c4_core::cloud::StoredAccount;
    use c4_core::http::{Reply, Request};
    use std::future::Future;
    use std::path::PathBuf;
    use std::pin::Pin;

    /// A made-up account service: it notes what it was asked and answers from a list. Asked for more
    /// than it has, it fails the test.
    struct Service {
        asked: Mutex<Vec<String>>,
        replies: Mutex<Vec<(u16, String)>>,
    }
    impl Service {
        fn with(replies: &[(u16, &str)]) -> Arc<Service> {
            Arc::new(Service {
                asked: Mutex::new(Vec::new()),
                replies: Mutex::new(replies.iter().rev().map(|(s, b)| (*s, b.to_string())).collect()),
            })
        }
        fn asked(&self) -> usize {
            self.asked.lock().unwrap().len()
        }
    }
    impl Transport for Service {
        fn send<'a>(
            &'a self,
            _host: &'a str,
            request: Request,
        ) -> Pin<Box<dyn Future<Output = c4_core::Result<Reply>> + Send + 'a>> {
            Box::pin(async move {
                self.asked.lock().unwrap().push(format!("{} {}", request.method, request.path));
                let (status, body) = self.replies.lock().unwrap().pop().expect("nobody should have asked the service again");
                Ok(Reply {
                    status,
                    reason: String::new(),
                    headers: Vec::new(),
                    body: body.into_bytes(),
                })
            })
        }
    }

    /// A stand-in Control4 licensing service: it answers "no license yet" and then signs the CSR it
    /// is sent, so the enrolled certificate matches the key the program just made.
    struct Licensing;
    impl Transport for Licensing {
        fn send<'a>(&'a self, _host: &'a str, request: Request) -> Pin<Box<dyn Future<Output = c4_core::Result<Reply>> + Send + 'a>> {
            use openssl::{ec::{EcGroup, EcKey}, hash::MessageDigest, nid::Nid, pkey::PKey, x509::{X509Req, X509}};
            Box::pin(async move {
                let body = String::from_utf8(request.body.clone().unwrap()).unwrap();
                let pick = |t: &str| body.split(&format!("<{t}>")).nth(1).and_then(|s| s.split(&format!("</{t}>")).next()).unwrap().trim().to_string();
                let out = if body.contains("<IsComposerProLicenseActive ") {
                    "<IsComposerProLicenseActiveResult>false</IsComposerProLicenseActiveResult>".to_string()
                } else {
                    let req = X509Req::from_pem(pick("certificateRequest").as_bytes()).unwrap();
                    let ca = PKey::from_ec_key(EcKey::generate(&EcGroup::from_curve_name(Nid::SECP384R1).unwrap()).unwrap()).unwrap();
                    let mut c = X509::builder().unwrap();
                    c.set_subject_name(req.subject_name()).unwrap();
                    c.set_issuer_name(req.subject_name()).unwrap();
                    c.set_pubkey(&req.public_key().unwrap()).unwrap();
                    c.set_not_before(&openssl::asn1::Asn1Time::days_from_now(0).unwrap()).unwrap();
                    c.set_not_after(&openssl::asn1::Asn1Time::days_from_now(1000).unwrap()).unwrap();
                    c.sign(&ca, MessageDigest::sha256()).unwrap();
                    format!("<ActivateComposerProResult>{}</ActivateComposerProResult>", String::from_utf8(c.build().to_pem().unwrap()).unwrap())
                };
                Ok(Reply { status: 200, reason: String::new(), headers: vec![], body: out.into_bytes() })
            })
        }
    }

    #[tokio::test]
    async fn it_fetches_and_keeps_the_dealer_certificate_with_the_kept_sign_in() {
        let dir = folder("dealer-cert");
        TokenStore::file_only(&dir).save_password(USER, "kept password").unwrap();
        let a = Account::with(TokenStore::file_only(&dir), Some(Arc::new(Licensing)), None);
        let (cert, key) = a.dealer_cert(&dir).await.expect("a certificate is fetched and kept");
        assert!(cert.exists() && key.exists(), "both files are written");
        assert!(c4_core::cloud::enroll::usable(&cert, &key), "the kept pair is a good one");
        assert_eq!(c4_core::cloud::enroll::stored_pair(&dir), Some((cert, key.clone())), "and is found without choosing files");
        assert!(!std::fs::read_to_string(&key).unwrap().contains("kept password"), "the password is never written into the key file");
    }

    /// Nothing listens there: a port of this computer that was open a moment ago and is closed again.
    struct Dead;
    impl Transport for Dead {
        fn send<'a>(&'a self, _host: &'a str, _request: Request) -> Pin<Box<dyn Future<Output = c4_core::Result<Reply>> + Send + 'a>> {
            Box::pin(async move {
                let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
                tokio::net::TcpStream::connect(("127.0.0.1", port)).await?;
                panic!("a closed port took the connection")
            })
        }
    }

    /// Control4's account and licensing services cannot be reached: the quiet kind, not a fault. A wrong answer is one.
    #[tokio::test]
    async fn a_service_that_cannot_be_reached_is_no_fault() {
        let dir = folder("dead");
        TokenStore::file_only(&dir).save_password(USER, "kept password").unwrap();
        let a = Account::with(TokenStore::file_only(&dir), Some(Arc::new(Dead)), None);
        let e = a.dealer_cert(&dir).await.unwrap_err();
        assert_eq!((e.status, e.code.as_str(), e.only_reach()), (503, "no_reach", true), "{e:?}");
        assert!(c4_core::cloud::enroll::stored_pair(&dir).is_none(), "and nothing is written");
        let e = a.login(USER, "a password", false).await.unwrap_err();
        assert_eq!((e.status, e.code.as_str(), e.only_reach()), (503, "no_reach", true), "{e:?}");
        let odd = AreaError::from(CloudError::BadReply("no token".into()));
        assert_eq!((odd.code.as_str(), odd.only_reach()), ("account_service", false));
        let odd = refusal(c4_core::cloud::enroll::Refusal::Other(c4_core::Error::Invalid("no result".into())));
        assert_eq!((odd.code.as_str(), odd.only_reach()), ("licensing_service", false));
    }

    #[tokio::test]
    async fn without_a_kept_sign_in_it_asks_rather_than_fetching() {
        let dir = folder("no-kept");
        let a = Account::with(TokenStore::file_only(&dir), Some(Arc::new(Licensing)), None);
        let e = a.dealer_cert(&dir).await.unwrap_err();
        assert_eq!((e.status, e.code.as_str()), (401, "no_kept_sign_in"));
        assert!(c4_core::cloud::enroll::stored_pair(&dir).is_none(), "and nothing is written");
    }

    const SIGNED_IN: (u16, &str) = (200, r#"{"token":"A-NEW-TOKEN","validSeconds":86400}"#);
    const USER: &str = "dealer@example.invalid";

    fn folder(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("c4ctx-account-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }
    fn account(dir: &PathBuf, service: &Arc<Service>) -> Account {
        Account::with(TokenStore::file_only(dir), Some(service.clone()), None)
    }
    /// What the store holds a day later: the token has run out.
    fn a_day_later(dir: &PathBuf) {
        let old = StoredAccount { user: USER.into(), token: "OLD".into(), expires_at: 1, name: None };
        TokenStore::file_only(dir).save(&old).unwrap();
    }

    #[tokio::test]
    async fn it_signs_in_again_by_itself_when_the_token_has_run_out() {
        let dir = folder("again");
        let first = Service::with(&[SIGNED_IN]);
        let s = account(&dir, &first).login(USER, "made-up password", true).await.unwrap();
        assert_eq!((s["signed_in"].clone(), s["keep"].clone()), (json!(true), json!(true)));
        a_day_later(&dir);
        // The program is started again: one quiet sign-in, and the new token is kept.
        let next = Service::with(&[SIGNED_IN]);
        let a = account(&dir, &next);
        let s = a.status().await.unwrap();
        assert_eq!((s["signed_in"].clone(), s["user"].clone(), s["keep"].clone()), (json!(true), json!(USER), json!(true)));
        assert_eq!(*next.asked.lock().unwrap(), ["POST /authentication/v2/rest/user"]);
        assert_eq!(TokenStore::file_only(&dir).load().unwrap().unwrap().0.token, "A-NEW-TOKEN");
        // And nothing more is asked while that token lasts.
        assert_eq!(a.status().await.unwrap()["signed_in"], true);
        assert_eq!(next.asked(), 1);
        // Neither the password nor the token is in an answer.
        assert!(!s.to_string().contains("made-up") && !s.to_string().contains("A-NEW-TOKEN"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    const CUSTOMERS: (u16, &str) = (200, r#"{"customers":[{"name":"Example House","controllers":[{"commonName":"control4_core5_000FFF000001"}]}]}"#);

    #[tokio::test]
    async fn a_sign_in_that_control4_ended_is_replaced_once_with_the_kept_password() {
        let dir = folder("ended");
        let no = (401, "{}");
        let service = Service::with(&[SIGNED_IN, no, no, SIGNED_IN, (200, "{}"), CUSTOMERS, no, no]);
        let a = account(&dir, &service);
        a.login(USER, "made-up password", true).await.unwrap();
        assert_eq!(a.systems().await.unwrap(), [json!({ "id": "control4_core5_000FFF000001", "name": "Example House" })]);
        // Refused again right after: no third sign-in, a person has to do it.
        let e = a.systems().await.unwrap_err();
        assert_eq!((e.status, e.code.as_str(), e.message.as_str()), (401, "not_signed_in", ENDED));
        assert_eq!(service.asked(), 8);
        assert!(a.current().await.unwrap().is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The password that is kept can be somebody else's: the program never goes on as them.
    #[tokio::test]
    async fn an_ended_sign_in_never_goes_on_as_somebody_else() {
        let dir = folder("somebody");
        let store = TokenStore::file_only(&dir);
        store.save_password("other@example.invalid", "made-up password").unwrap();
        // Two answers for the list. A sign-in would be a third question, and the stand-in has no answer to it.
        let service = Service::with(&[SIGNED_IN, (401, "{}"), (401, "{}")]);
        let a = account(&dir, &service);
        let mut c = Cloud::with_transport("test", service.clone());
        c.login(USER, "made-up").await.unwrap();
        a.adopt(Some(c), true);
        let e = a.systems().await.unwrap_err();
        assert_eq!((e.status, e.message.as_str()), (401, OTHER));
        assert_eq!(a.status().await.unwrap(), json!({ "signed_in": false, "why": OTHER }));
        assert_eq!(service.asked(), 3);
        assert_eq!(store.load_password().unwrap().user, "other@example.invalid", "it stays where it is");
        // The same after a start, when the day of the token is over.
        a_day_later(&dir);
        let nobody = Service::with(&[]);
        assert_eq!(account(&dir, &nobody).status().await.unwrap(), json!({ "signed_in": false, "why": OTHER }));
        assert_eq!(nobody.asked(), 0);
        // Upper and lower case make no other account.
        store.save_password("Dealer@Example.invalid", "made-up password").unwrap();
        assert_eq!(account(&dir, &Service::with(&[SIGNED_IN])).status().await.unwrap()["signed_in"], true);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn the_sign_in_of_the_window_takes_the_place_of_an_earlier_one() {
        let dir = folder("adopt");
        // Looked before anybody signed in: nobody.
        let service = Service::with(&[(200, r#"{"token":"SECOND","validSeconds":86400}"#), (200, "{}"), CUSTOMERS]);
        let a = account(&dir, &service);
        assert_eq!(a.status().await.unwrap()["signed_in"], false);
        let mut c = Cloud::with_transport("test", service.clone());
        c.login("other@example.invalid", "made-up").await.unwrap();
        a.adopt(Some(c), false);
        assert_eq!(a.status().await.unwrap()["user"], "other@example.invalid");
        assert_eq!(a.systems().await.unwrap().len(), 1);
        a.adopt(None, false);
        assert_eq!(a.status().await.unwrap()["signed_in"], false);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn a_kept_password_that_is_refused_is_taken_away_and_not_tried_twice() {
        let dir = folder("refused");
        a_day_later(&dir);
        TokenStore::file_only(&dir).save_password(USER, "changed since").unwrap();
        let service = Service::with(&[(401, "{}")]);
        let a = account(&dir, &service);
        assert_eq!(a.status().await.unwrap(), json!({ "signed_in": false, "why": REFUSED }));
        assert!(TokenStore::file_only(&dir).load_password().is_none());
        // Asked once. A second look does not ask the service again (it would fail the test).
        assert_eq!(a.status().await.unwrap()["signed_in"], false);
        assert_eq!(account(&dir, &service).status().await.unwrap(), json!({ "signed_in": false }));
        assert_eq!(service.asked(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn without_the_yes_no_password_is_kept() {
        let dir = folder("no-keep");
        // One that was kept before goes away when the person switches it off.
        TokenStore::file_only(&dir).save_password(USER, "earlier").unwrap();
        let s = account(&dir, &Service::with(&[SIGNED_IN])).login(USER, "made-up password", false).await.unwrap();
        assert_eq!((s["signed_in"].clone(), s["keep"].clone()), (json!(true), json!(false)));
        assert!(TokenStore::file_only(&dir).load_password().is_none());
        a_day_later(&dir);
        let nobody = Service::with(&[]);
        assert_eq!(account(&dir, &nobody).status().await.unwrap(), json!({ "signed_in": false }));
        assert_eq!(nobody.asked(), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn a_service_that_does_not_answer_is_not_asked_over_and_over() {
        let dir = folder("down");
        a_day_later(&dir);
        TokenStore::file_only(&dir).save_password(USER, "made-up password").unwrap();
        let service = Service::with(&[(503, "")]);
        let a = account(&dir, &service);
        assert_eq!(a.status().await.unwrap(), json!({ "signed_in": false }));
        assert_eq!(a.status().await.unwrap(), json!({ "signed_in": false }));
        assert_eq!(service.asked(), 1);
        // The password stays for the next try.
        assert!(TokenStore::file_only(&dir).load_password().is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn signing_out_forgets_the_password_too() {
        let dir = folder("out");
        let a = account(&dir, &Service::with(&[SIGNED_IN]));
        a.login(USER, "made-up password", true).await.unwrap();
        assert!(TokenStore::file_only(&dir).load_password().is_some());
        assert_eq!(a.logout().await.unwrap(), json!({ "signed_in": false }));
        let store = TokenStore::file_only(&dir);
        assert!(store.load_password().is_none() && store.load().unwrap().is_none());
        assert_eq!(a.status().await.unwrap(), json!({ "signed_in": false }));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_nearest_name_goes_with_an_id() {
        let v = json!({ "name": "Dealer", "customers": [
            { "name": "Example House", "controllers": [{ "commonName": "control4_ea1_000FFF000001" }] },
            { "controllers": ["control4_ea1_000FFF000002"] } ] });
        assert_eq!(
            name_near(&v, "control4_ea1_000FFF000001").as_deref(),
            Some("Example House")
        );
        assert_eq!(name_near(&v, "control4_ea1_000FFF000002").as_deref(), Some("Dealer"));
        assert_eq!(name_near(&v, "nothing"), None);
    }
}
