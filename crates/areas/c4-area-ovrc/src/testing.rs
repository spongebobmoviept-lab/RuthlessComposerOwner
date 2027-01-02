//! The stand-in for OvrC: made-up customers, answers in the shapes of `native/OVRC.md`, section 3, and
//! a list of everything it was asked. It never talks to the network. For this crate's tests, and with
//! the feature `testing` for the screens'.

use crate::house::Here;
use crate::store::{self, Closed, Store, Token, Vault, Who};
use crate::way::Way;
use crate::wire::Secret;
use crate::Engine;
use c4_core::cloud::Transport;
use c4_core::http::{Reply, Request};
use c4_ctx::{json, Ctx, Value};
use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::time::Instant;

mod care;
mod more;
mod rest;
pub mod run;
pub use care::{Cameras, Control, BRIDGE, RECORDER, RECORDER_PASSWORD, ROUTINE_PASSWORD};
pub use rest::{Rest, APP_PERSON, BUTTON, COLLEAGUE, GROUP, HOME_AMP, LUTRON, LUTRON_CODE, LYNK, MIXER_KEY, MIXER_PASSWORD, MOIP, TV, WAY_IN};
pub use more::{Wifi, GUEST_NET, NET, NET_2, WAP_2, WAP_OLD, WIFI_PASSWORD};

type Sent<'a> = Pin<Box<dyn Future<Output = c4_core::Result<Reply>> + Send + 'a>>;

/// No way out at all: what a test gets that brings no stand-in.
pub struct Nowhere;
impl Transport for Nowhere {
    fn send<'a>(&'a self, _: &'a str, _: Request) -> Sent<'a> {
        Box::pin(async { Err(c4_core::Error::Closed("a test has no way out".into())) })
    }
}

/// Lake House.
pub const LAKE: &str = "cccccccccccccccccccccc01";
/// Maple Lane.
pub const MAPLE: &str = "cccccccccccccccccccccc02";
/// Lake House, Main House.
pub const MAIN: &str = "bbbbbbbbbbbbbbbbbbbbbb01";
/// Lake House, Boat House.
pub const BOAT: &str = "bbbbbbbbbbbbbbbbbbbbbb02";
/// Maple Lane, Home.
pub const HOME: &str = "bbbbbbbbbbbbbbbbbbbbbb03";
/// The EA-1 of Main House: the main controller.
pub const EA1: &str = "aaaaaaaaaaaaaaaaaaaaaa01";
/// Its router, which is the hub.
pub const ROUTER: &str = "aaaaaaaaaaaaaaaaaaaaaa02";
/// Its switch.
pub const SWITCH: &str = "aaaaaaaaaaaaaaaaaaaaaa03";
/// Its WattBox: 1 "Receiver" on, 2 "Fan" off, 3 "Modem" on, 4 without a name, 5 "Amplifier" restart
/// only, 6 "Heater" disabled, 7 "Subwoofer" tripped.
pub const WATTBOX: &str = "aaaaaaaaaaaaaaaaaaaaaa04";
/// An access point in STATE2.
pub const WAP: &str = "aaaaaaaaaaaaaaaaaaaaaa05";
/// A camera in STATE3.
pub const CAMERA: &str = "aaaaaaaaaaaaaaaaaaaaaa06";
/// An amplifier in STATE4.
pub const AMP: &str = "aaaaaaaaaaaaaaaaaaaaaa07";
/// The Control4 account "Lake House" that has no controller. OvrC writes it as a number.
pub const ACCOUNT: &str = "7001";
/// The other "Lake House", which has one.
pub const TAKEN: &str = "7002";
/// "Maple Lane", free.
pub const OTHER: &str = "7003";
/// The customer and the location that the next `POST v3/customers` makes.
pub const NEW_CUSTOMER: &str = "cccccccccccccccccccccc21";
pub const NEW_LOCATION: &str = "bbbbbbbbbbbbbbbbbbbbbb21";
/// The location of one who chose the dealer, once he is accepted.
pub const CAME: &str = "bbbbbbbbbbbbbbbbbbbbbb22";
/// An OvrC-300 in the dealer's inventory: his Pro device.
pub const HUB: &str = "aaaaaaaaaaaaaaaaaaaaaa31";
pub const HUB_MAC: &str = "000FFF000031";
/// A hub nobody has claimed: the number on its label proves it.
pub const FREE_HUB: &str = "aaaaaaaaaaaaaaaaaaaaaa32";
pub const FREE_MAC: &str = "000FFF000032";
pub const FREE_NUMBER: &str = "EXAMPLE0032";
/// A hub of somebody else.
pub const FOREIGN_MAC: &str = "000FFF000033";
/// A controller nobody has claimed: its ID button proves it.
pub const FREE_EA5: &str = "aaaaaaaaaaaaaaaaaaaaaa34";
pub const EA5_MAC: &str = "000FFF000034";
pub const ATTEMPT: &str = "MADE-UP-ATTEMPT";
/// The house of the other dealer: 14 of 20 found.
pub const HOUSE: &str = "bbbbbbbbbbbbbbbbbbbbbb41";
/// Another one: 3 of 20.
pub const FEW: &str = "bbbbbbbbbbbbbbbbbbbbbb42";
/// Two who wait.
pub const WAITING: &str = "made-up-0001";
pub const WAITING_2: &str = "made-up-0002";
pub const COMPANY: &str = "eeeeeeeeeeeeeeeeeeeeee01";
pub const EMAIL: &str = "dealer@example.invalid";
pub const PASSWORD: &str = "made-up-password";
pub const CODE: &str = "123456";
pub const TOKEN: &str = "MADE-UP-TOKEN";
pub const DEVICE_TOKEN: &str = "MADE-UP-DEVICE-TOKEN";
pub const DEALER_CODE: &str = "MADEUP1";
pub const APP_KEY: &str = "madeupkey0madeupkey0madeupkey0madeupkey0";
/// The connected controller, when it is the EA-1 of Main House.
pub const EA1_NAME: &str = "control4_ea1_000FFF000001";

/// One request as it came.
#[derive(Clone)]
pub struct Asked {
    pub host: String,
    pub method: String,
    /// Path and query.
    pub path: String,
    pub headers: Vec<(String, String)>,
    pub body: Value,
    pub at: Instant,
}
impl Asked {
    /// Method and path, without the query.
    pub fn call(&self) -> String {
        format!("{} {}", self.method, self.path.trim_start_matches('/').split('?').next().unwrap_or(""))
    }
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|h| h.0.eq_ignore_ascii_case(name)).map(|h| h.1.as_str())
    }
}

/// An answer that stands in for the usual one.
#[derive(Clone)]
pub enum Answer {
    Json(u16, Value),
    Text(u16, String),
    /// No answer at all.
    Nothing,
}

/// The made-up world. Change it with [`Stand::change`].
pub struct World {
    pub customers: Value,
    /// Every device by id, with its `locationId`.
    pub devices: Vec<Value>,
    pub hub_online: Value,
    /// `statusInfo` of the controller.
    pub director: Value,
    /// The row of the EA-1 in the list of controllers.
    pub controller: Value,
    pub account: Value,
    pub accounts: Value,
    /// Every place of the answer of `v1/wattbox/status`, by its own name.
    pub outlets: Value,
    pub outlet_names: Value,
    /// Registering: the controller believes it is registered, so OvrC refuses until it was unregistered.
    pub already: bool,
    /// The only good token. Another one gets a 401.
    pub token: String,
    /// How many tokens were given out.
    pub tokens: usize,
    /// A sign-in wants this many codes.
    pub codes: usize,
    /// ... but not from a computer it knows.
    pub knows_device: bool,
    pub password: String,
    /// A registration that is taken also shows.
    pub registers: bool,
    pub notifications: Vec<Value>,
    /// `companyId` of the dealer.
    pub company: Value,
    pub mappings: Value,
    /// The Pro device in a new location is plugged in.
    pub plugged_in: bool,
    pub scanning: Value,
    /// A search runs: so many times it is still asked about. `usize::MAX` never ends.
    pub search: Option<usize>,
    /// How long the next one takes.
    pub search_takes: usize,
    /// What a search finds in the end.
    pub found: Value,
    pub result: Value,
    /// The house comes to a customer of its own and not under the temporary one.
    pub lands_alone: bool,
    pub waiting: Vec<Value>,
    /// `requiredAction` by location.
    pub needs: HashMap<String, Value>,
    pub control4: Vec<Value>,
    pub hand_off: Value,
    pub button: bool,
    /// The whole record of a location, as `GET v2/locations` has it, by its id.
    pub places: HashMap<String, Value>,
    /// OvrC can switch a Director on. After that it is asked about so many times before it says "connected".
    pub can_enable: bool,
    pub starts: usize,
    /// What a taken change of a customer leaves out all the same.
    pub drops: Option<&'static str>,
    /// The accounts of the locations that were made here, by location. A registration without an account makes one.
    pub new_accounts: HashMap<String, Value>,
    /// What `account-mappings/state` says, by location. Else it is `LOCATION_MAPPED`: all good.
    pub states: HashMap<String, Value>,
    /// The search puts what it finds into the temporary location by itself, and offers no choice.
    pub old_way: bool,
    /// The house comes under a number of its own after the finish.
    pub new_number: bool,
    /// `v1/users/me/dealer`, and the company. Which of them really has the dealer code nobody has seen yet.
    pub dealer: Value,
    pub companies: Value,
    /// OvrC's map: `device_relationships`.
    pub links: Value,
    /// `v1/networking/portconfig` and `v1/switch/poesettings` of the switch.
    pub ports: Value,
    pub port_power: Value,
    /// What the router, the hub, the switch and the house answer for a piece of their settings, by its path. All made up.
    pub pieces: HashMap<&'static str, Value>,
    /// A change of a piece that OvrC takes and does not do.
    pub piece_deaf: bool,
    /// The Wi-Fi of the house.
    pub wifi: Wifi,
    /// Routines, programs and cloud backups.
    pub control: Control,
    /// The cameras and the recorder.
    pub cameras: Cameras,
    /// Amplifiers and TVs, the customers' app, your people and your own page.
    pub rest: Rest,
    /// `v1/firmware`, by device.
    pub firmware: HashMap<String, Value>,
    /// What stands in the way of a new OS.
    pub os_limits: Value,
    /// The update of the OS that runs, as `osupdates/current` has it.
    pub os_run: Value,
    pub rooms: Value,
    /// `items` of the dashboard.
    pub dashboard: Value,
    /// Notices nobody looked at.
    pub unseen: u64,
    /// How long each answer takes.
    pub slow: Duration,
}

/// The stand-in.
pub struct Stand {
    asked: Mutex<Vec<Asked>>,
    instead: Mutex<Vec<(String, Answer, usize)>>,
    /// Calls that are done, and whose answer gets lost on the way.
    /// With what comes instead of it, if anything does.
    lost: Mutex<Vec<(String, Option<Answer>)>>,
    world: Mutex<World>,
}

fn device(id: &str, n: u8, name: &str, kind: &str, model: &str, state: &str) -> Value {
    json!({
        "deviceId": id, "locationId": MAIN, "customerId": LAKE, "name": name, "brand": "Example", "model": model, "type": kind, "class": "OVRC",
        "categories": [], "roomId": "room-1", "ipAddress": "198.51.100.7", "lanAddress": format!("192.0.2.{}", 9 + n),
        "macAddress": format!("00:0F:FF:00:00:{n:02X}"), "activeMacAddress": null, "parentHubDeviceId": if id == ROUTER { Value::Null } else { json!(ROUTER) },
        "connected": state == "STATE1", "connectionState": state, "lastSeenTime": "2026-01-02T03:04:05Z", "firmware": "1.2.3", "isFirmwareUpdateAvailable": false,
        "canReboot": true, "serialNumber": format!("EXAMPLE{n:04}"), "firstSeenTime": "2025-01-02T03:04:05Z", "macAddresses": [format!("00:0F:FF:00:00:{n:02X}")],
        "notes": "", "hasNotificationsEnabled": true, "webConnectDetails": if ["ROUTER_HUB", "SWITCH", "WATTBOX"].contains(&kind) { json!([{ "port": 80, "protocol": "HTTP", "proxyDeviceId": ROUTER }, { "port": 443, "protocol": "HTTPS", "proxyDeviceId": ROUTER }, { "port": 23, "protocol": "TELNET" }]) } else { json!([]) },
    })
}

fn world() -> World {
    let location = |id: &str, name: &str, street: &str, offline: Value| json!({ "locationId": id, "name": name, "address": street, "offlineDeviceCount": offline, "email": "owner@example.invalid" });
    let mut ea1 = device(EA1, 1, "EA-1", "CONTROL4", "C4-EA1", "STATE1");
    ea1["firmware"] = json!("3.4.3.1000");
    ea1["c4ControllerRole"] = json!("PRIMARY");
    ea1["c4"] = json!({ "hasProject": true, "status": "OK", "lastChecked": "2026-01-02T03:04:05Z" });
    let mut devices = vec![
        ea1,
        device(ROUTER, 2, "Router", "ROUTER_HUB", "EX-R1", "STATE1"),
        device(SWITCH, 3, "Rack Switch", "SWITCH", "EX-S24", "STATE1"),
        device(WATTBOX, 4, "Rack WattBox", "WATTBOX", "EX-W8", "STATE1"),
        device(WAP, 5, "Hall Access Point", "WAP", "EX-AP", "STATE2"),
        device(CAMERA, 6, "Gate Camera", "CAMERA", "EX-C", "STATE3"),
        device(AMP, 7, "Patio Amplifier", "AMPLIFIER", "EX-A", "STATE4"),
    ];
    for (n, name) in [(8, "Printer"), (9, "Television"), (10, "Phone")] {
        let mut d = device(&format!("aaaaaaaaaaaaaaaaaaaaaa{n:02}"), n, name, "", "", "STATE1");
        d["class"] = json!("DISCOVERED");
        d["canReboot"] = json!(false);
        d["categories"] = json!([{ "id": 1, "name": "Computers" }]);
        devices.push(d);
    }
    let mut other = device("aaaaaaaaaaaaaaaaaaaaaa11", 11, "Boat Switch", "SWITCH", "EX-S8", "STATE1");
    other["locationId"] = json!(BOAT);
    devices.push(other);
    let mut hub = device(HUB, 0x31, "OvrC-300", "HUB", "EX-300", "STATE1");
    hub["locationId"] = Value::Null;
    hub["customerId"] = Value::Null;
    devices.push(hub);
    let event = |t: &str, at: &str, d: &str, n: &str| json!({ "type": t, "timestamp": at, "message": format!("{n} changed"), "deviceId": d, "deviceName": n, "customerId": LAKE, "customerName": "Lake House", "locationId": MAIN, "locationName": "Main House" });
    World {
        customers: json!([
            { "customerId": LAKE, "name": "Lake House", "displayAs": "Lake House", "firstName": "Lake", "lastName": "House", "businessName": "", "phone": "555-0100", "email": "owner@example.invalid", "totalLocations": 2, "onlineDeviceCount": 9, "offlineDeviceCount": 1,
              "locations": [location(MAIN, "Main House", "1 Example Street", json!(1)), location(BOAT, "Boat House", "2 Example Street", json!(null))] },
            { "customerId": MAPLE, "name": "Maple Lane", "displayAs": "Maple Lane", "firstName": "Maple", "lastName": "Lane", "businessName": "", "phone": "555-0101", "email": "other@example.invalid", "totalLocations": 1, "onlineDeviceCount": null, "offlineDeviceCount": 0,
              "locations": [location(HOME, "Home", "3 Sample Road", json!(0))] },
        ]),
        devices,
        hub_online: json!(true),
        director: json!({ "director": "connected", "role": "primary" }),
        controller: json!({ "deviceId": EA1, "name": "EA-1", "projectType": "C4", "registered": false, "hasProject": true, "directorStatus": "connected" }),
        account: json!({ "accountName": "Lake House", "commonName": null, "controllerId": null, "hasRegisteredController": false, "inviteStatus": "NONE", "projectType": "C4" }),
        accounts: json!({ "data": [
            { "csAccountId": 7003, "csAccountName": "Maple Lane", "commonName": "" },
            { "csAccountId": 7002, "csAccountName": "Lake House", "commonName": "control4_ea5_000FFF0000AA" },
            { "csAccountId": 7001, "csAccountName": "Lake House", "commonName": null },
        ] }),
        outlets: json!({
            "outletStatus": [true, false, true, true, true, true, true], "outletPower": [41.5, 0, 9, 3, 60, 5, 0],
            "outletCurrent": [4, 0, 1, 0, 6, 0, 0], "ocpTriggered": [false, false, false, false, false, false, true], "uptime": 1000, "dateTime": "2026-01-02 03:04:05",
        }),
        outlet_names: json!({ "outlets": Vec::from([(1, "Receiver", "NORMAL"), (2, "Fan", "NORMAL"), (3, "Modem", "NORMAL"), (4, "", "NORMAL"), (5, "Amplifier", "RESET_ONLY"), (6, "Heater", "DISABLED"), (7, "Subwoofer", "NORMAL")])
            .iter()
            .map(|(n, name, mode)| json!({ "number": n, "name": name, "outletMethod": mode, "powerOnDelay": n * 2, "methodOptions": ["NORMAL", "RESET_ONLY", "DISABLED"], "amperage": 12, "dualBay": false }))
            .collect::<Vec<_>>() }),
        already: false,
        token: TOKEN.into(),
        tokens: 1,
        codes: 0,
        knows_device: true,
        password: PASSWORD.into(),
        registers: true,
        notifications: vec![
            json!({ "referenceId": "r1", "count": 1, "events": [event("STATE4", "2026-01-02T03:00:00Z", AMP, "Patio Amplifier")] }),
            json!({ "referenceId": "r2", "count": 2, "events": [event("STATE1", "2026-01-01T04:00:00Z", SWITCH, "Rack Switch"), event("STATE4", "2026-01-01T03:00:00Z", SWITCH, "Rack Switch")] }),
        ],
        company: json!(COMPANY),
        mappings: json!([{ "username": "dealer", "c4Certified": true }]),
        plugged_in: true,
        scanning: json!(false),
        search: None,
        search_takes: 2,
        found: json!({ "locations": [house(HOUSE, "Old House", 14, json!(20)), house(FEW, "Pool House", 3, json!(20))], "deviceTotal": 17 }),
        result: Value::Null,
        lands_alone: false,
        waiting: vec![
            json!({ "externalId": WAITING, "firstName": "Cedar", "lastName": "Court", "locationName": "Cedar House", "phone": "555-0120", "email": "cedar@example.invalid" }),
            json!({ "externalId": WAITING_2, "firstName": "Birch", "lastName": "Road", "locationName": "Birch House", "phone": "555-0121", "email": "birch@example.invalid" }),
        ],
        needs: HashMap::new(),
        control4: Vec::new(),
        hand_off: json!({ "readyForHandoff": true, "inviteStatus": "NOT_SENT", "inviteType": null }),
        button: false,
        places: [(MAIN, "Main House", "1 Example Street"), (BOAT, "Boat House", "2 Example Street"), (HOME, "Home", "3 Sample Road")].into_iter().map(|(l, n, s)| (l.to_string(), record(l, n, s))).collect(),
        can_enable: true,
        starts: 2,
        drops: None,
        new_accounts: HashMap::new(),
        states: HashMap::new(),
        old_way: false,
        new_number: false,
        dealer: json!({}),
        companies: json!([]),
        links: json!([
            hangs(SWITCH, ROUTER, json!({ "port": 2, "childPort": 1, "router": "lan-2" }), None),
            hangs(WAP, SWITCH, json!({ "port": 3, "hasPoe": true }), None),
            hangs(CAMERA, SWITCH, json!({ "port": 4, "hasPoe": true }), None),
            hangs(EA1, SWITCH, json!({ "port": 5 }), Some(json!({ "outlet": 2 }))),
            hangs(AMP, SWITCH, json!({ "port": 6 }), Some(json!({ "outlet": 5 }))),
        ]),
        ports: json!({ "wanPorts": [], "lanPorts": (1..=8).map(|n| json!({
            "name": match n { 1 => json!("To the router"), 3 => json!("Hall AP"), 4 => json!("Gate"), _ => Value::Null }, "setSpeed": "AUTO", "duplex": "FULL",
            "actualSpeed": if n < 7 { "1000" } else { "Not Connected" }, "hasPoe": n < 8, "isSfp": n == 8, "interface": format!("g{n}"),
        })).collect::<Vec<_>>() }),
        port_power: json!({ "settings": (1..=7).map(|n| json!({ "number": n, "name": format!("Port {n}"), "powerConsumption": if n == 3 { 6.5 } else { 0.0 }, "maxPowerAllocation": "AUTO" })).collect::<Vec<_>>() }),
        pieces: pieces().into_iter().chain(more::power_pieces()).collect(),
        piece_deaf: false,
        wifi: Wifi::default(),
        control: Control::default(),
        cameras: Cameras::default(),
        rest: Rest::default(),
        firmware: HashMap::from([
            (SWITCH.to_string(), json!({ "current": { "version": "1.2.3", "url": "https://made-up.example.invalid/old.bin" }, "upgrade": { "version": "1.3.0", "url": "https://made-up.example.invalid/new.bin", "releaseDate": "2026-01-01", "releaseNotes": "Made up" } })),
            (EA1.to_string(), json!({ "current": { "version": "3.4.3.1000", "url": "" }, "upgrade": { "version": "4.0.0.2000", "url": "https://made-up.example.invalid/os?a=1&b=2", "releaseNotes": "https://made-up.example.invalid/notes" } })),
        ]),
        os_limits: json!({ "restrictions": [], "warning": null }),
        os_run: json!({}),
        rooms: json!([{ "id": "room-1", "name": "Rack" }, { "id": "room-2", "name": "Hall" }]),
        dashboard: json!({ "connected": 8, "degraded": 1, "disconnected": 1, "totalDevices": 10, "firmwareUpdates": 2, "routers": 1, "switches": 1, "waps": 1, "publicIP": "198.51.100.7", "canRunSpeedTest": true, "canRunPingTest": true,
            "lastDownload": 410.0, "lastUpload": 22.0, "lastSpeedTestTime": "2026-01-01T03:04:05Z", "lastLanPingTest": { "time": "", "host": "", "result": 0 }, "lastWanPingTest": { "time": "2026-01-01T03:04:05Z", "host": "example.com", "result": 18 } }),
        unseen: 3,
        slow: Duration::ZERO,
    }
}

/// The settings of the router, the hub, the switch and the house, with the names OvrC's page reads and sends.
fn pieces() -> HashMap<&'static str, Value> {
    HashMap::from([
        ("v1/router/dhcpreservations", json!({ "reservations": [
            { "description": "EA-1", "enabled": true, "ip": "192.0.2.10", "mac": "00:0F:FF:00:00:01", "ipRange": "x" }, { "description": "Old thing", "enabled": true, "ip": "192.0.2.50", "mac": "00:0F:FF:00:00:77" }, { "description": "Empty", "enabled": false, "ip": "", "mac": "" } ] })),
        ("v1/router/dhcp", json!({ "subnets": [
            { "vlanID": 1, "name": "House", "gatewayIP": "192.0.2.1", "subnetMask": "255.255.255.0", "dhcpMode": "Server", "ipRangeLow": "192.0.2.100", "ipRangeHigh": "192.0.2.199", "leaseTime": 1440, "dnsServerMode": "Proxy", "dns1": "", "dns2": "", "totalIPs": 100 },
            { "vlanID": 20, "name": "Guests", "gatewayIP": "198.51.100.1", "subnetMask": "255.255.255.0", "dhcpMode": "None", "ipRangeLow": "", "ipRangeHigh": "", "leaseTime": 60, "dnsServerMode": "Proxy", "dns1": "", "dns2": "" } ] })),
        ("v1/router/vlan", json!({ "vlanConfig": [
            { "vlanID": 1, "description": "House", "interVLANRouting": true, "deviceManagement": true, "port": [{ "interface": "lan1", "tagState": "Untagged" }] },
            { "vlanID": 20, "description": "Guests", "interVLANRouting": false, "deviceManagement": false, "port": [{ "interface": "lan1", "tagState": "Tagged" }] } ] })),
        ("v1/router/firewall", json!({ "firewallConfig": { "enableFirewall": true, "enableSPI": true, "blockICMPBroadcast": true, "dosPrevention": true, "blockWAN": true, "remoteManagement": false, "multicastPassthrough": true, "enableDMZ": false, "dmzIP": "192.0.2.9", "made up": 7 } })),
        ("v1/router/portforwarding", json!({ "usesSingleInternalPort": false, "externalIp": [{ "wan1": "WAN 1" }], "externalRange": true, "protocol": [{ "displayName": "TCP", "requestValue": "tcp" }, { "displayName": "Both", "requestValue": "both" }], "rules": [
            { "description": "Game", "enabled": true, "internalIP": "192.0.2.60", "internalPortRangeStart": 3074, "internalPortRangeEnd": 3074, "externalPortRangeStart": 3074, "externalPortRangeEnd": 3074, "protocol": "both", "wanPort": 0, "wanPortName": "WAN 1", "source": "upnp" } ] })),
        ("v2/router/wansettings", json!({ "wanPorts": [{ "connection": "DHCP", "ip": "198.51.100.7", "mask": "255.255.255.0", "gateway": "198.51.100.1", "dns1": "", "dns2": "", "useStaticDNS": false, "autoMtu": true, "mtu": 1500, "vlanEnable": false, "vlanID": null }], "portConfig": [{ "name": "WAN 1", "speed": "AUTO" }], "multiWanConfig": { "mode": "made up" } })),
        ("v1/router/autorebootschedule", json!({ "enabled": false, "time": "03:00", "weekdays": ["made-up-day"] })),
        ("v2/devices/networksettings", json!({ "interfaces": [{ "macAddress": "00:0F:FF:00:00:03", "ipAddress": "192.0.2.12", "subnetMask": "255.255.255.0", "dhcpEnabled": true, "dnsServers": ["192.0.2.1", ""], "name": "eth0" }] })),
        ("v1/hub/portscansettings", json!({ "ports": [{ "desc": "Web", "port": 80, "protocol": "HTTP" }] })),
        ("v1/hub/vlansettings", json!({ "vlans": [{ "id": 20, "ip": "198.51.100.5", "subnetMask": "255.255.255.0" }] })),
        ("v1/locations/contentfiltering", json!({ "isContentFilteringEnabled": false, "contentFilteringOption": "BASIC" })),
        ("v1/locations/prosettings", json!({ "deviceDiscovery": { "deviceId": ROUTER, "frequency": 86400 }, "speedTest": { "deviceId": ROUTER, "frequency": 86400 }, "lanPingTest": { "deviceId": ROUTER, "frequency": 3600, "hosts": [SWITCH] }, "wanPingTest": { "deviceId": ROUTER, "frequency": "3600", "hosts": ["example.com"] }, "likeDeviceDiscovery": true })),
    ])
}
/// A piece is written the way the page writes it. A body it would not send is refused, and says so.
fn write_piece(old: &mut Value, path: &str, body: &Value) -> bool {
    let all = |k: &str, f: &[&str]| body[k].as_array().is_some_and(|l| l.iter().all(|x| only(x, f)));
    let good = match path {
        "v1/router/dhcpreservations" => only(body, &["deviceId", "reservations"]) && all("reservations", &["description", "enabled", "ip", "mac"]),
        "v1/router/dhcp" => only(body, &["deviceId", "subnets"]) && body["subnets"]["oldGatewayIP"].is_string() && body["subnets"]["totalIPs"].is_number(),
        "v1/router/vlan" => only(body, &["deviceId", "vlanConfig"]) && body["vlanConfig"].as_array().map(Vec::len) == old["vlanConfig"].as_array().map(Vec::len),
        "v1/router/firewall" => only(body, &["deviceId", "firewallConfig"]) && (body["firewallConfig"]["enableDMZ"] == true || body["firewallConfig"]["dmzIP"] == ""),
        "v1/router/portforwarding" => only(body, &["deviceId", "usesSingleInternalPort", "rules"]) && body["rules"].as_array().is_some_and(|l| l.iter().all(|r| r["externalIp"] == r["wanPortName"] && r["externalIp"].is_string())),
        "v2/router/wansettings" => only(body, &["deviceId", "wanPorts", "multiWanConfig"]) && body["wanPorts"].as_array().is_some_and(|l| l.iter().all(|p| p["dnsMode"].is_string() && only(&p["staticConnection"], &["ip", "mask", "gateway"]) && p.get("connection").is_none() && p.get("ip").is_none())),
        "v1/router/autorebootschedule" => only(body, &["deviceId", "enabled", "time", "weekdays"]),
        "v2/devices/networksettings" => only(body, &["deviceId", "deviceName", "webPagePort", "interfaces"]) && body["interfaces"][0]["defaultGateway"].is_string(),
        "v1/hub/portscansettings" => only(body, &["deviceId", "ports"]) && all("ports", &["desc", "port", "protocol"]),
        "v1/hub/vlansettings" => only(body, &["deviceId", "vlans"]) && all("vlans", &["id", "ip", "subnetMask"]),
        "v1/locations/contentfiltering" => only(body, &["locationId", "enableContentFiltering", "contentFilteringOption"]),
        "v1/locations/prosettings" => only(body, &["locationId", "deviceDiscovery", "speedTest", "lanPingTest", "wanPingTest"]),
        _ => more::good_piece(old, path, body).unwrap_or(false),
    };
    if !good {
        return false;
    }
    match path {
        "v1/router/dhcp" => {
            let mut new = body["subnets"].clone();
            let was = new.as_object_mut().unwrap().remove("oldGatewayIP").unwrap();
            match old["subnets"].as_array_mut().unwrap().iter_mut().find(|s| s["gatewayIP"] == was) {
                Some(s) => *s = new,
                None => return false,
            }
        }
        "v1/router/portforwarding" => {
            old["rules"] = body["rules"].clone();
            old["rules"].as_array_mut().unwrap().iter_mut().for_each(|r| drop(r.as_object_mut().unwrap().remove("externalIp")));
        }
        "v2/router/wansettings" => {
            for (o, n) in old["wanPorts"].as_array_mut().unwrap().iter_mut().zip(body["wanPorts"].as_array().unwrap()) {
                o["connection"] = n["dnsMode"].clone();
                for k in ["dns1", "dns2", "useStaticDNS", "vlanEnable", "vlanID"] {
                    o[k] = n[k].clone();
                }
                for k in ["ip", "mask", "gateway"] {
                    o[k] = n["staticConnection"][k].clone();
                }
            }
        }
        "v1/locations/contentfiltering" => *old = json!({ "isContentFilteringEnabled": body["enableContentFiltering"], "contentFilteringOption": body["contentFilteringOption"] }),
        _ => {
            for (k, v) in body.as_object().unwrap().iter().filter(|(k, _)| !["deviceId", "locationId", "deviceName", "webPagePort"].contains(&k.as_str())) {
                old[k] = v.clone();
            }
        }
    }
    true
}

/// One line of the map, as the page reads it: `wired_network` and `power`, each with its `parent`.
fn hangs(id: &str, on: &str, port: Value, outlet: Option<Value>) -> Value {
    let mut r = json!({ "wired_network": { "parent": { "device_id": on, "relationship_id": "rel-1", "details": port }, "children": [] } });
    if let Some(o) = outlet {
        r["power"] = json!({ "parent": { "device_id": WATTBOX, "relationship_id": "rel-2", "details": o }, "children": [] });
    }
    json!({ "device_id": id, "relationships": r })
}

/// The whole record of a location.
fn record(id: &str, name: &str, street: &str) -> Value {
    json!({
        "locationId": id, "name": name, "timeZoneId": "America/Chicago", "ispName": "Example Net", "jobCode": "J-1", "rescom": "residential", "hasNotificationsEnabled": true, "disableAutoClaim": false, "postalCodeOnly": false,
        "addressV2": { "address1": street, "address2": "", "city": "Example", "state": "-", "postalCode": "00000", "country": "United States", "countryShortCode": "US" }, "geometry": { "lat": 1.5, "lng": 2.5 },
    })
}
/// A new location in the body of a call, as the record it becomes.
fn recorded(id: &str, b: &Value) -> Value {
    let mut r = b.clone();
    for (from, to) in [("notifyMe", "hasNotificationsEnabled"), ("timezoneId", "timeZoneId")] {
        if let Some(v) = r.as_object_mut().and_then(|m| m.remove(from)) {
            r[to] = v;
        }
    }
    r["locationId"] = json!(id);
    r
}
/// A location that was made here: the main ones of the made-up world have the account and the hub of the EA-1.
fn made(l: &str) -> bool {
    ![MAIN, BOAT, HOME, HOUSE, FEW].contains(&l)
}
/// The first number of this kind that nobody has. Two locations with the same one is a world that does not exist.
fn free(first: &str, all: &[String]) -> String {
    let (head, n) = first.split_at(22);
    let n = u8::from_str_radix(n, 16).expect("two digits");
    (n..=0xFF).map(|n| format!("{head}{n:02x}")).find(|id| !all.contains(id) && id != CAME).expect("a free number")
}
fn free_location(w: &World) -> String {
    let all: Vec<String> = w.customers.as_array().unwrap().iter().flat_map(|c| c["locations"].as_array().unwrap()).filter_map(|l| l["locationId"].as_str().map(str::to_string)).collect();
    free(NEW_LOCATION, &all)
}
fn free_customer(w: &World) -> String {
    let all: Vec<String> = w.customers.as_array().unwrap().iter().filter_map(|c| c["customerId"].as_str().map(str::to_string)).collect();
    free(NEW_CUSTOMER, &all)
}
/// OvrC counts the locations of a customer itself.
fn count(w: &mut World) {
    for c in w.customers.as_array_mut().into_iter().flatten() {
        if let Some(n) = c["locations"].as_array().map(Vec::len) {
            c["totalLocations"] = json!(n);
        }
    }
}

/// The common name of a controller that is not the EA-1.
fn common(w: &World, id: &str) -> Value {
    let mac = w.devices.iter().find(|d| d["deviceId"] == id).and_then(|d| d["macAddress"].as_str()).unwrap_or("").replace(':', "");
    json!(format!("control4_ea5_{mac}"))
}

/// A location of another dealer as a search finds it.
pub fn house(id: &str, name: &str, found: usize, of: Value) -> Value {
    let devices: Vec<Value> = (0..found).map(|n| json!({ "model": "EX-OLD", "macAddress": format!("000FFF0001{n:02X}") })).collect();
    json!({ "locationId": id, "locationName": name, "location1pDeviceCount": of, "transferredDevices": devices })
}
/// A need of Control4.
pub fn need(kind: &str, data: Value) -> Value {
    json!({ "type": kind, "title": "Made up", "summary": "Made up", "description": "Made up, says OvrC", "info": "Made up", "data": data })
}

/// OvrC's envelope beside the data.
pub fn message(code: i64, inner: &str) -> Value {
    json!({ "message": { "code": code, "title": "Made up", "description": "Made up", "internalError": inner } })
}

/// One more code is wanted. A 200, a token beside it, and still not finished.
fn wants_code(n: usize) -> Answer {
    Answer::Json(200, json!({ "accessToken": "NOT-THIS-TOKEN", "nextActionId": format!("NEXT-{n}"), "nextActionType": "mfa", "maskedPhoneNumber": "***-***-0112" }))
}
fn new_token(w: &mut World, device: bool) -> Answer {
    w.tokens += 1;
    w.token = format!("{TOKEN}-{}", w.tokens);
    let mut v = json!({ "accessToken": w.token, "cannyToken": "NOT-THIS-ONE" });
    if device {
        v["deviceToken"] = json!(DEVICE_TOKEN);
    }
    Answer::Json(200, v)
}

impl Default for Stand {
    fn default() -> Self {
        Stand { asked: Mutex::default(), instead: Mutex::default(), lost: Mutex::default(), world: Mutex::new(world()) }
    }
}

impl Stand {
    /// Everything it was asked.
    pub fn asked(&self) -> Vec<Asked> {
        self.asked.lock().unwrap().clone()
    }
    /// Forget what it was asked.
    pub fn forget(&self) {
        self.asked.lock().unwrap().clear();
    }
    /// `POST v1/devices/reset`: the requests that are not a read.
    /// The POSTs that only read are none, and the few GETs that act are some.
    pub fn changes(&self) -> Vec<Asked> {
        self.asked().into_iter().filter(|a| if a.method == "GET" { ["getlogs", "control4/checkin", "control4/refresh", "control4/snapshot"].iter().any(|r| a.path.contains(r)) } else { !["networkclientlists", "pinghost", "traceroutehost"].iter().any(|r| a.path.contains(r)) }).collect()
    }
    /// How often this call came (`POST v1/users/login`, without the query).
    pub fn count(&self, call: &str) -> usize {
        self.asked().iter().filter(|a| a.call() == call).count()
    }
    /// The token runs out: only another sign-in helps.
    pub fn runs_out(&self) {
        self.change(|w| w.token = "NONE-IS-GOOD".into());
    }
    /// Change the made-up world.
    pub fn change(&self, f: impl FnOnce(&mut World)) {
        f(&mut self.world.lock().unwrap());
    }
    /// Change one device.
    pub fn device(&self, id: &str, f: impl FnOnce(&mut Value)) {
        self.change(|w| f(w.devices.iter_mut().find(|d| d["deviceId"] == id).expect("a device")));
    }
    /// Answer `call` (`GET v1/devices`, without the query) with this instead, so many times.
    pub fn instead(&self, call: &str, a: Answer, times: usize) {
        self.instead.lock().unwrap().push((call.into(), a, times));
    }

    /// `call` is done the next time, but its answer gets lost.
    pub fn lose(&self, call: &str) {
        self.lost.lock().unwrap().push((call.into(), None));
    }
    /// `call` is done the next time, and OvrC says this about it all the same.
    pub fn mask(&self, call: &str, a: Answer) {
        self.lost.lock().unwrap().push((call.into(), Some(a)));
    }

    fn answer(&self, r: &Request, body: &Value) -> Answer {
        let path = r.path.trim_start_matches('/').split('?').next().unwrap_or("").to_string();
        let call = format!("{} {path}", r.method);
        {
            let mut all = self.instead.lock().unwrap();
            if let Some(i) = all.iter().position(|i| i.0 == call && i.2 > 0) {
                all[i].2 -= 1;
                return all[i].1.clone();
            }
        }
        let query = |k: &str| r.path.split(['?', '&']).find_map(|p| p.strip_prefix(&format!("{k}="))).unwrap_or("").to_string();
        let ok = |mut v: Value| {
            if v.is_object() {
                v["message"] = message(200, "")["message"].clone();
            }
            Answer::Json(200, v)
        };
        let mut w = self.world.lock().unwrap();
        let header = |n: &str| r.headers.iter().find(|h| h.0.eq_ignore_ascii_case(n)).map(|h| h.1.as_str());
        if header("X-API-KEY") != Some(APP_KEY) {
            // What a gateway says to an old key: no answer of OvrC itself.
            return Answer::Json(403, json!({ "message": "Forbidden" }));
        }
        let signs_in = rest::before_the_token(&path);
        if !signs_in && header("Authorization") != Some(format!("Bearer {}", w.token).as_str()) {
            return Answer::Json(401, message(401, ""));
        }
        let part = |all: &[Value]| {
            let at = query("offset").parse().unwrap_or(0).min(all.len());
            all[at..(at + query("limit").parse::<usize>().unwrap_or(all.len())).min(all.len())].to_vec()
        };
        if let Some(a) = rest::answer(&mut w, &r.method, &path, &query, body) {
            return a;
        }
        match call.as_str() {
            "GET v1/users/me" => ok(json!({ "email": EMAIL, "companyId": w.company, "userId": "made-up-colleague-1" })),
            "GET v2/customers" => ok(json!({ "items": part(w.customers.as_array().expect("a list")) })),
            "GET v1/locations/header" if ![MAIN, BOAT, HOME].contains(&query("locationId").as_str()) => {
                let l = query("locationId");
                let hub = w.devices.iter().find(|d| d["locationId"] == l && ["HUB", "ROUTER_HUB", "CONTROL4"].iter().any(|t| d["type"] == *t)).map(|d| d["deviceId"].clone());
                ok(json!({ "isHubOnline": hub.is_some() && w.plugged_in, "isScanning": w.scanning, "isTakeoverRunning": w.search.is_some(), "hubDeviceId": hub }))
            }
            "GET v1/locations/header" => ok(json!({ "isHubOnline": w.hub_online, "isRouterOnline": w.hub_online, "hubDeviceId": ROUTER, "ssidManagement": w.wifi.state, "surveillance": w.cameras.given })),
            "GET v1/locations/rooms" => ok(json!({ "items": w.rooms })),
            "GET v1/devices" => {
                let l = query("filter").replace("%3A", ":");
                let l = l.strip_prefix("locationId:").unwrap_or("nothing").to_string();
                let rows: Vec<&Value> = w.devices.iter().filter(|d| d["locationId"] == l).collect();
                ok(json!({ "items": rows, "totalCount": rows.len(), "offset": 0 }))
            }
            "GET v1/devices/details" => match w.devices.iter().find(|d| d["deviceId"] == query("deviceId")) {
                Some(d) => ok(d.clone()),
                None => Answer::Json(404, message(404, "")),
            },
            "GET v2/users/notifications" => ok(json!({ "items": part(&w.notifications) })),
            "GET v1/wattbox/status" => ok(w.outlets.clone()),
            "GET v1/wattbox/alloutletsconfig" => ok(w.outlet_names.clone()),
            "GET v1/automation/controllers" => {
                let home = w.devices.iter().find(|d| d["deviceId"] == EA1).is_some_and(|d| d["locationId"] == query("locationId").as_str());
                let mut all = if home { vec![w.controller.clone()] } else { vec![] };
                let there = w.new_accounts.get(&query("locationId")).is_some_and(|a| a["hasRegisteredController"] == true);
                all.extend(w.devices.iter().filter(|d| d["deviceId"] != EA1 && d["locationId"] == query("locationId") && d["type"] == "CONTROL4").map(|d| json!({ "deviceId": d["deviceId"], "name": d["name"], "projectType": "C4", "registered": there, "hasProject": false, "directorStatus": w.director["director"] })));
                ok(json!({ "items": all }))
            }
            "GET v1/control4/status" if w.director["director"] == "initializing" => {
                if w.starts == 0 {
                    w.director["director"] = json!("connected");
                } else {
                    w.starts -= 1;
                }
                ok(json!({ "statusInfo": w.director }))
            }
            "GET v1/control4/status" => ok(json!({ "statusInfo": w.director })),
            "GET v1/control4/registrationinfo" => {
                if w.controller["registered"] == true { ok(json!({ "registrationInfo": { "Status": "Disconnected", "ClientSideCertExists": true, "ServiceConnectionsAllowed": true } })) } else { Answer::Json(500, message(2004, "Request failed with status code 403")) }
            }
            "GET v2/accounts/automation" if made(&query("locationId")) => ok(json!({ "account": w.new_accounts.get(&query("locationId")) })),
            "GET v2/accounts/automation" => ok(json!({ "account": w.account })),
            "GET v1/accounts" if query("dCode") == DEALER_CODE => ok(w.accounts.clone()),
            "GET v1/accounts" => ok(json!({ "data": [] })),
            "POST v1/devices/reset" => ok(json!({})),
            "POST v1/wattbox/outlet/on" | "POST v1/wattbox/outlet/off" => {
                let i = body["outlet"].as_u64().expect("a number") as usize - 1;
                w.outlets["outletStatus"][i] = json!(call.ends_with("on"));
                ok(json!({}))
            }
            "POST v1/wattbox/outlet/reset" => ok(json!({})),
            "DELETE v2/accounts/automation/registration" if body["deviceId"] != EA1 => {
                let at = w.devices.iter().find(|d| d["deviceId"] == body["deviceId"]).and_then(|d| d["locationId"].as_str()).unwrap_or("").to_string();
                if let Some(a) = w.new_accounts.get_mut(&at) {
                    (a["hasRegisteredController"], a["commonName"]) = (json!(false), Value::Null);
                }
                ok(json!({}))
            }
            "DELETE v2/accounts/automation/registration" => {
                for a in w.accounts["data"].as_array_mut().into_iter().flatten().filter(|a| a["commonName"] == EA1_NAME) {
                    a["commonName"] = Value::Null;
                }
                w.already = false;
                w.controller["registered"] = json!(false);
                w.account["hasRegisteredController"] = json!(false);
                w.account["commonName"] = Value::Null;
                ok(json!({}))
            }
            "POST v2/accounts/automation/registration" if w.already => Answer::Json(500, message(2000, "device is already registered")),
            "POST v2/accounts/automation/registration" => {
                let at = w.devices.iter().find(|d| d["deviceId"] == body["deviceId"]).map(|d| d["locationId"].clone()).unwrap_or(Value::Null);
                if let Some(l) = at.as_str().filter(|l| w.registers && made(l)).map(str::to_string) {
                    let whose = w.customers.as_array().unwrap().iter().find(|c| c["locations"].as_array().unwrap().iter().any(|l| l["locationId"] == at)).map(|c| c["name"].clone());
                    let id = body["deviceId"].as_str().unwrap_or("").to_string();
                    let account = json!({ "accountName": whose, "commonName": if id == EA1 { json!(EA1_NAME) } else { common(&w, &id) }, "hasRegisteredController": true, "inviteStatus": "NOT_SENT", "projectType": "C4" });
                    w.new_accounts.insert(l, account);
                }
                if w.registers && body["deviceId"] == EA1 {
                    let mine = w.accounts["data"].as_array_mut().into_iter().flatten().find(|a| a["csAccountId"].to_string() == body["csAccountId"].as_str().unwrap_or(""));
                    if let Some(a) = mine {
                        a["commonName"] = json!(EA1_NAME);
                    }
                    w.controller["registered"] = json!(true);
                    w.account["hasRegisteredController"] = json!(true);
                    w.account["commonName"] = json!(EA1_NAME);
                }
                ok(json!({}))
            }
            "POST v1/users/login" if body["username"] == EMAIL && body["password"] == w.password.as_str() => {
                let known = w.knows_device && header("x-Device-Token") == Some(DEVICE_TOKEN);
                if w.codes > 0 && !known { wants_code(1) } else { new_token(&mut w, false) }
            }
            "POST v1/users/mfasendtoken" if body.as_object().is_some_and(|b| b.len() == 1) && body["nextActionId"].as_str().is_some_and(|a| a.starts_with("NEXT-")) => ok(json!({})),
            "POST v1/users/mfaverifytoken" if body["mfaCode"] == CODE && body["rememberDevice"] == true => {
                let n: usize = body["nextActionId"].as_str().and_then(|a| a.strip_prefix("NEXT-")).and_then(|n| n.parse().ok()).unwrap_or(99);
                if n < w.codes { wants_code(n + 1) } else { new_token(&mut w, true) }
            }
            _ if path.starts_with("v1/pending-customers") || path.contains("required-action") || crate::wire::first_use(&r.method, &path).is_some() => takeover(&mut w, &r.method, &path, &query, body),
            c if c.starts_with("POST v1/users/") => Answer::Json(401, json!({ "message": { "code": 401, "title": "Unauthorized", "description": "Wrong, says the made-up OvrC" } })),
            _ => Answer::Json(404, message(404, "")),
        }
    }

    /// The web app: a page with some scripts, one of them with the key.
    fn app(&self, path: &str) -> Answer {
        let call = format!("GET {path}");
        if let Some(i) = self.instead.lock().unwrap().iter_mut().find(|i| i.0 == call && i.2 > 0) {
            i.2 -= 1;
            return i.1.clone();
        }
        match path {
            "/" => Answer::Text(200, r#"<html><link rel="modulepreload" href="/index-1.js"><script type="module" src="/index-2.js"></script><script src="https://elsewhere.example/index-3.js"></script></html>"#.into()),
            "/index-1.js" => Answer::Text(200, "var a=1;".into()),
            "/index-2.js" => Answer::Text(200, main_script(APP_KEY)),
            _ => Answer::Text(404, String::new()),
        }
    }
}

/// Exactly these fields, no more and no fewer. A field that is wrong in our body has to fail a test.
fn only(v: &Value, names: &[&str]) -> bool {
    v.as_object().is_some_and(|m| m.len() == names.len() && names.iter().all(|n| m.contains_key(*n)))
}

/// The part of OvrC that takes a system over, in the shapes of `native/OVRC-TAKEOVER.md`, part 2.
fn takeover(w: &mut World, method: &str, path: &str, query: &dyn Fn(&str) -> String, body: &Value) -> Answer {
    let ok = |mut v: Value| {
        v["message"] = message(200, "")["message"].clone();
        Answer::Json(200, v)
    };
    let bad = |why: &str| Answer::Json(400, message(400, why));
    let id = |k: &str| body[k].as_str().unwrap_or("").to_string();
    let place = |w: &World, l: &str| w.customers.as_array().unwrap().iter().any(|c| c["locations"].as_array().unwrap().iter().any(|x| x["locationId"] == l));
    let parts: Vec<&str> = path.split('/').collect();
    if w.pieces.contains_key(path) {
        if method == "GET" {
            if path == "v1/hub/portscansettings" && query("selection") != "CURRENT" {
                return bad("which ports");
            }
            return ok(w.pieces[path].clone());
        }
        let deaf = w.piece_deaf;
        let old = w.pieces.get_mut(path).unwrap();
        let mut new = old.clone();
        if !write_piece(&mut new, path, body) {
            return bad("piece");
        }
        if !deaf {
            *old = new;
        }
        return ok(json!({}));
    }
    if let Some(a) = more::answer(w, method, path, query, body).or_else(|| care::answer(w, method, path, query, body)) {
        return a;
    }
    match (method, parts.as_slice()) {
        // ---- updates. Nothing but the words of the page.
        ("GET", ["v1", "firmware"]) => ok(w.firmware.get(&query("deviceId")).cloned().unwrap_or(json!({ "current": { "version": "1.2.3", "url": "x" }, "upgrade": {} }))),
        ("POST", ["v1", "devices", "firmwareupdate"]) => {
            let Some(d) = w.devices.iter_mut().find(|d| d["deviceId"] == body["deviceId"]) else { return bad("firmware") };
            if !only(body, &["deviceId", "url"]) || d["type"] == "CONTROL4" || w.firmware.get(&id("deviceId")).is_none_or(|f| f["upgrade"]["url"] != body["url"]) {
                return bad("firmware");
            }
            d["firmwareUpdateStatus"] = json!("IN-PROGRESS");
            ok(json!({}))
        }
        ("DELETE", ["v1", "devices", "firmwareupdate"]) | ("DELETE", ["v1", "control4", "update"]) if only(body, &["deviceId"]) => {
            match w.devices.iter_mut().find(|d| d["deviceId"] == body["deviceId"]) {
                Some(d) if d["firmwareUpdateStatus"] == "WAITING" => d["firmwareUpdateStatus"] = Value::Null,
                _ => return bad("firmware"),
            }
            ok(json!({}))
        }
        ("GET", ["v1", "control4", "updatedevices"]) => ok(json!({ "updateDevices": [{ "name": "Kitchen Screen", "roomName": "Kitchen" }] })),
        ("GET", ["v1", "control4", "backupavailable"]) => ok(json!({ "isAtStorageLimit": w.os_limits["full"] == true })),
        ("GET", ["v2", "control4", "updaterestrictions"]) if query("versionUrl").contains("%3A") => ok(json!({ "restrictions": w.os_limits["restrictions"], "warning": w.os_limits["warning"] })),
        ("GET", ["v1", "control4", _, "osupdates", "current"]) => ok(w.os_run.clone()),
        ("POST", ["v1", "control4", d, "osupdates"]) if only(body, &["targetVersion", "backup", "includeSecondaries"]) => {
            w.os_run = json!({ "update": { "id": "run-1", "final": false, "stage": "QUEUED", "targetVersion": body["targetVersion"], "fromVersion": "3.4.3.1000", "canCancel": true, "devices": [{ "name": "EA-1", "role": "PRIMARY", "state": "WAITING", "percent": 0 }] } });
            if let Some(d) = w.devices.iter_mut().find(|x| x["deviceId"] == *d) {
                d["control4OsUpdate"] = json!({ "active": true });
            }
            ok(json!({}))
        }
        ("POST", ["v1", "control4", _, "osupdates", "run-1", "cancel"]) => {
            w.os_run["update"]["cancelRequested"] = json!(true);
            w.os_run["update"]["canCancel"] = json!(false);
            ok(json!({}))
        }
        ("POST", ["v1", "control4", "update"]) => {
            if let Some(d) = w.devices.iter_mut().find(|d| d["deviceId"] == body["deviceId"]) {
                d["firmwareUpdateStatus"] = json!("WAITING");
            }
            ok(json!({}))
        }
        // ---- the network of a house
        ("GET", ["v1", "devices", "timesettings"]) => ok(json!({ "name": "America/Chicago", "notes": "Central", "currentTime": "2026-01-02T03:04:05", "offset": -6 })),
        ("GET", ["v1", "hub", "status"]) => ok(json!({ "cpuUsage": 12.5, "memoryFree": 750, "memoryUsed": 250, "dateTime": "2026-01-02T03:04:05Z", "lastDeviceDiscoveryTime": "2026-01-02T03:04:05Z", "lastSpeedTestTime": "2026-01-01T03:04:05Z" })),
        ("PUT", ["v1", "locations", l, "disable-auto-claim"]) if only(body, &["disable"]) => match w.places.get_mut(*l) {
            Some(p) => {
                p["disableAutoClaim"] = body["disable"].clone();
                ok(json!({}))
            }
            None => bad("claims"),
        },
        ("PUT", ["v1", "switch", "poesettings"]) => {
            let sent = body["settings"].as_array().cloned().unwrap_or_default();
            if !only(body, &["deviceId", "settings"]) || sent.len() != 7 || sent.iter().any(|s| !["AUTO", "DISABLED"].contains(&s["maxPowerAllocation"].as_str().unwrap_or(""))) {
                return bad("power");
            }
            w.port_power["settings"] = json!(sent);
            ok(json!({}))
        }
        ("GET", ["v1", "accounts", "dealermappings"]) => ok(json!({ "items": w.mappings })),
        ("GET", ["v1", "users", "me", "dealer"]) => ok(w.dealer.clone()),
        ("GET", ["v1", "companies"]) => ok(json!({ "items": w.companies })),
        // The names the page reads (DeviceHeader-60IZPUWI.js, index-BZ-ObHSq.js). No `name` and no `type` among them.
        ("GET", ["v1", "devices", "inventory"]) => {
            if query("limit").is_empty() || query("sort") != "name" {
                return bad("inventory");
            }
            let all: Vec<Value> = w.devices.iter().filter(|d| d["locationId"].is_null()).map(|d| json!({ "deviceId": d["deviceId"], "deviceName": d["name"], "brandName": d["brand"], "ipAddress": d["ipAddress"], "macAddress": d["macAddress"], "status": "connected" })).collect();
            ok(json!({ "items": all }))
        }
        ("GET", ["v3", "devices", "find"]) => {
            // As the page sends it, with colons. Any other spelling is a device nobody knows.
            let sent = query("macAddress").replace("%3A", ":");
            if sent.len() != 17 || sent.bytes().enumerate().any(|(i, b)| (i % 3 == 2) != (b == b':') || b.is_ascii_lowercase()) {
                return Answer::Json(404, message(404, "Failed to find device"));
            }
            let mac = sent.replace(':', "");
            // Claimed already: an error, with the answer in it. The page reads the answer whatever the status is; 409 is made up.
            let claimed = |d: Value| {
                let mut v = json!({ "claimInfo": [d] });
                v["message"] = message(2000, "device is claimed")["message"].clone();
                Answer::Json(409, v)
            };
            if let Some(d) = w.devices.iter().find(|d| d["macAddress"].as_str().is_some_and(|m| m.replace(':', "") == mac)) {
                if d["locationId"].is_null() {
                    return claimed(json!({ "type": "inventory", "deviceId": d["deviceId"], "deviceName": d["name"], "canTransfer": true }));
                }
                return claimed(json!({ "type": "differentCustomerHasAccess", "deviceId": d["deviceId"], "deviceName": d["name"], "customerName": "Lake House", "location": "Main House", "locationId": d["locationId"], "canTransfer": true }));
            }
            match mac.as_str() {
                FREE_MAC => ok(json!({ "deviceId": FREE_HUB, "model": "EX-300", "type": "HUB", "claimInfo": [{ "type": "serviceTag", "description": "Made up" }] })),
                EA5_MAC => ok(json!({ "deviceId": FREE_EA5, "model": "C4-EA5", "type": "CONTROL4", "claimInfo": [{ "type": "c4ButtonPress", "attemptId": ATTEMPT, "timeoutSeconds": 120 }] })),
                FOREIGN_MAC => claimed(json!({ "type": "differentCustomerNoAccess", "customerName": "Not for your eyes" })),
                _ => Answer::Json(404, message(404, "Failed to find device")),
            }
        }
        // READY is the page's. The word for "not yet" is made up.
        ("GET", ["v1", "devices", "confirm", "status"]) if query("attemptId") == ATTEMPT && query("macAddress").contains("%3A") => ok(json!({ "status": if w.button { "READY" } else { "WAITING" } })),
        ("POST", ["v1", "devices", "confirm"]) => {
            if only(body, &["macAddress", "serviceTag", "serialNumber"]) && id("macAddress") == crate::wire::colons(FREE_MAC) && id("serviceTag") == FREE_NUMBER && id("serialNumber") == FREE_NUMBER {
                ok(json!({ "deviceId": FREE_HUB }))
            } else if only(body, &["macAddress", "attemptId"]) && id("macAddress") == crate::wire::colons(EA5_MAC) && id("attemptId") == ATTEMPT && w.button {
                ok(json!({ "deviceId": FREE_EA5 }))
            } else {
                bad("wrong number")
            }
        }
        ("POST", ["v1", "devices", "claim"]) => {
            let i = &body["items"][0];
            if !only(body, &["locationId", "items"]) || !place(w, &id("locationId")) || i["forceClaim"] != false || i["isProDevice"] != true {
                return bad("claim");
            }
            let (d, controller) = (i["deviceId"].as_str().unwrap_or(""), i["deviceId"] == FREE_EA5);
            let mac = if controller { 0x34 } else { 0x32 };
            let mut new = device(d, if controller { 0x34 } else { 0x32 }, i["name"].as_str().unwrap_or(""), if controller { "CONTROL4" } else { "HUB" }, "EX-300", "STATE1");
            new["locationId"] = body["locationId"].clone();
            if controller {
                // Fresh out of the box.
                new["model"] = json!("C4-EA5");
                new["firmware"] = json!("3.4.3.1000");
                new["c4ControllerRole"] = json!("PRIMARY");
                new["c4"] = json!({ "hasProject": false, "status": "OK" });
            }
            new["macAddress"] = json!(format!("00:0F:FF:00:00:{mac:02X}"));
            w.devices.push(new);
            ok(json!({}))
        }
        ("POST", ["v1", "devices", "transfer"]) => {
            if !(only(body, &["deviceId", "locationId"]) && place(w, &id("locationId")) || only(body, &["deviceId"])) {
                return bad("transfer");
            }
            if id("deviceId") == EA1 && w.controller["registered"] == true {
                return Answer::Json(409, message(2000, "controller is registered"));
            }
            match w.devices.iter_mut().find(|d| d["deviceId"] == body["deviceId"]) {
                Some(d) => d["locationId"] = body["locationId"].clone(),
                None => return Answer::Json(404, message(404, "")),
            }
            ok(json!({}))
        }
        ("POST", ["v3", "customers"]) => {
            let l = &body["location"];
            if body["dealerId"] != w.company || l["timeZoneId"].is_null() || l["name"].is_null() || !l["geometry"]["lat"].is_number() || body["firstName"].is_null() || !only(&l["addressV2"], &["address1", "address2", "city", "state", "postalCode", "country", "countryShortCode"]) {
                return bad("customer");
            }
            let (new, at) = (free_customer(w), free_location(w));
            w.customers.as_array_mut().unwrap().push(json!({ "customerId": new, "name": body["displayAs"], "totalLocations": 1, "locations": [{ "locationId": at, "name": l["name"] }] }));
            w.places.insert(at.clone(), recorded(&at, l));
            let row = w.customers.as_array_mut().unwrap().last_mut().unwrap();
            for k in ["displayAs", "firstName", "lastName", "businessName", "email", "phone"] {
                row[k] = body[k].clone();
            }
            ok(json!({ "customerId": new, "locationId": at }))
        }
        ("PUT", ["v3", "customers"]) => {
            if !only(body, &["customerId", "firstName", "lastName", "displayAs", "businessName", "email", "phone"]) || body["firstName"] == "" || body["lastName"] == "" {
                return bad("customer");
            }
            let drops = w.drops;
            let Some(c) = w.customers.as_array_mut().unwrap().iter_mut().find(|c| c["customerId"] == body["customerId"]) else { return bad("customer") };
            for k in ["firstName", "lastName", "displayAs", "businessName", "email", "phone"].into_iter().filter(|k| drops != Some(*k)) {
                c[k] = body[k].clone();
            }
            c["name"] = body["displayAs"].clone();
            ok(json!({}))
        }
        ("PUT", ["v2", "locations"]) => {
            let l = id("locationId");
            // What the record did not have, the page does not send either. Of the others none may be missing.
            let had = w.places.get(&l).cloned().unwrap_or(Value::Null);
            let mut names = vec!["locationId", "name", "notifyMe", "rescom", "addressV2", "timeZoneId"];
            names.extend(["ispName", "jobCode", "geometry", "postalCodeOnly"].into_iter().filter(|k| had.get(*k).is_some() || body.get(*k).is_some()));
            if !only(body, &names) || !place(w, &l) {
                return bad("location");
            }
            for c in w.customers.as_array_mut().unwrap() {
                for x in c["locations"].as_array_mut().unwrap().iter_mut().filter(|x| x["locationId"] == body["locationId"]) {
                    x["name"] = body["name"].clone();
                }
            }
            w.places.insert(l.clone(), recorded(&l, body));
            ok(json!({}))
        }
        ("POST", ["v1", "control4", "enabledirector"]) => {
            if !only(body, &["deviceId"]) {
                return bad("director");
            }
            if !w.can_enable {
                return Answer::Json(500, message(2000, "method not available for this model"));
            }
            w.director["director"] = json!("initializing");
            ok(json!({}))
        }
        // Minutes, and towards the west more: the page compares them with the browser's `getTimezoneOffset`. The names of
        // providers nobody has seen come.
        ("GET", ["v1", "timezones"]) => ok(json!({ "items": [{ "_id": "America/Denver", "notes": "Mountain", "offset": 420 }, { "_id": "x", "timezoneId": "America/Chicago", "notes": "Central", "offset": 360 }, { "_id": "America/Los_Angeles", "notes": "Pacific", "offset": 480 }] })),
        ("GET", ["v1", "isp"]) => ok(json!({ "items": [{ "name": "Example Net" }, { "name": "Made-up Cable" }] })),
        ("POST", ["v3", "locations"]) => {
            if body["timezoneId"].is_null() || body.get("timeZoneId").is_some() || !body["geometry"]["lat"].is_number() {
                return bad("location");
            }
            let at = free_location(w);
            let Some(c) = w.customers.as_array_mut().unwrap().iter_mut().find(|c| c["customerId"] == body["customerId"]) else { return bad("customer") };
            c["locations"].as_array_mut().unwrap().push(json!({ "locationId": at, "name": body["name"] }));
            count(w);
            w.places.insert(at.clone(), recorded(&at, body));
            ok(json!({ "locationId": at }))
        }
        ("GET", [v @ ("v2" | "v3"), "locations"]) => if place(w, &query("locationId")) {
            let l = query("locationId");
            let mut r = w.places.get(&l).cloned().unwrap_or_else(|| json!({ "locationId": l }));
            r["customerId"] = json!(query("customerId"));
            // Nobody has seen these in the older read.
            if *v == "v2" {
                for k in ["rescom", "hasNotificationsEnabled", "postalCodeOnly", "disableAutoClaim"] {
                    r.as_object_mut().and_then(|m| m.remove(k));
                }
            }
            ok(json!({ "items": [r] }))
        } else {
            Answer::Json(404, message(404, ""))
        },
        ("DELETE", ["v2", "locations"]) => {
            let l = query("locationId");
            if query("confirmDelete") != "DELETE+LOCATION" || query("unclaimDevices") != "false" || w.devices.iter().any(|d| d["locationId"] == l && d["class"] == "OVRC") {
                return bad("location");
            }
            // The page never sends it for the only location of a customer. What OvrC says then nobody knows: here it is a no.
            if w.customers.as_array().unwrap().iter().any(|c| c["locations"].as_array().unwrap().len() == 1 && c["locations"][0]["locationId"] == l) {
                return bad("the only location");
            }
            for c in w.customers.as_array_mut().unwrap() {
                c["locations"].as_array_mut().unwrap().retain(|x| x["locationId"] != l);
            }
            count(w);
            ok(json!({}))
        }
        ("DELETE", ["v2", "customers"]) => {
            let c = query("customerId");
            let all = w.customers.as_array_mut().unwrap();
            if query("confirmDelete") != "DELETE+CUSTOMER" || query("unclaimDevices") != "false" || all.iter().any(|x| x["customerId"] == c && (x["locations"].as_array().unwrap().len() > 1 || x["locations"].as_array().unwrap().iter().any(|l| w.devices.iter().any(|d| d["locationId"] == l["locationId"] && d["class"] == "OVRC")))) {
                return bad("customer");
            }
            all.retain(|x| x["customerId"] != c);
            ok(json!({}))
        }
        ("POST", ["v1", "locations", "scan"]) => {
            w.scanning = json!(true);
            ok(json!({}))
        }
        ("PUT", ["v1", "devices", "takeover"]) => {
            let there = w.devices.iter().any(|d| d["deviceId"] == body["deviceId"] && d["locationId"] == body["locationId"]);
            if !only(body, &["deviceId", "locationId"]) || !there || w.search.is_some() {
                return bad("takeover");
            }
            w.search = Some(w.search_takes);
            w.result = Value::Null;
            ok(json!({}))
        }
        ("GET", ["v1", "locations", "takeoverstatus"]) => match w.search {
            Some(0) => {
                w.search = None;
                if w.old_way {
                    for n in 0..5u8 {
                        let mut d = device(&format!("aaaaaaaaaaaaaaaaaaaa2{n:03}"), 0x60 + n, "Old Device", "SWITCH", "EX-OLD", "STATE1");
                        d["locationId"] = json!(query("locationId"));
                        w.devices.push(d);
                    }
                    return ok(json!({ "isRunning": false }));
                }
                w.result = w.found.clone();
                ok(json!({ "isRunning": false, "found": w.result }))
            }
            Some(n) => {
                if n != usize::MAX {
                    w.search = Some(n - 1);
                }
                ok(json!({ "isRunning": true }))
            }
            None if w.result.is_null() => ok(json!({ "isRunning": false })),
            None => ok(json!({ "isRunning": false, "found": w.result })),
        },
        ("PUT", ["v1", "locations", "takeoverfinish"]) => {
            let from = body["fromLocationIds"][0].as_str().unwrap_or("").to_string();
            let Some(h) = w.result["locations"].as_array().and_then(|a| a.iter().find(|h| h["locationId"] == from)).cloned() else { return bad("finish") };
            if !only(body, &["locationId", "fromLocationIds"]) || body["fromLocationIds"].as_array().unwrap().len() != 1 || !place(w, &id("locationId")) {
                return bad("finish");
            }
            let from = if w.new_number { "bbbbbbbbbbbbbbbbbbbbbb49".to_string() } else { from };
            let l = json!({ "locationId": from, "name": h["locationName"] });
            let all = w.customers.as_array_mut().unwrap();
            if w.lands_alone {
                all.push(json!({ "customerId": "cccccccccccccccccccccc41", "name": "Old Customer", "totalLocations": 1, "locations": [l] }));
            } else {
                let c = all.iter_mut().find(|c| c["locations"].as_array().unwrap().iter().any(|x| x["locationId"] == body["locationId"])).unwrap();
                c["locations"].as_array_mut().unwrap().push(l);
            }
            for n in 0..20u8 {
                let mut d = device(&format!("aaaaaaaaaaaaaaaaaaaa1{n:03}"), n, "Old Device", "SWITCH", "EX-OLD", "STATE1");
                d["locationId"] = json!(from);
                w.devices.push(d);
            }
            count(w);
            ok(json!({}))
        }
        // As OvrC does (seen 2027-01-01): with nobody waiting it says "Success" and sends no list, not an empty one.
        ("GET", ["v1", "pending-customers"]) if w.waiting.is_empty() => Answer::Json(200, json!({ "message": { "code": 51, "title": "Success", "description": "" } })),
        ("GET", ["v1", "pending-customers"]) => ok(json!({ "items": w.waiting })),
        ("POST", ["v1", "pending-customers"]) => {
            let Some(i) = w.waiting.iter().position(|x| x["externalId"] == body["externalId"]) else { return Answer::Json(404, message(404, "")) };
            let (c, l) = (&body["customer"], json!({ "locationId": CAME, "name": w.waiting[i]["locationName"] }));
            let new = c["id"] == "";
            if !only(c, &["id", "firstName", "lastName", "displayAs"]) || new != body.get("notifyMe").is_some() {
                return bad("accept");
            }
            let id = free_customer(w);
            let all = w.customers.as_array_mut().unwrap();
            if new {
                all.push(json!({ "customerId": id, "name": c["displayAs"], "totalLocations": 1, "locations": [l] }));
            } else {
                let Some(x) = all.iter_mut().find(|x| x["customerId"] == c["id"]) else { return bad("customer") };
                x["locations"].as_array_mut().unwrap().push(l);
            }
            w.waiting.remove(i);
            count(w);
            ok(json!({}))
        }
        ("DELETE", ["v1", "pending-customers", who]) => {
            let n = w.waiting.len();
            w.waiting.retain(|x| x["externalId"] != *who);
            if w.waiting.len() == n { Answer::Json(404, message(404, "")) } else { ok(json!({})) }
        }
        ("GET", ["v1", "control4", "customers"]) => ok(json!({ "customers": w.control4 })),
        ("POST", ["v1", "control4", "customers", who, "required-action"]) => {
            if !only(body, &["projectType", "resolutionType"]) {
                return bad("action");
            }
            match w.control4.iter_mut().find(|r| r["externalAccountId"] == *who && r["requiredAction"]["type"] == body["resolutionType"]) {
                Some(r) => r["requiredAction"] = Value::Null,
                None => return bad("action"),
            }
            ok(json!({}))
        }
        ("GET", ["v1", "locations", l, "account", "required-action"]) => ok(json!({ "requiredAction": w.needs.get(*l) })),
        ("POST", ["v1", "locations", l, "account", "required-action"]) => {
            if !only(body, &["requiredActionType"]) || w.needs.get(*l).is_none_or(|n| n["type"] != body["requiredActionType"]) {
                return bad("action");
            }
            w.needs.remove(*l);
            ok(json!({}))
        }
        ("GET", ["v1", "locations", l, "account-mappings", "state"]) => ok(json!({ "state": w.states.get(*l).cloned().unwrap_or(json!("LOCATION_MAPPED")) })),
        ("GET", ["v1", "locations", _, "discovered-devices"]) => ok(json!({ "items": [{ "deviceId": "aaaaaaaaaaaaaaaaaaaaaa51", "model": "EX-OLD", "macAddress": "000FFF000051", "locationName": "Somewhere", "isClaimed": true }] })),
        ("GET", ["v1", "networking", "portconfig"]) => ok(w.ports.clone()),
        ("GET", ["v1", "switch", "poesettings"]) => ok(w.port_power.clone()),
        ("GET", ["v1", "locations", _, "device-relationships"]) => ok(json!({ "device_relationships": w.links })),
        ("GET", ["v1", "devices", "activities"]) if query("filter").replace("%3A", ":") == format!("deviceId:{SWITCH}") => ok(json!({ "items": [
            { "activityId": 1, "display": "went offline", "dateTime": "2026-01-01T03:00:00Z", "source": "DEVICE" }, { "activityId": 2, "display": "was renamed", "dateTime": "2026-01-01T04:00:00Z", "source": "USER" }] })),
        ("GET", ["v1", "devices", "activities"]) => bad("filter"),
        ("GET", ["v1", kind @ ("networking" | "power"), "activities"]) => ok(json!({ "activities": [{ "activityId": 3, "display": format!("{kind} changed"), "deviceId": SWITCH, "deviceName": "Rack Switch", "createdAt": "2026-01-01T03:00:00Z" }] })),
        ("POST", ["v1", what @ ("locations" | "devices" | "customers"), "networkclientlists"]) => {
            if !only(body, &[match *what { "locations" => "locationId", "devices" => "deviceId", _ => "customerId" }]) {
                return bad("clients");
            }
            ok(json!({ "wireless": [{ "Mac": "00:0F:FF:00:00:0A", "Mfg": "Example", "Name": "Phone", "Rssi": -55, "Source": "Hall Access Point", "Ssid": "Lake", "Int": "5GHZ" }], "wired": [{ "Mac": "00:0F:FF:00:00:08", "Mfg": "Example", "Name": "Printer", "Ip": "192.0.2.17", "Online": true }], "networkDevices": [] }))
        }
        ("GET", ["v1", "locations", "dashboard"]) => ok(json!({ "items": w.dashboard })),
        ("GET", ["v1", "customers", "counts"]) => ok(json!({ "customerCount": 2, "firmwareUpdateCount": 3, "needsAttentionCount": 1, "sharedInCount": 0, "sharedOutCount": 0, "unverifiedLocationCount": 1 })),
        ("GET", ["v2", "users", "notifications", "count"]) => ok(json!({ "count": w.unseen })),
        ("POST", ["v1", "devices", "pinghost"]) if only(body, &["deviceId", "host"]) => ok(json!({ "host": body["host"], "packetsSent": 4, "packetsReceived": if id("host").ends_with(".99") { 0 } else { 4 }, "packetLoss": 0, "rttAverage": 1.4 })),
        ("POST", ["v1", "devices", "traceroutehost"]) if only(body, &["deviceId", "host", "resolve"]) => ok(json!({ "raw": "1  192.0.2.1  1 ms\n2  198.51.100.1  9 ms\n" })),
        ("PUT", ["v1", "devices"]) => {
            let field = if body.get("name").is_some() { "name" } else { "notes" };
            if !only(body, &["deviceId", field]) {
                return bad("device");
            }
            for d in w.devices.iter_mut().filter(|d| d["deviceId"] == body["deviceId"]) {
                d[field] = body[field].clone();
            }
            ok(json!({}))
        }
        ("PUT", ["v1", "devices", "room"]) => {
            if !only(body, &["locationId", "ids", "roomId"]) {
                return bad("room");
            }
            let ids = body["ids"].as_array().cloned().unwrap_or_default();
            for d in w.devices.iter_mut().filter(|d| ids.contains(&d["deviceId"])) {
                d["roomId"] = body["roomId"].clone();
            }
            ok(json!({}))
        }
        ("PUT", ["v2", "devices", "notifications"]) => {
            if !only(body, &["ids", "enable"]) {
                return bad("bell");
            }
            let ids = body["ids"].as_array().cloned().unwrap_or_default();
            for d in w.devices.iter_mut().filter(|d| ids.contains(&d["deviceId"])) {
                d["hasNotificationsEnabled"] = body["enable"].clone();
            }
            ok(json!({}))
        }
        ("PUT", ["v1", what @ ("locations" | "customers"), "notifications"]) => {
            let key = if *what == "locations" { "locationId" } else { "customerId" };
            if !only(body, &[key, "enable"]) {
                return bad("bell");
            }
            let houses: Vec<String> = if key == "locationId" { vec![id(key)] } else { w.customers.as_array().unwrap().iter().filter(|c| c["customerId"] == body[key]).flat_map(|c| c["locations"].as_array().unwrap().iter().map(|l| l["locationId"].as_str().unwrap().to_string())).collect() };
            for h in houses {
                if let Some(p) = w.places.get_mut(&h) {
                    p["hasNotificationsEnabled"] = body["enable"].clone();
                }
            }
            ok(json!({}))
        }
        ("POST", ["v1", "devices", "webconnect"]) if only(body, &["targetDeviceId", "proxyDeviceId", "protocol", "port"]) => ok(json!({ "url": "raw://made-up.example.invalid:1234" })),
        ("PUT", ["v1", "wattbox", "alloutletsconfig"]) => {
            let sent = body["outlets"].as_array().cloned().unwrap_or_default();
            let all = w.outlet_names["outlets"].as_array_mut().unwrap();
            if !only(body, &["deviceId", "outlets"]) || sent.len() != all.len() || sent.iter().any(|o| !only(o, &["number", "name", "powerOnDelay", "outletMethod"])) {
                return bad("outlets");
            }
            for (a, b) in all.iter_mut().zip(sent) {
                for k in ["name", "powerOnDelay", "outletMethod"] {
                    a[k] = b[k].clone();
                }
            }
            ok(json!({}))
        }
        ("PUT", ["v1", "networking", "portconfig"]) => {
            for k in ["lanPorts", "wanPorts"] {
                let sent = body[k].as_array().cloned().unwrap_or_default();
                let all = w.ports[k].as_array_mut().unwrap();
                if !only(body, &["deviceId", "lanPorts", "wanPorts"]) || sent.len() != all.len() || sent.iter().any(|p| !only(p, &["name", "setSpeed", "duplex"])) {
                    return bad("ports");
                }
                for (a, b) in all.iter_mut().zip(sent) {
                    a["name"] = b["name"].clone();
                }
            }
            ok(json!({}))
        }
        ("POST", ["v1", "networking", "cycleportpower"]) if only(body, &["deviceId", "ports"]) && body["ports"].as_array().is_some_and(|p| p.len() == 1) => ok(json!({})),
        ("POST", ["v1", "moip", "rebootdevice"]) if only(body, &["deviceId"]) => ok(json!({})),
        ("POST", ["v1", "locations", "speedtest"]) if only(body, &["locationId"]) => ok(json!({ "downloadSpeed": 412.4, "uploadSpeed": 21.7, "serviceProvider": "Example Net" })),
        ("POST", ["v1", "locations", "pingtest"]) if only(body, &["locationId"]) => ok(json!({ "lan": [{ "result": 1, "host": "192.0.2.1" }], "wan": [{ "result": 17, "host": "example.com" }] })),
        ("POST", ["v1", "hub", "forgetdevice"]) if only(body, &["deviceId"]) => {
            w.devices.retain(|d| d["deviceId"] != body["deviceId"]);
            ok(json!({}))
        }
        ("GET", ["v1", "hub", "getlogs"]) => ok(json!({})),
        ("POST", ["v1", "locations", _, "relationship-sync"]) => ok(json!({})),
        ("PUT", ["v2", "users", "notifications", "ack"]) => {
            w.unseen = 0;
            ok(json!({}))
        }
        ("GET", ["v1", "accounts", "automation", _, "handoff-status"]) => ok(w.hand_off.clone()),
        ("POST", ["v1", "accounts", "automation", "handoff"]) => {
            if body["email"].is_null() || body["excludeAssist"].is_null() || w.hand_off["inviteStatus"] != "NOT_SENT" {
                return bad("handoff");
            }
            invited(w, &id("locationId"), "PENDING");
            ok(json!({}))
        }
        ("DELETE", ["v2", "accounts", "automation", "handoff"]) => {
            if !only(body, &["locationId"]) {
                return bad("handoff");
            }
            invited(w, &id("locationId"), "NOT_SENT");
            ok(json!({}))
        }
        _ => Answer::Json(404, message(404, "")),
    }
}

/// The account of the location says it, too.
fn invited(w: &mut World, location: &str, status: &str) {
    w.hand_off["inviteStatus"] = json!(status);
    let a = if made(location) { w.new_accounts.get_mut(location) } else { Some(&mut w.account) };
    if let Some(a) = a.filter(|a| a.is_object()) {
        a["inviteStatus"] = json!(status);
    }
}

/// The part of the main script that has the key.
pub fn main_script(key: &str) -> String {
    format!(r#"var x={{VITE_INTEROP_X_API_KEY:"anotherkey1anotherkey1anotherkey1anotherk",VITE_X_API_KEY:"{key}",VITE_SPLIT_AUTH_KEY:"made-up",VITE_API_URL:"https://api.ovrc.com"}};"#)
}

impl Transport for Stand {
    fn send<'a>(&'a self, host: &'a str, r: Request) -> Sent<'a> {
        Box::pin(async move {
            let body = r.body.as_ref().and_then(|b| serde_json::from_slice(b).ok().or_else(|| rest::form(b))).unwrap_or(Value::Null);
            self.asked.lock().unwrap().push(Asked { host: host.into(), method: r.method.clone(), path: r.path.clone(), headers: r.headers.clone(), body: body.clone(), at: Instant::now() });
            let slow = self.world.lock().unwrap().slow;
            if !slow.is_zero() {
                tokio::time::sleep(slow).await;
            }
            let call = format!("{} {}", r.method, r.path.trim_start_matches('/').split('?').next().unwrap_or(""));
            let lost = {
                let mut all = self.lost.lock().unwrap();
                all.iter().position(|c| c.0 == call).map(|i| all.remove(i).1)
            };
            let told = if host == crate::wire::APP { self.app(&r.path) } else { self.answer(&r, &body) };
            let (status, body) = match lost.map_or(told, |l| l.unwrap_or(Answer::Nothing)) {
                Answer::Json(s, v) => (s, v.to_string()),
                Answer::Text(s, t) => (s, t),
                Answer::Nothing => return Err(c4_core::Error::Closed("no answer".into())),
            };
            Ok(Reply { status, reason: String::new(), headers: Vec::new(), body: body.into_bytes() })
        })
    }
}

/// A password store made up in memory.
#[derive(Default)]
pub struct Drawer {
    pub has: Mutex<HashMap<String, Vec<u8>>>,
    /// Not there, or locked: it answers nothing.
    pub closed: std::sync::atomic::AtomicBool,
    /// It answers, but has no place to keep anything: reading says "nothing there".
    pub nowhere: std::sync::atomic::AtomicBool,
    /// How much one entry takes, like the one of Windows. 0: anything.
    pub most: std::sync::atomic::AtomicUsize,
}
impl Drawer {
    fn open(&self) -> Result<std::sync::MutexGuard<'_, HashMap<String, Vec<u8>>>, Closed> {
        if self.closed.load(std::sync::atomic::Ordering::SeqCst) { Err(Closed) } else { Ok(self.has.lock().unwrap()) }
    }
    /// Everything in it, as text.
    pub fn text(&self) -> String {
        self.has.lock().unwrap().iter().map(|(k, v)| format!("{k}={}\n", String::from_utf8_lossy(v))).collect()
    }
}
impl Vault for Arc<Drawer> {
    fn get(&self, entry: &str) -> Result<Option<Vec<u8>>, Closed> {
        Ok(self.open()?.get(entry).cloned())
    }
    fn set(&self, entry: &str, what: &[u8]) -> Result<(), Closed> {
        let most = self.most.load(std::sync::atomic::Ordering::SeqCst);
        if (most > 0 && what.len() > most) || self.nowhere.load(std::sync::atomic::Ordering::SeqCst) {
            return Err(Closed);
        }
        self.open()?.insert(entry.into(), what.to_vec());
        Ok(())
    }
    fn delete(&self, entry: &str) -> Result<(), Closed> {
        self.open()?.remove(entry);
        Ok(())
    }
    fn ready(&self) -> bool {
        !self.nowhere.load(std::sync::atomic::Ordering::SeqCst) && self.open().is_ok()
    }
}

/// What the program around this area would say.
#[derive(Default)]
pub struct Pretend {
    pub here: Option<Here>,
    /// The rows of `tools/backups`, instead of the real ones of this data folder.
    pub backups: Option<Vec<Value>>,
    /// The rooms of the open project.
    pub rooms: Option<Vec<String>>,
}

/// How a program with the stand-in begins.
#[derive(Clone, Copy, Default)]
pub struct Start {
    /// Somebody is signed in, and it is kept.
    pub signed_in: bool,
    /// He typed his dealer code before.
    pub dealer_code: bool,
}

/// A sign-in as it is kept.
fn signed_in() -> [(&'static str, Vec<u8>); 3] {
    let who = Who { email: Some(EMAIL.into()), password: Some(Secret::new(PASSWORD)), since: 1_767_323_045_000, stopped: None };
    let token = Token { token: Secret::new(TOKEN), key: Secret::new(APP_KEY), at: 1_767_323_045_000 };
    [(store::ACCOUNT, serde_json::to_vec(&who).expect("text")), (store::TOKEN, serde_json::to_vec(&token).expect("text")), (store::DEVICE, json!({ "device_token": DEVICE_TOKEN }).to_string().into_bytes())]
}

/// Put the stand-in in the place of OvrC, for everything that uses this context.
pub fn install(ctx: &Ctx, start: Start) -> Arc<Stand> {
    install_with(ctx, start, Arc::new(Stand::default()), Arc::default())
}

/// The same, with a stand-in and a password store that are there already: the program is opened once more.
pub fn install_with(ctx: &Ctx, start: Start, stand: Arc<Stand>, drawer: Arc<Drawer>) -> Arc<Stand> {
    let dir = ctx.config().data_dir.clone();
    if start.signed_in {
        drawer.has.lock().unwrap().extend(signed_in().map(|(k, v)| (k.to_string(), v)));
    }
    if start.dealer_code {
        crate::write_private(&dir.join("ovrc").join("settings.json"), json!({ "dealer_code": DEALER_CODE }).to_string().as_bytes()).expect("a folder for the test");
    }
    let engine = Engine::new(Way::over(stand.clone()), Store::over(Arc::new(drawer)));
    Engine::all().lock().unwrap().insert(dir, Arc::new(engine));
    stand
}

/// Say which controller is connected in the program: its common name, the name of its project and how many devices it has.
pub fn connected(ctx: &Ctx, controller: Option<(&str, &str, usize)>) {
    Engine::of(ctx).pretend.lock().unwrap().here = controller.map(|(c, p, n)| Here { common_name: c.into(), project: p.into(), devices: n, rooms: usize::from(n > 0), agents: 0, remote: false });
}
/// The rooms of its project.
pub fn project_rooms(ctx: &Ctx, names: &[&str]) {
    Engine::of(ctx).pretend.lock().unwrap().rooms = Some(names.iter().map(|n| n.to_string()).collect());
}
/// How many rooms and agents its project has.
pub fn counted(ctx: &Ctx, rooms: usize, agents: usize) {
    if let Some(h) = &mut Engine::of(ctx).pretend.lock().unwrap().here {
        (h.rooms, h.agents) = (rooms, agents);
    }
}
/// The connected controller is connected as a Remote System.
pub fn remotely(ctx: &Ctx) {
    if let Some(h) = &mut Engine::of(ctx).pretend.lock().unwrap().here {
        h.remote = true;
    }
}
/// A complete backup of the connected controller, made so many minutes ago.
pub fn backup(ctx: &Ctx, minutes: i64) {
    let made = (chrono::Local::now() - chrono::Duration::minutes(minutes)).format("%Y-%m-%dT%H:%M:%S").to_string();
    Engine::of(ctx).pretend.lock().unwrap().backups = Some(vec![json!({ "name": "example", "made": made, "origin": "this", "complete": true, "partial": false })]);
}
