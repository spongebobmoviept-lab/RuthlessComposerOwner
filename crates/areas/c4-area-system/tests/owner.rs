#![cfg(feature = "owner")]
//! Owner mode on a real controller: probe, patch, probe, unpatch, probe — with a certificate this
//! run makes for itself, in a settings folder of its own. Off unless asked for:
//!
//! ```text
//! C4_HOST=.. C4_CERT=.. C4_KEY=.. cargo test -p c4-area-system --test owner -- --ignored --nocapture
//! ```
//!
//! It puts the controller back as it found it: the patch keeps a copy of every file it touches,
//! and unpatch restores it and reads it back before the copy is dropped.

use c4_area_system::dispatch;
use c4_ctx::{json, Ctx, Value};

async fn op(ctx: &Ctx, op: &str, args: Value) -> Value {
    match Box::pin(dispatch(op, args, ctx)).await {
        Ok(v) => v,
        Err(e) => panic!("{op}: {} {}", e.code, e.message),
    }
}

fn ours(v: &Value) -> bool {
    v["files"].as_array().into_iter().flatten().any(|f| f["ours"] == json!(true))
}

/// The driver whose Lua runs the commands, when one is named (`C4_LUA_DRIVER`); otherwise the op
/// picks the first that takes it.
fn driver_args() -> Value {
    match std::env::var("C4_LUA_DRIVER").ok().and_then(|v| v.parse::<i64>().ok()) {
        Some(id) => json!({ "driver": id }),
        None => json!({}),
    }
}

#[tokio::test]
#[ignore]
async fn a_patch_is_put_in_read_back_and_taken_out() {
    // A certificate of this run's own, in a settings folder of its own: nothing that is on this
    // computer already is used, and nothing of it is left behind.
    let dir = std::env::temp_dir().join(format!("owner-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    // Safe here: this test is the only one in the file, and nothing else reads the variable.
    unsafe { std::env::set_var("C4COMPOSER_CONFIG_DIR", &dir) };
    let ctx = Ctx::from_env();

    // 1. Before: none of ours, and the controller refuses a connection with our certificate.
    let mut before = op(&ctx, "probe", driver_args()).await;
    // A run that was cut short can leave the patch in. Then it is taken out first, as the button would.
    if ours(&before) {
        let out = op(&ctx, "unpatch", driver_args()).await;
        println!("leftover unpatch: {out}");
        before = op(&ctx, "probe", driver_args()).await;
    }
    println!("before: {before}");
    assert!(!ours(&before), "our authority is in the controller already: {before}");
    assert_eq!(before["connection"]["refused"], json!(true), "{before}");
    let trust = before["files"].as_array().unwrap().iter().find(|f| f["exists"] == json!(true)).expect("a trust file").clone();
    println!("trust file: {trust}");

    // 2. What would be done, and then the doing.
    let mut plan_args = driver_args();
    plan_args["dry_run"] = json!(true);
    let plan = op(&ctx, "patch", plan_args).await;
    println!("plan: {plan}");
    assert!(plan["would_add_to"].as_array().is_some_and(|a| !a.is_empty()), "{plan}");
    let done = op(&ctx, "patch", driver_args()).await;
    println!("patch: {done}");
    assert_eq!(done["worked"], json!(true), "{done}");
    assert_eq!(done["connection"]["taken"], json!(true), "{done}");
    // Every file that was touched: one certificate more, and exactly our authority's bytes added.
    let add = done["identity"]["authority_bytes"].as_i64().unwrap_or(0) + 2;
    for f in done["files"].as_array().into_iter().flatten() {
        assert_eq!(f["certs_after"].as_i64(), f["certs_before"].as_i64().map(|n| n + 1), "{done}");
        assert_eq!(f["bytes_after"].as_i64().unwrap_or(0) - f["bytes_before"].as_i64().unwrap_or(0), add, "{done}");
    }

    // 3. And now it says so.
    let patched = op(&ctx, "probe", driver_args()).await;
    println!("patched: {patched}");
    assert_eq!(patched["patched"], json!(true), "{patched}");
    assert_eq!(patched["connection"]["taken"], json!(true), "{patched}");

    // 4. Out again, and refused again; the file back exactly as it was. The Director forgets a
    //    removed authority by itself, but not at once: it is waited for, up to two minutes.
    let out = op(&ctx, "unpatch", driver_args()).await;
    println!("unpatch: {out}");
    assert_eq!(out["worked"], json!(true), "{out}");
    let mut end = op(&ctx, "probe", driver_args()).await;
    let started = std::time::Instant::now();
    while started.elapsed() < std::time::Duration::from_secs(120)
        && (end["patched"] == json!(true) || end["connection"]["taken"] == json!(true))
    {
        tokio::time::sleep(std::time::Duration::from_secs(3)).await;
        end = op(&ctx, "probe", driver_args()).await;
    }
    println!("end: {end}");
    assert_eq!(end["patched"], json!(false), "{end}");
    assert_eq!(end["connection"]["refused"], json!(true), "{end}");
    let now = end["files"].as_array().unwrap().iter().find(|f| f["path"] == trust["path"]).expect("the same file").clone();
    assert_eq!(now["certs"], trust["certs"], "{end}");
    assert_eq!(now["bytes"], trust["bytes"], "{end}");

    ctx.disconnect().await;
    let _ = std::fs::remove_dir_all(&dir);
}
