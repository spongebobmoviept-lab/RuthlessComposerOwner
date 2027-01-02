//! From anywhere: customers who chose the dealer themselves at Control4 and wait for his answer.

use super::change::What;
use super::tidy::NAME;
use super::{told, Todo};
use crate::house::{rows, text};
use crate::way::Tries;
use crate::wire::{Call, Ext, Id, CUSTOMERS};
use crate::Desk;
use c4_ctx::{json, AreaError, AreaResult, Args, Value};
use std::collections::HashSet;

/// Where an accepted customer goes.
#[derive(Clone, Debug, PartialEq)]
pub enum Goes {
    Existing(Id),
    /// A name that is empty is taken from OvrC's list.
    New { first: String, last: String, display: String },
}

pub fn accept_from(a: &Args) -> AreaResult<Todo> {
    let who = a.str("who")?.trim().to_string();
    let part = |k: &str, most: usize| -> AreaResult<String> {
        let s = a.opt_str(k)?.unwrap_or("").trim().to_string();
        if s.chars().count() > most || s.chars().any(char::is_control) { Err(AreaError::bad_request(format!("\"{k}\" is too long."))) } else { Ok(s) }
    };
    let into = match a.opt_str("customer")?.map(str::trim).filter(|c| !c.is_empty()) {
        Some(c) => Goes::Existing(Id::new(c)?),
        None => Goes::New { first: part("first", 40)?, last: part("last", 40)?, display: part("display", NAME)? },
    };
    Ok(Todo::Accept { who, into, notify: a.bool_or("notify", false)? })
}

/// One who waits.
struct Waiting {
    who: Option<String>,
    first: String,
    last: String,
    location: Option<String>,
    phone: Option<String>,
    email: Option<String>,
}
impl Waiting {
    fn name(&self) -> String {
        let n = format!("{} {}", self.first, self.last).trim().to_string();
        if n.is_empty() { "Customer without a name".into() } else { n }
    }
    fn told(&self) -> Value {
        json!({ "who": self.who, "name": self.name(), "first": self.first, "last": self.last, "location": self.location, "phone": self.phone, "email": self.email })
    }
}

/// What an answer is, without anything that stands in it.
fn kind(v: &Value) -> &'static str { match v { Value::Null => "nothing", Value::Bool(_) => "yes or no", Value::Number(_) => "a number", Value::String(_) => "a text", Value::Array(_) => "a list", Value::Object(_) => "fields" } }

const NOT_THERE: &str = "This customer is not waiting any more. Nothing was sent.";

impl Desk {
    async fn waiting(&self) -> AreaResult<Vec<Waiting>> {
        // An answer that is new to the program says how it looked: the names in it, never what stands in them.
        let v = self.ask(Call::Pending, Tries::Patient).await.map_err(|t| {
            let looked = json!({ "http": t.http, "code": t.code, "answer": t.raw.0.as_deref().map(super::top_names) });
            let e = self.read_refused(t);
            if e.code == "strange_answer" { e.with_detail(looked) } else { e }
        })?;
        // Nobody waits: OvrC then says "Success" (its code 51) with no list at all, not with an empty one (seen 2027-01-01).
        let list = v.get("items").is_some() || v.get("data").is_some() || v.is_array();
        if v.is_null() || !list && v.as_object().is_some_and(|o| o.keys().all(|k| k == "message")) { return Ok(vec![]) }
        let one = |v: &Value| Waiting {
            who: text(v, "externalId"),
            first: text(v, "firstName").unwrap_or_default(),
            last: text(v, "lastName").unwrap_or_default(),
            location: text(v, "locationName"),
            phone: text(v, "phone"),
            email: text(v, "email"),
        };
        Ok(rows(&v, &["items", "data"]).map_err(|e| e.with_detail(json!({ "answer": super::top_names(&v), "kind": kind(&v), "message": crate::wire::field_names(&v["message"]), "code": v["message"]["code"].as_i64() })))?.iter().map(one).collect())
    }

    pub(super) async fn pending(&self) -> AreaResult {
        let all = self.waiting().await?;
        let says = match all.len() {
            0 => "Nobody yet.".to_string(),
            1 => "1 customer chose you.".into(),
            n => format!("{n} customers chose you."),
        };
        Ok(json!({ "at": crate::now(), "waiting": all.iter().map(Waiting::told).collect::<Vec<_>>(), "more": all.len() >= CUSTOMERS, "says": says }))
    }

    async fn one_waiting(&self, who: &str) -> AreaResult<Waiting> {
        self.waiting().await?.into_iter().find(|w| w.who.as_deref() == Some(who)).ok_or_else(|| AreaError::new(409, "not_waiting", NOT_THERE))
    }

    /// Is he off the waiting list? `None`: it could not be read.
    async fn gone_from_waiting(&self, who: &str) -> Option<bool> {
        Some(!self.waiting().await.ok()?.iter().any(|w| w.who.as_deref() == Some(who)))
    }

    pub(super) async fn accept(&self, t: &Todo, who: &str, into: &Goes, notify: bool, said: Option<String>) -> AreaResult {
        let w = self.one_waiting(who).await?;
        let before = self.all_customers(true).await?;
        let n = w.name();
        let place = w.location.clone().unwrap_or_else(|| "his house".into());
        let mut warnings = Vec::new();
        let (into, says) = match into {
            Goes::Existing(c) => {
                let c = before.list.iter().find(|x| x.id == c.as_str()).ok_or_else(|| AreaError::not_found("OvrC does not show this customer in your account."))?;
                (into.clone(), format!("Accept {n} into your customer \"{}\"? You become the dealer for {place}.", c.name))
            }
            Goes::New { first, last, display } => {
                let or = |a: &str, b: &str| if a.is_empty() { b.to_string() } else { a.to_string() };
                let (first, last) = (or(first, &w.first), or(last, &w.last));
                if first.is_empty() || last.is_empty() {
                    return Err(AreaError::bad_request("OvrC gives no whole name for this customer. Type his first and last name."));
                }
                let display = or(display, &format!("{first} {last}"));
                if display.chars().count() > NAME {
                    return Err(AreaError::bad_request(format!("OvrC shows a customer with {NAME} letters at most. Give a shorter \"display\".")));
                }
                if before.list.iter().any(|c| c.name.trim().eq_ignore_ascii_case(&display)) {
                    warnings.push("You have a customer with this name already. You can accept him into that one instead.".into());
                }
                let says = format!("Accept {n} as the new customer \"{display}\"? You become the dealer for {place}. OvrC's notifications to you about him: {}.", if notify { "on" } else { "off" });
                (Goes::New { first, last, display }, says)
            }
        };
        self.asked(t, &said, &n, &says, warnings, None)?;
        let _busy = self.begin(who)?;
        let r = self.prepared(What::Accept { who: who.into(), into: into.clone(), notify })?;
        let went = self.send(r).await?;
        // Two reads prove it: he is off the waiting list, and there is something new on the list of customers.
        let off = self.gone_from_waiting(who).await;
        let after = self.all_customers(true).await.ok();
        let customers: HashSet<&str> = before.list.iter().map(|c| c.id.as_str()).collect();
        let places: HashSet<&str> = before.list.iter().flat_map(|c| &c.locations).map(|l| l.id.as_str()).collect();
        let new = after.as_ref().and_then(|a| {
            a.list.iter().find_map(|c| {
                let fits = match &into {
                    Goes::Existing(id) => c.id == id.as_str(),
                    Goes::New { .. } => !customers.contains(c.id.as_str()),
                };
                let l = c.locations.iter().find(|l| !places.contains(l.id.as_str()));
                (fits && (l.is_some() || matches!(into, Goes::New { .. }))).then_some((c, l))
            })
        });
        let done = match (off, &after, new) {
            (Some(true), Some(_), Some(_)) => Some(true),
            (Some(false), _, _) => Some(false),
            (_, Some(_), None) => Some(false),
            _ => None,
        };
        let says = match (done, off) {
            (Some(true), _) => "Done. He is on your list.",
            (Some(false), Some(true)) => "He is off the waiting list, but not on your list yet. Look again in a minute.",
            (Some(false), _) => "He is still waiting. Look again in a minute, before you try it a second time.",
            _ => "It is not known whether it took: your lists could not be read afterwards.",
        };
        let more = json!({
            "who": who,
            "customer": new.map(|(c, _)| json!({ "id": c.id, "name": c.name })),
            "location": new.and_then(|(_, l)| l).map(|l| json!({ "id": l.id, "name": l.name })),
        });
        Ok(told(&went, done, says, more))
    }

    pub(super) async fn deny(&self, t: &Todo, who: &str, said: Option<String>) -> AreaResult {
        let w = self.one_waiting(who).await?;
        let ext = Ext::new(who)?;
        let n = w.name();
        let says = format!("Decline {n}? He gets a mail that he has to choose another dealer. You can't take that back.");
        self.asked(t, &said, &n, &says, Vec::new(), Some(n.clone()))?;
        let _busy = self.begin(who)?;
        let r = self.prepared(What::Deny(ext))?;
        let went = self.send(r).await?;
        let done = self.gone_from_waiting(who).await;
        let says = match done {
            Some(true) => "Done. He is off the waiting list.",
            Some(false) => "He is still on the waiting list. Look again in a minute, before you try it a second time.",
            None => "It is not known whether it took: the waiting list could not be read afterwards.",
        };
        Ok(told(&went, done, says, json!({ "who": who, "name": n })))
    }
}
