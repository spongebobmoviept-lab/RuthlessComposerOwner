//! Update Manager: what the controller's own update service says about the system. Reads only.
//!
//! Composer's Update Manager talks to the agent item 100116 with device commands and gets every answer as a notice
//! (`OnDataToUI` of that item) whose `<status>` says what it is. Read out of Composer's own program, nothing guessed:
//!
//! | `status` | what is in it |
//! |---|---|
//! | `agent_state` | `state`: 1 idle, 2 updating, 3 update pending |
//! | `device_status` | one device: `deviceid`, `devicestate`, `version`, `devicetype`, `address`, `online` (1 or 0), `failedinfo` |
//! | `info_message` | `message`: a line for the Details box |
//! | `update_info` | for every `device_type`: `name`, `target_version`, `packages`, `payload_size`, `count` |
//!
//! The questions are `GET_AGENT_STATE`, `GET_UPDATE_INFO` and `GET_DEVICES_STATUS`, without parameters.
//!
//! A virtual controller (the PC version, and so every test controller) has the item but no service behind it: it
//! takes the questions and never answers. Tried on a sealed 4.3.0 on 2026-12-23. So the answers themselves were
//! never seen here: the reader below follows Composer's reader field by field, and the page says when nothing came.
//!
//! | `retrieve_progress` | for every `device_type`: `name`, `bytes_retrieved` |
//! | `device_progress` | `deviceid`, `state` (downloading or upgrading), `package` |
//! | `downloaded_packages`, `updated_packages` | `total` with `downloaded` or `updated` |
//! | `updating_director` | the controller itself is next: the connection goes away |
//!
//! **Starting one** is `START_UPDATE` (`URL` of Control4's list, `VERSION`, `EMAIL`) and then `GET_UPDATE_INFO`; calling it
//! off is `CANCEL_PENDING_UPDATE`. the owner wanted it here, behind a safety step (Dec 25). **Nobody saw it work from this
//! program**: a real controller was never updated with it.
//!
//! **Devices that are behind.** A touch screen can still run an older version than its controller, and Control4's list
//! only names what is newer than the controller. Composer Pro then runs the update with the controller's OWN version,
//! and the controller's Update Manager brings every device that is behind up to it. It is the same `START_UPDATE`, so
//! it is sent here in the same way and behind the same safety step. **What a real controller answers to it was never
//! seen from this program.**
//!
//! **OS 4 and later stay out.** Control4 decides for each house whether it may go there, and Composer asks Control4 before
//! it lets anybody press Update. How it asks is not known here, so this program does not start such an update at all:
//! going around the question would be going around Control4's permission.

use crate::util::Names;
use c4_ctx::c4_core::cloud::{Https, Transport};
use c4_ctx::c4_core::{cmd_param, decode, device_command, http, redact, Element, Param};
use c4_ctx::{json, AreaError, AreaResult, Args, Ctx, Value};
use std::collections::BTreeMap;
use std::time::Duration;

/// The Update Manager is always this item.
pub const AGENT: i64 = 100116;
/// What Composer asks when its Update Manager opens.
const QUESTIONS: &[&str] = &["GET_AGENT_STATE", "GET_UPDATE_INFO", "GET_DEVICES_STATUS"];

#[derive(Default, Debug, PartialEq)]
struct Device {
    state: String,
    version: String,
    kind: String,
    address: String,
    online: Option<bool>,
    failed: String,
    /// What it does now: "downloading" or "upgrading", and which package.
    doing: String,
}

/// Everything the update service said while we listened.
#[derive(Default, Debug)]
pub struct Heard {
    notices: usize,
    state: Option<i64>,
    devices: BTreeMap<i64, Device>,
    messages: Vec<String>,
    /// Kind of device, target version, packages, bytes, how many devices.
    targets: Vec<(String, String, i64, i64, i64)>,
    other: Vec<String>,
    /// Kind of device and bytes the controller has fetched for it.
    fetched: BTreeMap<String, i64>,
    /// Packages: fetched of all, installed of all.
    downloaded: Option<(i64, i64)>,
    updated: Option<(i64, i64)>,
    /// The controller itself is being updated: it goes away in a moment.
    itself: bool,
    /// Whether every device can go to the version that was asked about, and what stands in the way.
    judged: Option<(bool, Vec<String>)>,
}

fn first<'a>(e: &'a Element, name: &str) -> Option<&'a str> {
    e.descendants().into_iter().find(|x| x.name == name).map(|x| x.text.trim()).filter(|t| !t.is_empty())
}

impl Heard {
    /// One notice of the update service: the content of its `data`.
    pub fn take(&mut self, data: &Element) {
        let Some(kind) = first(data, "status") else { return };
        self.notices += 1;
        match kind {
            "agent_state" => self.state = first(data, "state").and_then(|s| s.parse().ok()).or(self.state),
            "device_status" => {
                let Some(id) = first(data, "deviceid").and_then(|s| s.parse().ok()) else { return };
                let d = self.devices.entry(id).or_default();
                for (field, name) in [(&mut d.state, "devicestate"), (&mut d.version, "version"), (&mut d.kind, "devicetype"), (&mut d.address, "address"), (&mut d.failed, "failedinfo")] {
                    if let Some(v) = first(data, name) {
                        *field = v.to_string();
                    }
                }
                if let Some(on) = first(data, "online") {
                    d.online = Some(on == "1");
                }
            }
            "info_message" => self.messages.extend(first(data, "message").map(redact::text)),
            "update_info" => {
                for t in data.iter("device_type") {
                    let n = |k: &str| first(t, k).and_then(|v| v.parse().ok()).unwrap_or(0);
                    self.targets.push((first(t, "name").unwrap_or("").to_string(), first(t, "target_version").unwrap_or("").to_string(), n("packages"), n("payload_size"), n("count")));
                }
            }
            "device_progress" => {
                let Some(id) = first(data, "deviceid").and_then(|s| s.parse().ok()) else { return };
                self.devices.entry(id).or_default().doing = [first(data, "state"), first(data, "package")].into_iter().flatten().collect::<Vec<_>>().join(" ");
            }
            "retrieve_progress" => {
                for t in data.iter("device_type") {
                    if let (Some(k), Some(n)) = (first(t, "name"), first(t, "bytes_retrieved").and_then(|v| v.parse().ok())) {
                        self.fetched.insert(k.to_string(), n);
                    }
                }
            }
            "downloaded_packages" | "updated_packages" => {
                let n = |k: &str| first(data, k).and_then(|v| v.parse::<i64>().ok());
                let (at, done) = if kind == "updated_packages" { (&mut self.updated, n("updated")) } else { (&mut self.downloaded, n("downloaded")) };
                if let (Some(d), Some(t)) = (done, n("total")) { *at = Some((d, t)) }
            }
            "updating_director" => self.itself = true,
            "update_evaluation_result" => {
                let Some(all) = first(data, "overall_result").map(|r| r.trim().eq_ignore_ascii_case("true")) else { return };
                let bad = data.iter("test").filter(|t| first(t, "result").is_some_and(|r| !r.trim().eq_ignore_ascii_case("true")));
                self.judged = Some((all, bad.map(|t| [first(t, "title"), first(t, "message")].into_iter().flatten().collect::<Vec<_>>().join(": ")).collect()));
            }
            other => {
                if !self.other.iter().any(|o| o == other) {
                    self.other.push(other.to_string());
                }
            }
        }
    }

    /// The devices that run an older version than the controller (`now`), with their names. One that is offline cannot be
    /// updated, and one that is newer or whose version is no such number is not behind.
    fn behind(&self, now: &str, who: impl Fn(i64) -> String) -> Vec<Value> {
        let Some(now) = number(now) else { return vec![] };
        self.devices.iter().filter(|(_, d)| d.online != Some(false) && number(&d.version).is_some_and(|v| v < now)).map(|(id, d)| json!({ "id": id, "name": who(*id), "version": d.version })).collect()
    }

    /// The answer of the op. `who`: name and room of an item.
    fn json(&self, who: impl Fn(i64) -> (String, String)) -> Value {
        let (state, said) = match self.state {
            Some(1) => ("idle", "Idle: no update is running"),
            Some(2) => ("updating", "Updating now. Do not take the power from any device"),
            Some(3) => ("pending", "An update is waiting to start"),
            _ => ("unknown", "Not known"),
        };
        let devices: Vec<Value> = self
            .devices
            .iter()
            .map(|(id, d)| {
                let target = self.targets.iter().find(|t| t.0 == d.kind).map(|t| t.1.clone()).unwrap_or_default();
                let (name, room) = who(*id);
                json!({
                    "id": id, "name": name, "room": room, "address": d.address, "version": d.version, "target_version": target,
                    "status": if d.doing.is_empty() { d.state.clone() } else { d.doing.clone() }, "online": d.online, "problem": d.failed, "kind": d.kind,
                })
            })
            .collect();
        let targets: Vec<Value> = self.targets.iter().map(|(kind, version, packages, bytes, count)| json!({ "kind": kind, "target_version": version, "packages": packages, "bytes": bytes, "fetched": self.fetched.get(kind), "devices": count })).collect();
        json!({
            "answered": self.notices > 0, "notices": self.notices, "state": state, "state_text": said,
            "offline": devices.iter().filter(|d| d["online"] == false).count(),
            "devices": devices, "targets": targets, "messages": self.messages, "other_notices": self.other,
            "downloaded": self.downloaded.map(|(n, of)| json!({ "packages": n, "of": of })), "updated": self.updated.map(|(n, of)| json!({ "packages": n, "of": of })), "updating_controller": self.itself,
        })
    }
}

/// Is this the PC version of the controller software? It calls itself "Windows" (`GetDirectorInfo`, seen on every
/// sealed controller); a real controller says its model.
pub fn is_virtual(director_name: &str, common_name: &str) -> bool {
    director_name.trim().eq_ignore_ascii_case("windows") || common_name.trim().to_lowercase().starts_with("windows_")
}

/// Send commands to the Update Manager and hear what it says. `enough`: once this is so, half a second without news is
/// the end. The number of commands the Director took, and what was heard.
async fn say(ctx: &Ctx, commands: Vec<String>, seconds: u64, enough: impl Fn(&Heard) -> bool) -> AreaResult<(usize, Heard)> {
    let d = ctx.director().await?;
    let mut rx = ctx.events();
    let mut asked = 0;
    for c in commands {
        let params = [Param::number("iddevice", AGENT), Param::raw("data", c)];
        if d.call("SendToDevice", &params).await.is_ok_and(|r| r.fault().is_none()) {
            asked += 1;
        }
    }
    let mut heard = Heard::default();
    let end = tokio::time::Instant::now() + Duration::from_secs(seconds);
    let mut quiet = end;
    loop {
        match tokio::time::timeout_at(quiet.min(end), rx.recv()).await {
            Err(_) | Ok(Err(tokio::sync::broadcast::error::RecvError::Closed)) => break,
            Ok(Err(tokio::sync::broadcast::error::RecvError::Lagged(_))) => {}
            Ok(Ok(ev)) => {
                if ev.name == "OnDataToUI" && ev.device_id() == Some(AGENT) {
                    if let Some(data) = ev.param("data") {
                        heard.take(data);
                        if enough(&heard) {
                            quiet = tokio::time::Instant::now() + Duration::from_millis(500);
                        }
                    }
                }
            }
        }
    }
    Ok((asked, heard))
}

/// Ask the Update Manager for its devices. How many it named, and the ones that are behind the controller (`now`).
async fn lagging(ctx: &Ctx, now: &str, seconds: u64) -> AreaResult<(usize, Vec<Value>)> {
    let (_, h) = say(ctx, vec![device_command("GET_DEVICES_STATUS", "", "", "-1")], seconds, |h| !h.devices.is_empty()).await?;
    let items = ctx.items().await?;
    let names = Names::new(&items);
    Ok((h.devices.len(), h.behind(now, |id| names.name(id))))
}
const NO_DEVICE: &str = "The Update Manager of this controller named no device, so it is not known whether one is behind.";

/// `update_state`: the version the controller runs, and what its update service says: its state, every device with
/// its version and status, and its messages. Listens for the answers for a few seconds.
pub async fn state(ctx: &Ctx, args: &Args) -> AreaResult {
    let seconds = args.i64_or("seconds", 3)?.clamp(1, 20) as u64;
    let d = ctx.director().await?;
    let versions = decode::versions(&d.version_info().await?.check()?.root);
    let current = versions.iter().find(|v| v.name.eq_ignore_ascii_case("Director")).or_else(|| versions.first()).map(|v| v.version.clone()).unwrap_or_default();
    let info = decode::director_info(&d.director_info().await?.check()?.root);
    let common = d.common_name().await.ok().map(|r| crate::util::scalar(&r.root)).unwrap_or_default();
    let items = ctx.items().await?;
    let names = Names::new(&items);
    let in_project = items.by_id(AGENT).is_some();

    // Listen first, then ask: the answers are notices, not replies.
    let (asked, heard) = say(ctx, QUESTIONS.iter().map(|q| device_command(q, "", "", "-1")).collect(), seconds, |h| h.state.is_some()).await?;
    let mut out = heard.json(|id| (names.name(id), names.room(id)));
    let pc = is_virtual(&info.name, &common);
    out["current_version"] = json!(current);
    out["virtual"] = json!(pc);
    out["seconds"] = json!(seconds);
    out["note"] = json!(if heard.notices > 0 {
        ""
    } else if pc {
        "This is a virtual controller: the controller software running on a PC. It has no update service, so it cannot be updated."
    } else if !in_project || asked == 0 {
        "This controller has no Update Manager that could be asked."
    } else {
        "The Update Manager of this controller did not answer. Press Refresh; if it stays silent, the controller's update service is not running."
    });
    out["start_here"] = json!(heard.notices > 0 && !pc);
    Ok(out)
}

// ------------------------------------------------------------------ the versions there are, and starting one

const HOST: &str = "services.control4.com";
/// Control4's list for controllers up to OS 3, and for OS 4 and later. The first is what an update is started with.
const LISTS: [&str; 2] = ["/Updates2x/v2_0/Updates.asmx", "/Updates2x-experience/v2_0/Updates.asmx"];
/// The first OS that Control4 allows house by house.
const ASKS: u64 = 4;

/// "3.4.3.741643-res" as numbers. A build for Composer itself ("+Composer") is no version of a controller.
fn number(v: &str) -> Option<[u64; 4]> {
    let mut n = v.trim().strip_suffix("-res").unwrap_or(v.trim()).split('.').map(|p| p.parse().ok());
    let out = [n.next()??, n.next()??, n.next()??, n.next()??];
    n.next().is_none().then_some(out)
}
/// The versions in an answer of the list that are newer than `now`, the newest first.
pub fn newer(answer: &str, now: &str) -> Option<Vec<String>> {
    let (root, now) = (Element::parse(answer.trim_start_matches('\u{feff}')).ok()?, number(now)?);
    root.descendants().into_iter().find(|e| e.name.ends_with("GetVersionsResult"))?;
    let mut v: Vec<([u64; 4], String)> = root.descendants().into_iter().filter(|e| e.name == "string").filter_map(|e| Some((number(&e.text)?, e.text.trim().to_string()))).filter(|(n, _)| *n > now).collect();
    v.sort();
    v.dedup();
    Some(v.into_iter().rev().map(|(_, t)| t).collect())
}
/// How long Control4's answer is kept: new versions come a few times a year, and a page that shows "there is a newer one"
/// is read again after every change in the house.
const LIST_GOOD: Duration = Duration::from_secs(3600);
/// What Control4 offers, asked at most once an hour for one version. `fresh`: somebody pressed a button, ask now. A failure
/// is not kept here: a page does not ask again by itself for a while (`AreaError::only_reach`), a person or an AI may.
async fn offered(ctx: &Ctx, now: &str, fresh: bool, way: &dyn Transport) -> AreaResult<Vec<String>> {
    let key = format!("tools:versions_offered:{now}");
    if fresh { ctx.invalidate(&key) }
    Ok(ctx.cached(&key, LIST_GOOD, || asked(way, now)).await?.to_vec())
}
/// Ask Control4 which versions there are. It hears the version and nothing about the house, the dealer or the controller.
async fn asked(way: &dyn Transport, now: &str) -> AreaResult<Vec<String>> {
    if number(now).is_none() { return Err(AreaError::conflict(format!("What this controller runs (\"{now}\") is not a version Control4's list can be asked for."))) }
    let body = format!("<soap:Envelope xmlns:soap=\"http://schemas.xmlsoap.org/soap/envelope/\"><soap:Body><GetVersions xmlns=\"http://services.control4.com/updates/v2_0/\"><currentVersion>{now}</currentVersion></GetVersions></soap:Body></soap:Envelope>");
    let ask = |path: &'static str| {
        let q = http::Request::new("POST", HOST, path).header("Content-Type", "text/xml; charset=utf-8").header("SOAPAction", "\"http://services.control4.com/updates/v2_0/GetVersions\"").body(body.clone().into_bytes());
        async move { way.send(HOST, q).await.map_err(|e| e.to_string()).and_then(|r| if r.status == 200 { Ok(r.text()) } else { Err(format!("it answered {}", r.status)) }) }
    };
    let (old, new) = tokio::join!(ask(LISTS[0]), ask(LISTS[1]));
    both(old, new, now)
}
/// Both lists as one. The second is only about OS 4, which is not started from here: up to OS 3 the answer is whole without it.
fn both(old: Result<String, String>, new: Result<String, String>, now: &str) -> AreaResult<Vec<String>> {
    let new = if allowed(now) { new.ok().filter(|t| newer(t, now).is_some()).map(Ok) } else { Some(new) };
    let mut all = vec![];
    for r in new.into_iter().chain([old]) {
        // Reaching Control4's online list is not about the project or the controller: a failure here is `no_reach`,
        // which the log keeps as a Warn, not an Error. Asking "is there a newer OS?" and getting no answer must never
        // raise the error count on the screen. The Update Manager still says so in plain words when the owner looks.
        let text = r.map_err(|e| AreaError::no_reach(format!("Control4's list of versions could not be read: {e}")))?;
        // A list that came and cannot be read is another thing: Control4 changed it, and the program has to follow.
        for v in newer(&text, now).ok_or_else(|| AreaError::new(502, "no_list", "Control4's list of versions came in a form this program does not know."))? { if !all.contains(&v) { all.push(v) } }
    }
    all.sort_by_key(|v| std::cmp::Reverse(number(v)));
    Ok(all)
}
/// Seconds to wait for the judgement of the controller.
const EVALUATE: u64 = if cfg!(test) { 2 } else { 20 };
const PERMISSION: &str = "Control4 decides for each house whether it may go to OS 4 or later, and this program cannot ask. Start it in OvrC or in Composer Pro.";
fn allowed(version: &str) -> bool { number(version).is_some_and(|n| n[0] < ASKS) }

/// Some controllers allow only one version (`RESTRICTED_VERSION_CHECK`). Its number, or a part of it.
async fn only(ctx: &Ctx) -> Option<String> {
    let params = [Param::number("iddevice", AGENT), Param::raw("data", device_command("RESTRICTED_VERSION_CHECK", "", "", "-1"))];
    let r = ctx.director().await.ok()?.call("SendToDevice", &params).await.ok()?;
    let t = crate::util::scalar(&r.root).trim().to_string();
    (t.contains('.') && t.chars().all(|c| c.is_ascii_digit() || ".-res".contains(c))).then_some(t)
}

async fn running(ctx: &Ctx) -> AreaResult<(String, bool)> {
    let d = ctx.director().await?;
    let versions = decode::versions(&d.version_info().await?.check()?.root);
    let v = versions.iter().find(|v| v.name.eq_ignore_ascii_case("Director")).or_else(|| versions.first()).map(|v| v.version.clone()).unwrap_or_default();
    let info = decode::director_info(&d.director_info().await?.check()?.root);
    let common = d.common_name().await.ok().map(|r| crate::util::scalar(&r.root)).unwrap_or_default();
    Ok((v, is_virtual(&info.name, &common)))
}
/// `update_versions`: what Control4 offers for this controller, and which of it can be started here.
pub async fn versions(ctx: &Ctx, a: &Args) -> AreaResult {
    let fresh = a.bool_or("fresh", false)?;
    let (now, pc) = running(ctx).await?;
    let offered = offered(ctx, &now, fresh, &Https::default()).await?;
    versions_from(ctx, &now, pc, &offered).await
}
/// With the list in hand, so that it can be tried without asking Control4. `now`, `pc`: what the controller runs, and
/// whether it is a virtual one.
#[doc(hidden)]
pub async fn versions_from(ctx: &Ctx, now: &str, pc: bool, offered: &[String]) -> AreaResult {
    let only = only(ctx).await;
    let all: Vec<Value> = offered.iter().filter(|v| only.as_ref().is_none_or(|o| v.contains(o.as_str()))).map(|v| { let ok = allowed(v); json!({ "version": v, "here": ok, "why_not": if ok { "" } else { PERMISSION } }) }).collect();
    // A device can be behind the controller although nothing newer is offered: the controller's own version brings it up.
    let (named, behind) = if pc { (0, vec![]) } else { lagging(ctx, now, 3).await? };
    let why = if pc {
        "This is a virtual controller: it cannot be updated.".to_string()
    } else if !allowed(now) {
        PERMISSION.to_string()
    } else if let Some(o) = only.as_ref().filter(|o| !now.contains(o.as_str())) {
        format!("This controller only takes version {o}.")
    } else if named == 0 {
        NO_DEVICE.to_string()
    } else if behind.is_empty() {
        format!("Every device already runs {now}.")
    } else {
        String::new()
    };
    // What starting one asks for, so that the page can say it before.
    let name = project(ctx).await.unwrap_or_default();
    let backup = !name.is_empty() && saved(ctx, &name).await;
    Ok(json!({ "current_version": now, "versions": all, "behind": behind, "catch_up": { "version": now, "here": why.is_empty(), "why_not": why }, "project": name, "backup": backup }))
}
/// The name of the project: it has to be typed.
pub(crate) async fn project(ctx: &Ctx) -> AreaResult<String> {
    let items = ctx.items().await?;
    items.all().first().filter(|n| n.item_type == 1).map(|n| n.name.trim().to_string()).filter(|n| !n.is_empty()).ok_or_else(|| AreaError::conflict("The project on this controller has no name, so nobody can say which one is meant."))
}
/// A backup of this project that is whole and not older than an hour.
pub(crate) async fn saved(ctx: &Ctx, name: &str) -> bool {
    let Ok(l) = crate::backup::list(ctx).await else { return false };
    let since = (chrono::Local::now() - chrono::Duration::hours(1)).format("%Y-%m-%dT%H:%M:%S").to_string();
    l["backups"].as_array().into_iter().flatten().any(|b| b["copy"] != true && b["complete"] == true && b["origin"] == "this" && b["system"].as_str().is_some_and(|s| s.trim() == name) && b["made"].as_str().is_some_and(|m| m >= since.as_str()))
}
/// `update_start`: start an OS update of the controller and all of its devices, or, with the controller's own version,
/// of the devices that are behind it.
pub async fn start(ctx: &Ctx, a: &Args) -> AreaResult {
    let (now, _) = running(ctx).await?;
    before(ctx, a).await?;
    let offered = offered(ctx, &now, true, &Https::default()).await?;
    start_from(ctx, a, &offered).await
}
/// What does not need Control4's list.
async fn before(ctx: &Ctx, a: &Args) -> AreaResult<(String, String)> {
    let version = a.str("version")?.trim().to_string();
    if number(&version).is_none() { return Err(AreaError::bad_request("Take the version from update_versions, as it stands there.")) }
    if !allowed(&version) { return Err(AreaError::new(409, "control4_decides", format!("{PERMISSION} Nothing was sent."))) }
    if !a.bool_or("confirm", false)? { return Err(AreaError::new(409, "needs_confirm", "The controller and its devices are updated and restart. The house does not work meanwhile, and there is no way back to the old version from here. Send confirm: true.")) }
    let name = project(ctx).await?;
    if a.opt_str("typed")?.is_none_or(|t| t.trim().to_lowercase() != name.to_lowercase()) { return Err(AreaError::new(409, "wrong_name", "The name that was typed is not the name of this project. Nothing was sent.")) }
    if !saved(ctx, &name).await { return Err(AreaError::new(409, "no_backup", "There is no complete backup of this project from the last hour. Make one first: Tools > Backup and Restore. Nothing was sent.")) }
    Ok((version, name))
}
/// With the list in hand. Its own function, so that it can be tried without asking Control4.
#[doc(hidden)]
pub async fn start_from(ctx: &Ctx, a: &Args, offered: &[String]) -> AreaResult {
    let (version, name) = before(ctx, a).await?;
    let (now, pc) = running(ctx).await?;
    // The controller's own version is not on the list, which only has newer ones. It is what Composer Pro sends to bring devices that are behind up to the controller.
    let own = !offered.contains(&version) && version == now.trim();
    if !offered.contains(&version) && !own { return Err(AreaError::conflict(format!("Control4 does not offer {version} for this controller. Nothing was sent."))) }
    if pc { return Err(AreaError::conflict("This is a virtual controller: it cannot be updated.")) }
    if ctx.director().await?.is_project_locked().await.is_ok_and(|r| crate::util::scalar(&r.root).trim() == "1") { return Err(AreaError::conflict("The project is locked, so the controller is not updated. Nothing was sent.")) }
    if let Some(o) = only(ctx).await.filter(|o| !version.contains(o.as_str())) { return Err(AreaError::conflict(format!("This controller only takes version {o}. Nothing was sent."))) }
    let (_, h) = say(ctx, vec![device_command("GET_AGENT_STATE", "", "", "-1")], 5, |h| h.state.is_some()).await?;
    match h.state {
        Some(1) => {}
        Some(_) => return Err(AreaError::conflict("An update is running or waiting already. Nothing was sent.")),
        None => return Err(AreaError::conflict("The Update Manager of this controller does not answer. Nothing was sent.")),
    }
    // Its own version does something only when a device is behind: without one, nothing is sent at all.
    let mut behind = vec![];
    if own {
        let named;
        (named, behind) = lagging(ctx, &now, 5).await?;
        if named == 0 { return Err(AreaError::conflict(format!("{NO_DEVICE} Nothing was sent."))) }
        if behind.is_empty() { return Err(AreaError::new(409, "nothing_behind", format!("Every device already runs {version}. Nothing was sent."))) }
    }
    // Newer controllers say whether every device can go there. An older one does not know the question and stays silent.
    let ask = cmd_param("URL", format!("https://{HOST}{}", LISTS[0]), "STRING") + &cmd_param("TARGET_VERSION", &version, "STRING");
    let (_, h) = say(ctx, vec![device_command("EVALUATE_TARGET_VERSION", &ask, "", "-1")], EVALUATE, |h| h.judged.is_some()).await?;
    if let Some((false, why)) = h.judged { return Err(AreaError::new(409, "not_ready", format!("The controller says that this system is not ready for {version}: {}. Nothing was sent.", if why.is_empty() { "it gave no reason".into() } else { why.join("; ") }))) }
    ctx.before_change(&format!("START_UPDATE {version}"), "starting an OS update")?;
    let params = cmd_param("URL", format!("https://{HOST}{}", LISTS[0]), "STRING") + &cmd_param("VERSION", &version, "STRING") + &cmd_param("EMAIL", "", "STRING");
    let (took, h) = say(ctx, vec![device_command("START_UPDATE", &params, "", "-1"), device_command("GET_UPDATE_INFO", "", "", "-1"), device_command("GET_AGENT_STATE", "", "", "-1")], 25, |h| matches!(h.state, Some(2 | 3)) || h.itself || refusal(h).is_some()).await?;
    if took == 0 { return Err(AreaError::conflict("The controller did not take the command. No update was started.")) }
    if let Some(why) = refusal(&h) { return Err(AreaError::new(409, "refused", format!("The controller did not start the update: {why}"))) }
    let sure = matches!(h.state, Some(2 | 3)) || h.itself;
    ctx.invalidate("");
    let note = if !sure {
        "The command was sent, but the controller did not say that the update started. Look at the page before you try again: never start it twice.".to_string()
    } else if own {
        format!("The update has started: the devices that are behind are brought to {version}, the version of the controller. Do not take the power from any device. The controller may restart; if the connection goes away, connect again when it is back.")
    } else {
        "The update has started. Do not take the power from any device. The controller restarts, so the connection goes away; connect again when it is back.".to_string()
    };
    Ok(json!({ "version": version, "project": name, "started": sure, "messages": h.messages, "catch_up": own, "behind": behind, "note": note }))
}
/// "ERROR: component operation in progress"
fn refusal(h: &Heard) -> Option<String> { h.messages.iter().find(|m| m.trim_start().to_uppercase().starts_with("ERROR")).cloned() }

/// `update_cancel`: call off what has not begun on a device yet.
pub async fn cancel(ctx: &Ctx, a: &Args) -> AreaResult {
    if !a.bool_or("confirm", false)? { return Err(AreaError::new(409, "needs_confirm", "What is being installed now is finished; what waits is called off. Devices may be left on different versions. Send confirm: true.")) }
    let (_, h) = say(ctx, vec![device_command("GET_AGENT_STATE", "", "", "-1")], 5, |h| h.state.is_some()).await?;
    if !matches!(h.state, Some(2 | 3)) { return Err(AreaError::conflict("No update is running or waiting, as far as the controller says. Nothing was sent.")) }
    ctx.before_change("CANCEL_PENDING_UPDATE", "calling off an OS update")?;
    let (_, h) = say(ctx, vec![device_command("CANCEL_PENDING_UPDATE", "", "", "-1"), device_command("GET_AGENT_STATE", "", "", "-1")], 8, |h| h.state == Some(1)).await?;
    Ok(json!({ "cancelled": h.state == Some(1), "messages": h.messages, "note": if h.state == Some(1) { "The update is called off." } else { "The controller was asked to call it off and still says that it updates. What has begun is finished first." } }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn notice(xml: &str) -> Element {
        Element::parse(&format!("<param name=\"data\">{xml}</param>")).unwrap()
    }

    /// The notices as Composer's own reader takes them apart (field names from its code; the values are made up).
    #[test]
    fn the_notices_of_the_update_service_are_read_field_by_field() {
        let mut h = Heard::default();
        h.take(&notice("<update><status>agent_state</status><state>1</state></update>"));
        h.take(&notice("<update><status>device_status</status><deviceid>12</deviceid><devicestate>Up To Date</devicestate><version>4.3.0.1</version><devicetype>core3</devicetype><address>192.0.2.10</address><online>1</online></update>"));
        h.take(&notice("<update><status>device_status</status><deviceid>40</deviceid><devicestate>Offline</devicestate><online>0</online><failedinfo>did not answer</failedinfo></update>"));
        // A later notice about the same device adds to what is known.
        h.take(&notice("<update><status>device_status</status><deviceid>40</deviceid><version>3.4.2.5</version><devicetype>t4</devicetype></update>"));
        h.take(&notice("<update><status>info_message</status><message>Checking token=abc123 for updates</message></update>"));
        h.take(&notice("<update><status>update_info</status><device_type><name>t4</name><packages>12</packages><payload_size>5000</payload_size><target_version>4.3.0.1</target_version><count>1</count></device_type></update>"));
        h.take(&notice("<update><status>versions_available</status><type>USB</type></update>"));
        h.take(&notice("<update><nothing/></update>"));
        assert_eq!((h.notices, h.state, h.devices.len()), (7, Some(1), 2));
        assert_eq!(h.devices[&40], Device { state: "Offline".into(), version: "3.4.2.5".into(), kind: "t4".into(), address: String::new(), online: Some(false), failed: "did not answer".into(), doing: String::new() });
        assert_eq!(h.messages, ["Checking token=[hidden] for updates"]);
        assert_eq!(h.other, ["versions_available"]);
        let v = h.json(|id| (format!("Item {id}"), String::new()));
        assert_eq!((&v["answered"], &v["state"], &v["offline"]), (&json!(true), &json!("idle"), &json!(1)));
        assert_eq!((&v["devices"][1]["target_version"], &v["devices"][1]["status"], &v["devices"][0]["address"]), (&json!("4.3.0.1"), &json!("Offline"), &json!("192.0.2.10")));
    }

    /// Behind is older than the controller, with or without "-res": not newer, not offline, not without a version.
    #[test]
    fn only_an_older_device_that_is_online_is_behind() {
        let mut h = Heard::default();
        for (id, version, online) in [(12, "3.4.3.741643", "<online>1</online>"), (40, "3.2.4.615802-res", "<online>1</online>"), (41, "3.4.3.727848", ""), (50, "3.2.4.615802-res", "<online>0</online>"), (60, "3.4.4.1-res", "<online>1</online>"), (70, "03.25", "<online>1</online>")] {
            h.take(&notice(&format!("<update><status>device_status</status><deviceid>{id}</deviceid><version>{version}</version>{online}</update>")));
        }
        h.take(&notice("<update><status>device_progress</status><deviceid>80</deviceid><state>downloading</state></update>"));
        let who = |id: i64| format!("Item {id}");
        assert_eq!(h.behind("3.4.3.741643-res", who), [json!({ "id": 40, "name": "Item 40", "version": "3.2.4.615802-res" }), json!({ "id": 41, "name": "Item 41", "version": "3.4.3.727848" })]);
        assert!(h.behind("3.2.4.615802-res", who).is_empty() && h.behind("", who).is_empty());
    }

    #[test]
    fn what_runs_is_followed() {
        let mut h = Heard::default();
        for x in ["<status>device_status</status><deviceid>12</deviceid><devicestate>Idle</devicestate><devicetype>ea1</devicetype>", "<status>update_info</status><device_type><name>ea1</name><packages>7</packages><payload_size>900</payload_size><target_version>3.4.3.741643-res</target_version><count>1</count></device_type>",
            "<status>retrieve_progress</status><device_type><name>ea1</name><bytes_retrieved>450</bytes_retrieved></device_type>", "<status>device_progress</status><deviceid>12</deviceid><state>upgrading</state><package>c4-director</package>",
            "<status>downloaded_packages</status><total>7</total><downloaded>7</downloaded>", "<status>updated_packages</status><total>7</total><updated>2</updated>", "<status>updating_director</status>"] { h.take(&notice(&format!("<update>{x}</update>"))) }
        let v = h.json(|_| Default::default());
        assert_eq!((&v["devices"][0]["status"], &v["targets"][0]["fetched"], &v["updated"], &v["updating_controller"]), (&json!("upgrading c4-director"), &json!(450), &json!({ "packages": 2, "of": 7 }), &json!(true)));
        assert!(v["other_notices"].as_array().unwrap().is_empty());
    }
    #[test]
    fn the_controllers_own_judgement_is_read() {
        let mut h = Heard::default();
        h.take(&notice("<update><status>update_evaluation_result</status><test_results><test><type>system-test</type><title>Disk</title><result>true</result><message>fine</message></test><test><type>invalid-zigbee</type><title>Zigbee</title><result>False</result><message>2 old devices</message></test></test_results><overall_result>False</overall_result><total_tests>2</total_tests></update>"));
        assert_eq!(h.judged, Some((false, vec!["Zigbee: 2 old devices".to_string()])));
    }
    /// The answer of Control4's list on 2026-12-25, shortened.
    #[test]
    fn only_newer_builds_for_controllers_are_offered() {
        let l = |v: &[&str]| format!("<soap:Envelope xmlns:soap=\"s\"><soap:Body><GetVersionsResponse xmlns=\"u\"><GetVersionsResult>{}</GetVersionsResult></GetVersionsResponse></soap:Body></soap:Envelope>", v.iter().map(|v| format!("<string>{v}</string>")).collect::<String>());
        let all = l(&["2026.9.16.642-res+Composer", "3.4.3.727848-res", "3.4.3.741643-res", "3.4.2.709899-res+Composer", "3.4.2.709892-res", "3.3.3.1-res"]);
        assert_eq!(newer(&all, "3.4.2.709892-res").unwrap(), ["3.4.3.741643-res", "3.4.3.727848-res"]);
        assert_eq!(newer(&l(&[]), "3.4.3.741643-res").unwrap(), Vec::<String>::new());
        assert!(newer("<html><body>busy</body></html>", "3.4.2.1").is_none() && newer(&all, "").is_none());
        // The list for OS 4 is not needed up to OS 3; the other one is.
        let bad = || Err("TLS error".to_string());
        assert_eq!(both(Ok(all.clone()), bad(), "3.4.2.709892-res").unwrap(), ["3.4.3.741643-res", "3.4.3.727848-res"]);
        assert_eq!(both(Ok(all.clone()), Ok(l(&["4.3.0.1-res"])), "3.4.2.709892-res").unwrap()[0], "4.3.0.1-res");
        // Could not reach Control4's list: `no_reach` (a Warn in the log), not a fault that raises the error count.
        let e = both(bad(), Ok(all.clone()), "3.4.2.709892-res").unwrap_err();
        assert_eq!((e.code.as_str(), e.only_reach()), ("no_reach", true));
        // It came, and is no list: that is a fault, and is said as one.
        let e = both(Ok("<html><body>Sign in to this network</body></html>".into()), bad(), "3.4.2.709892-res").unwrap_err();
        assert_eq!((e.code.as_str(), e.only_reach()), ("no_list", false));
        assert!(both(Ok(all.clone()), bad(), "4.0.0.1-res").is_err(), "on OS 4 it is the one that counts");
        assert!(allowed("3.4.3.741643-res") && !allowed("4.3.0.766029-res") && !allowed("2026.9.16.642-res") && !allowed("x"));
    }

    /// Nothing listens there: a port of this computer that was open a moment ago and is closed again. The owner's PC
    /// sent the name of Control4's service to itself, which is the same.
    struct Dead(std::sync::atomic::AtomicUsize);
    impl Transport for Dead {
        fn send<'a>(&'a self, _host: &'a str, _request: http::Request) -> std::pin::Pin<Box<dyn std::future::Future<Output = c4_ctx::c4_core::Result<http::Reply>> + Send + 'a>> {
            Box::pin(async move {
                self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
                tokio::net::TcpStream::connect(("127.0.0.1", port)).await?;
                panic!("a closed port took the connection")
            })
        }
    }
    /// Control4's list cannot be reached: the quiet kind (`no_reach`), for both lists, and the words say what it was.
    #[tokio::test]
    async fn a_list_that_cannot_be_reached_is_no_fault() {
        let dead = Dead(Default::default());
        for now in ["3.4.2.709892-res", "4.3.0.766029-res"] {
            let e = asked(&dead, now).await.unwrap_err();
            assert_eq!((e.status, e.code.as_str(), e.only_reach()), (503, "no_reach", true), "{e:?}");
            assert!(e.message.starts_with("Control4's list of versions could not be read:") && e.message.contains("refused"), "{e:?}");
        }
        assert_eq!(dead.0.load(std::sync::atomic::Ordering::SeqCst), 4, "both lists, for each");
    }
    /// Control4's service as it answered on 2026-12-25, and how often it was asked.
    struct Lists(std::sync::atomic::AtomicUsize);
    impl Transport for Lists {
        fn send<'a>(&'a self, _host: &'a str, _request: http::Request) -> std::pin::Pin<Box<dyn std::future::Future<Output = c4_ctx::c4_core::Result<http::Reply>> + Send + 'a>> {
            Box::pin(async move {
                self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                let body = "<soap:Envelope xmlns:soap=\"s\"><soap:Body><GetVersionsResponse xmlns=\"u\"><GetVersionsResult><string>3.4.3.741643-res</string><string>3.4.2.709892-res</string></GetVersionsResult></GetVersionsResponse></soap:Body></soap:Envelope>";
                Ok(http::Reply { status: 200, reason: String::new(), headers: vec![], body: body.as_bytes().to_vec() })
            })
        }
    }
    /// A good answer is kept for an hour: the page that is read again after every change in the house does not ask
    /// Control4 each time. A button asks now, another version is another question, and a failure is never kept.
    #[tokio::test]
    async fn a_good_answer_is_not_asked_for_again_within_the_hour() {
        use std::sync::atomic::Ordering::SeqCst;
        let dir = std::env::temp_dir().join(format!("c4-tools-versions-{}", std::process::id()));
        let ctx = Ctx::new(c4_ctx::CtxConfig { target: None, auto_connect: false, reconnect: false, data_dir: dir, ..Default::default() });
        let (lists, dead, now) = (Lists(Default::default()), Dead(Default::default()), "3.4.2.709892-res");
        for _ in 0..5 { assert_eq!(offered(&ctx, now, false, &lists).await.unwrap(), ["3.4.3.741643-res"]) }
        assert_eq!(lists.0.load(SeqCst), 2, "the two lists, once");
        // A change in the house, by anybody, leaves it alone. So does a service that is gone meanwhile.
        ctx.wrote("system");
        ctx.wrote("");
        assert_eq!(offered(&ctx, now, false, &dead).await.unwrap(), ["3.4.3.741643-res"]);
        assert_eq!((lists.0.load(SeqCst), dead.0.load(SeqCst)), (2, 0));
        // "Look for Updates", and the check before an update is started.
        offered(&ctx, now, true, &lists).await.unwrap();
        assert_eq!(lists.0.load(SeqCst), 4);
        // The controller was updated: another question.
        assert!(offered(&ctx, "3.4.3.741643-res", false, &lists).await.unwrap().is_empty());
        assert_eq!(lists.0.load(SeqCst), 6);
        // Refresh in the window forgets what was kept. A failure is not kept: whoever asks then, asks Control4.
        ctx.invalidate("");
        for _ in 0..2 { assert!(offered(&ctx, now, false, &dead).await.unwrap_err().only_reach()) }
        assert_eq!(dead.0.load(SeqCst), 4);
        assert!(LIST_GOOD >= Duration::from_secs(600));
    }

    #[test]
    fn silence_is_said_and_a_pc_controller_is_known() {
        let v = Heard::default().json(|_| Default::default());
        assert_eq!((&v["answered"], &v["state"], v["devices"].as_array().map(Vec::len)), (&json!(false), &json!("unknown"), Some(0)));
        assert!(is_virtual("Windows", "") && is_virtual("", "Windows_000FFF000000") && !is_virtual("control4_core3", "control4_core3_000FFF000000"));
    }
}
