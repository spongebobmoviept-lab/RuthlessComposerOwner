//! # c4-core
//!
//! An independent, async client for a Control4 Director: the `c4soap` protocol over mutual
//! TLS, with no Control4 software in the loop. A Rust port of the verified Python client
//! `engine/c4director.py`; request bytes are identical (see `tests/python_parity.rs`).
//!
//! ```no_run
//! use c4_core::{Director, Identity};
//!
//! # async fn demo() -> c4_core::Result<()> {
//! let identity = Identity::new("/path/client-cert.pem", "/path/client-key.pem");
//! let director = Director::connect("192.0.2.10", c4_core::DIRECTOR_PORT, &identity).await?;
//!
//! let info = director.director_info().await?;
//! println!("{}", c4_core::decode::director_info(&info.root).name);
//!
//! let mut events = director.events();
//! director.enable_events().await?;
//! let first = events.recv().await.unwrap();
//! println!("{}", first.name);
//! # Ok(()) }
//! ```
//!
//! ## The rule that matters
//!
//! A reply with `result="1"` is **not** success. Faults carry it too, and the Director
//! acknowledges methods and parameter names it then ignores. So:
//!
//! - use [`Response::ok`] / [`Response::fault`] / [`Response::check`], never `result` alone;
//! - after a write, read the change back;
//! - never invent a wire parameter name. Use the typed helpers, or shapes you have confirmed.

#![warn(missing_docs)]

pub mod agentcmd;
pub mod agents;
mod api;
pub mod catalog;
#[cfg(feature = "cloud")]
pub mod cloud;
pub mod decode;
pub mod discovery;
mod director;
pub mod drivers;
mod error;
pub mod guard;
pub mod http;
#[cfg(feature = "owner")]
pub mod identity;
pub mod line;
pub mod net;
pub mod payload;
pub mod place;
pub mod program;
pub mod redact;
mod response;
pub mod rest;
pub mod session;
mod sysman;
mod tree;
pub mod trust;
pub mod wire;
pub mod xml;
pub mod zigbee;

pub use api::{add_device_param, ids_xml, mend_export, project_of_upload, CodeItemSpec};
pub use director::{ConnectOptions, Director, Identity, Stats, open_locked};
pub use error::{Error, Result};
pub use payload::{
    agent_command, build_schedule_entry, building_item_data, cmd_param, cmd_payload, device_command, floor_item_data,
    item_type, new_tag, room_item_data, scene_activate, simple_command, site_item_data, var_assign, var_condition,
    variable_type, CodeItemType, ScheduleEntry, SCHEDULER_AGENT, SCHED_CLOCK, SCHED_DAILY, SCHED_MONTHLY, SCHED_ONCE,
    SCHED_SUNRISE, SCHED_SUNSET, SCHED_WEEKLY, SCHED_YEARLY,
};
pub use response::{Event, Response};
pub use rest::ControllerRest;
pub use session::{Connector, Scope, Session, SessionOptions, SessionState};
pub use tree::{Mark, Tree};
pub use sysman::{sysman_query, SYSMAN_PORT};
pub use wire::{build_request, build_request_with, FrameBuffer, Param, RequestOptions, DIRECTOR_PORT, NUL};
pub use xml::{esc, unescape, Element, XmlError};
