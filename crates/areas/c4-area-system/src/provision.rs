//! Owner mode on a controller: whether it takes this program's own certificate, putting the
//! program's authority into its trust, and taking it out again.
//!
//! A client certificate is only taken when its authority is in the controller's list. The list is
//! one or more PEM files; on OS 4 they live under `/opt/control4`, on OS 3 under `/etc/openvpn`.
//! The Director reads them while it runs (proven on an EA1 with 3.4.3: appended, a connection with
//! our certificate was taken at once; restored, it was refused again), so no restart is needed.
//!
//! Everything is done by one shell script per step, run through the Lua of a driver on the
//! controller (a dealer-certificate session is root there). Every step reads the file back and
//! compares counts and bytes before it says it worked; a file that does not match is put back from
//! the copy kept beside it. `probe` only reads.

use std::path::PathBuf;

use c4_ctx::c4_core::{cloud, decode, identity, Director, DIRECTOR_PORT};
use c4_ctx::{json, AreaError, AreaResult, Args, Ctx, Value};

/// Files in which a controller keeps the authorities it checks client certificates against:
/// OS 4 first, OS 3 second. `probe` says which exist.
const TRUST_FILES: &[&str] = &[
    "/opt/control4/etc/ssl/certs/clientca-prod.pem",
    "/etc/openvpn/clientca-prod.pem",
];
/// The web service's own list, kept in step with the others (JWTs and the app's calls).
const API_FILES: &[&str] = &["/opt/control4/etc/ssl/certs/api.pem", "/etc/openvpn/api.pem"];

/// Where this program keeps its identity: beside the sign-in, in the settings folder.
fn folder() -> PathBuf {
    identity::folder(&cloud::config_dir())
}

/// A few characters from the first line of the authority's base64 body: enough to find it in a
/// controller's file with `grep` (one line, so it is always found), nothing like enough to rebuild
/// it.
fn marker(ca_pem: &str) -> AreaResult<String> {
    let body: String = ca_pem
        .lines()
        .filter(|l| !l.starts_with("-----"))
        .flat_map(|l| l.chars())
        .filter(|c| !c.is_whitespace())
        .collect();
    // The first base64 line is 64 characters in every PEM written by this program; 4..52 sits
    // inside it whatever the line length is.
    if body.len() < 120 {
        return Err(AreaError::internal("The program's authority is too short to mark."));
    }
    Ok(body[4..52].to_string())
}

/// The list of files, as the shell needs it.
fn file_list() -> String {
    TRUST_FILES
        .iter()
        .chain(API_FILES.iter())
        .map(|f| format!("\"{f}\""))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Read-only: for every file, whether it exists, how many certificates it has, how many bytes,
/// and whether the program's authority is already in it. Then the kernel and the build name.
fn probe_script(marker: &str) -> String {
    format!(
        r#"for f in {files}; do
  if [ -f "$f" ]; then
    echo "$f $(grep -c BEGIN "$f") $(wc -c < "$f") $(grep -Fc '{marker}' "$f")"
  else
    echo "$f - - -"
  fi
done
echo "kernel $(uname -r)"
if [ -f /etc/version ]; then echo "build $(head -c 120 /etc/version | tr '\n' ' ')"; fi
exit 0"#,
        files = file_list(),
    )
}

/// Append the authority to every trust file that exists (a copy is kept beside it first) and read
/// each back: one more certificate than before, and exactly our authority's length added (a
/// newline, then the text). Anything else is put back from the copy.
fn patch_script(ca_pem: &str, marker: &str) -> String {
    // A blank line, then the authority as it is, then the newline `echo` adds: two lines break
    // nothing and make the length the same whether the file ended with one or not.
    let add = ca_pem.len() + 2;
    format!(
        r#"CA='{ca_pem}'
ADD={add}
for f in {files}; do
  [ -f "$f" ] || continue
  if grep -Fq '{marker}' "$f"; then echo "have $f"; continue; fi
  n0=$(grep -c BEGIN "$f"); b0=$(wc -c < "$f")
  cp -p "$f" "$f.owner.bak" 2>/dev/null || {{ echo "nobackup $f"; continue; }}
  echo >> "$f"
  echo "$CA" >> "$f"
  n1=$(grep -c BEGIN "$f"); b1=$(wc -c < "$f")
  if [ "$n1" -eq "$((n0 + 1))" ] && [ "$b1" -eq "$((b0 + ADD))" ]; then
    echo "patched $f $n0 $n1 $b0 $b1"
  else
    cp -p "$f.owner.bak" "$f"
    echo "rolled_back $f $n0 $n1 $b0 $b1"
  fi
done
exit 0"#,
        ca_pem = ca_pem,
        add = add,
        files = file_list(),
        marker = marker,
    )
}

/// Take our authority back out of every trust file. Where a copy is kept beside the file, put it
/// back and read it back against the copy (count and bytes), then drop the copy. Where the copy is
/// gone but our authority is still in the file, strip out the one certificate that holds our marker
/// and read back: our marker gone, one certificate fewer. Either way the file is proven before the
/// line is printed, and `done` is always printed so an already-clean controller is not mistaken for
/// a driver that did nothing.
fn unpatch_script(marker: &str) -> String {
    let strip = STRIP_AWK.replace("@@MARK@@", marker);
    format!(
        r#"for f in {files}; do
  if [ -f "$f.owner.bak" ]; then
    bn=$(grep -c BEGIN "$f.owner.bak"); bb=$(wc -c < "$f.owner.bak")
    cp -p "$f.owner.bak" "$f" 2>/dev/null || {{ echo "nocopy $f"; continue; }}
    n1=$(grep -c BEGIN "$f"); b1=$(wc -c < "$f")
    if [ "$n1" -eq "$bn" ] && [ "$b1" -eq "$bb" ]; then
      rm -f "$f.owner.bak"
      echo "restored $f $n1 $b1"
    else
      cp -p "$f.owner.bak" "$f"
      echo "mismatch $f $n1 $b1"
    fi
  elif [ -f "$f" ] && grep -Fq '{marker}' "$f"; then
    n0=$(grep -c BEGIN "$f")
    {strip} "$f" > "$f.owner.new" 2>/dev/null || {{ echo "noawk $f"; continue; }}
    n1=$(grep -c BEGIN "$f.owner.new"); m1=$(grep -Fc '{marker}' "$f.owner.new")
    if [ "$m1" -eq 0 ] && [ "$n1" -eq "$((n0 - 1))" ]; then
      cp -p "$f.owner.new" "$f" && rm -f "$f.owner.new"
      echo "stripped $f $n0 $n1"
    else
      rm -f "$f.owner.new"
      echo "strip_failed $f $n0 $n1"
    fi
  fi
done
echo "done"
exit 0"#,
        files = file_list(),
        marker = marker,
        strip = strip,
    )
}

/// The script, wrapped for a driver's Lua: written to a temporary file, run by `sh`, both
/// streams returned. Longer than a Lua tab easily takes, so it goes through a file.
fn wrapped(script: &str) -> String {
    format!(
        r#"local s = [==[{script}]==]
local h = io.open('/tmp/owner-op.sh', 'w')
if not h then print('no temporary file') return end
h:write(s)
h:close()
local p = io.popen('sh /tmp/owner-op.sh 2>&1')
if not p then print('no shell') return end
local d = p:read([[*a]])
p:close()
if os.remove then os.remove('/tmp/owner-op.sh') end
if d then print(d) end"#,
        script = script,
    )
}

/// The marker goes into this awk by `-v`, so nothing in the certificate is taken as a pattern. It
/// copies every certificate block through except the one that holds our marker, and leaves every
/// other line (the blank lines between blocks) as it is.
const STRIP_AWK: &str = r#"awk -v m='@@MARK@@' '/-----BEGIN CERTIFICATE-----/{b=$0 ORS;c=1;next} c{b=b $0 ORS;if($0 ~ /-----END CERTIFICATE-----/){if(index(b,m)==0)printf "%s",b;c=0;b=""};next} {print}'"#;

/// Read-only: for every file, whether a copy is kept beside it (`bak`) and whether our authority is
/// in it (`ours`). `unpatch` restores from the copy where there is one, and strips our authority out
/// where there is not.
fn plan_script(marker: &str) -> String {
    format!(
        r#"for f in {files}; do
  bak=no; ours=no
  [ -f "$f.owner.bak" ] && bak=yes
  [ -f "$f" ] && grep -Fq '{marker}' "$f" && ours=yes
  echo "plan $f $bak $ours"
done
exit 0"#,
        files = file_list(),
        marker = marker,
    )
}

/// The drivers on the controller that are worth trying, Control4's own Lua drivers first.
async fn candidates(ctx: &Ctx) -> AreaResult<Vec<i64>> {
    let items = crate::items(ctx).await?;
    let defs = crate::model::Defs::new(&items);
    let mut lua = Vec::new();
    let mut rest = Vec::new();
    for n in items.all() {
        if n.item_type != c4_ctx::c4_core::item_type::DRIVER {
            continue;
        }
        let control = defs
            .of(n)
            .and_then(|d| d.find_text("control"))
            .unwrap_or("")
            .trim()
            .to_string();
        if control == "lua_gen" {
            lua.push(n.id);
        } else {
            rest.push(n.id);
        }
    }
    lua.extend(rest);
    Ok(lua)
}

/// Run a script in a driver's Lua and return the driver and what it printed. The first driver
/// that takes the Lua is used; when one is named, only that one. A driver that refuses says why.
async fn run(ctx: &Ctx, code: &str, wanted: Option<i64>) -> AreaResult<(i64, String)> {
    let tried: Vec<i64> = match wanted {
        Some(id) => vec![id],
        None => candidates(ctx).await?.into_iter().take(6).collect(),
    };
    if tried.is_empty() {
        return Err(AreaError::unsupported(
            "The project has no driver whose Lua can run the commands; add a Lua driver (Control4's own) and try again.",
        ));
    }
    let mut said = Vec::new();
    for id in tried {
        match crate::write::run_lua(ctx, id, code).await {
            Ok(out) => {
                // `run_lua` answers with one text; the other door answers with lines. Both are read.
                let text = match out.get("output") {
                    Some(Value::String(s)) => s.clone(),
                    Some(Value::Array(a)) => a
                        .iter()
                        .filter_map(Value::as_str)
                        .flat_map(str::lines)
                        .map(str::trim)
                        .filter(|l| !l.is_empty())
                        .collect::<Vec<_>>()
                        .join("\n"),
                    _ => String::new(),
                };
                // A maker's lock drops the code without a word: nothing printed is nothing done.
                if text.trim().is_empty() {
                    said.push(format!("{id}: nothing printed"));
                    continue;
                }
                return Ok((id, text));
            }
            Err(e) => said.push(format!("{id}: {e}")),
        }
    }
    Err(AreaError::unsupported(format!(
        "No driver took the Lua: {}",
        said.join("; ")
    )))
}

/// Whether the controller now takes a connection with this program's own certificate: a second,
/// short-lived connection beside the open one, so the open one is not touched. The Director reads
/// the trust files while it runs but does not forget a removed authority at once (measured on 3.4.3:
/// taken one second after the file was put back, refused about a minute later), so `want` says what
/// is waited for: `Some(true)` until it is taken, `Some(false)` until it is refused, `None` once.
async fn takes_our_certificate(host: Option<&str>, tries: usize, want: Option<bool>) -> Value {
    let Some(host) = host else {
        return json!({ "tested": false, "why": "not connected to a controller" });
    };
    let id = match identity::client(&folder()) {
        Ok(id) => id,
        Err(e) => return json!({ "tested": false, "why": format!("no certificate on this computer: {e}") }),
    };
    let mut last = json!({ "tested": false });
    for attempt in 1..=tries.max(1) {
        last = one_attempt(host, &id).await;
        let taken = last["taken"] == json!(true);
        if want.is_none_or(|w| taken == w) {
            break;
        }
        if attempt < tries.max(1) {
            tokio::time::sleep(std::time::Duration::from_millis(1200)).await;
        }
    }
    last
}

/// One connection with our own certificate, and what came of it. A reply is the proof: a handshake
/// alone is not, because a controller that does not take the certificate can finish it and then
/// refuse the first reading.
async fn one_attempt(host: &str, id: &c4_ctx::c4_core::Identity) -> Value {
    let started = std::time::Instant::now();
    match Director::connect(host, DIRECTOR_PORT, id).await {
        Ok(director) => match director.director_info().await {
            Ok(info) => json!({
                "tested": true,
                "taken": true,
                "director": decode::director_info(&info.root).name,
                "ms": started.elapsed().as_millis() as u64,
            }),
            Err(e) => {
                let text = e.to_string();
                json!({
                    "tested": true,
                    "taken": false,
                    "refused": text.contains("unknown ca"),
                    "error": text,
                    "ms": started.elapsed().as_millis() as u64,
                })
            }
        },
        Err(e) => {
            let text = e.to_string();
            json!({
                "tested": true,
                "taken": false,
                "refused": text.contains("unknown ca"),
                "error": text,
                "ms": started.elapsed().as_millis() as u64,
            })
        }
    }
}

/// `file certs bytes ours` (or `file - - -`) lines, as rows.
fn file_rows(text: &str) -> Vec<Value> {
    text.lines()
        .filter(|l| l.starts_with('/'))
        .map(|l| {
            let mut it = l.split(' ');
            let path = it.next().unwrap_or("");
            let certs = it.next().and_then(|v| v.parse::<i64>().ok());
            let bytes = it.next().and_then(|v| v.parse::<i64>().ok());
            let ours = it.next().and_then(|v| v.parse::<i64>().ok()).is_some_and(|n| n > 0);
            json!({ "path": path, "exists": certs.is_some(), "certs": certs, "bytes": bytes, "ours": ours })
        })
        .collect()
}

/// `word file a b c d` lines, as rows: what the script did with one file.
fn did_rows(text: &str) -> Vec<Value> {
    text.lines()
        .filter(|l| !l.starts_with("kernel ") && !l.starts_with("build ") && *l != "done")
        .filter_map(|l| {
            let mut it = l.split(' ');
            let did = it.next()?;
            let path = it.next().unwrap_or("").to_string();
            let nums: Vec<i64> = it.filter_map(|v| v.parse::<i64>().ok()).collect();
            let mut row = json!({ "path": path, "did": did });
            if nums.len() >= 4 {
                row["certs_before"] = json!(nums[0]);
                row["certs_after"] = json!(nums[1]);
                row["bytes_before"] = json!(nums[2]);
                row["bytes_after"] = json!(nums[3]);
            } else if nums.len() == 2 {
                row["certs"] = json!(nums[0]);
                row["bytes"] = json!(nums[1]);
            }
            Some(row)
        })
        .collect()
}

/// A kernel and build line out of what the controller said, for the record.
fn about(text: &str) -> Value {
    let mut out = json!({});
    for l in text.lines() {
        if let Some(v) = l.strip_prefix("kernel ") {
            out["kernel"] = json!(v.trim());
        }
        if let Some(v) = l.strip_prefix("build ") {
            out["build"] = json!(v.trim());
        }
    }
    out
}

/// `probe`: what the controller has, whether our authority is in it, and whether a connection
/// with our own certificate is taken. Reads; changes nothing.
pub async fn probe(ctx: &Ctx, args: &Args) -> AreaResult {
    let wanted = args.opt_i64("driver")?;
    let folder = folder();
    // The program makes its certificate on first run, as it does when the window starts: without
    // one there is nothing to look for and nothing to try the connection with.
    let made = identity::ensure(&folder).unwrap_or(false);
    let has_identity = identity::is_there(&folder);
    let (mark, fingerprints) = if has_identity {
        let ca = identity::ca_pem(&folder).map_err(|e| AreaError::internal(format!("Our authority: {e}")))?;
        (
            marker(&ca)?,
            json!({
                "present": true,
                "made_now": made,
                "ca_fingerprint": identity::ca_fingerprint(&folder).ok(),
                "client_fingerprint": identity::client_fingerprint(&folder).ok(),
            }),
        )
    } else {
        ("@@no-identity@@".to_string(), json!({ "present": false }))
    };
    let (driver, text) = run(ctx, &wrapped(&probe_script(&mark)), wanted).await?;
    let files = file_rows(&text);
    let patched = files.iter().any(|f| f["ours"] == json!(true));
    let host = ctx.status().get("host").and_then(Value::as_str).map(str::to_string);
    let connection = if has_identity {
        takes_our_certificate(host.as_deref(), 1, None).await
    } else {
        json!({ "tested": false, "why": "no certificate on this computer yet" })
    };
    Ok(json!({
        "host": host,
        "driver": driver,
        "identity": fingerprints,
        "files": files,
        "patched": patched,
        "connection": connection,
        "controller": about(&text),
        "said": text,
    }))
}

/// `patch`: put our authority into every trust file that exists, read every file back, and try a
/// connection with our own certificate. A copy of each file is kept beside it for `unpatch`.
pub async fn patch(ctx: &Ctx, args: &Args) -> AreaResult {
    let dry_run = args.bool_or("dry_run", false)?;
    let wanted = args.opt_i64("driver")?;
    let folder = folder();
    let made = identity::ensure(&folder).map_err(|e| AreaError::internal(format!("Our identity: {e}")))?;
    let ca = identity::ca_pem(&folder).map_err(|e| AreaError::internal(format!("Our authority: {e}")))?;
    let mark = marker(&ca)?;
    let fingerprints = json!({
        "made_now": made,
        "ca_fingerprint": identity::ca_fingerprint(&folder).ok(),
        "client_fingerprint": identity::client_fingerprint(&folder).ok(),
        "authority_bytes": ca.len(),
    });
    if dry_run {
        let (driver, text) = run(ctx, &wrapped(&probe_script(&mark)), wanted).await?;
        let files = file_rows(&text);
        let would_add_to: Vec<&str> = files
            .iter()
            .filter(|f| f["exists"] == json!(true) && f["ours"] == json!(false))
            .filter_map(|f| f["path"].as_str())
            .collect();
        let already_have: Vec<&str> = files
            .iter()
            .filter(|f| f["ours"] == json!(true))
            .filter_map(|f| f["path"].as_str())
            .collect();
        return Ok(json!({
            "dry_run": true,
            "host": ctx.status().get("host").cloned(),
            "driver": driver,
            "identity": fingerprints,
            "would_add_to": would_add_to,
            "already_have": already_have,
            "files": files,
        }));
    }
    let (driver, text) = run(ctx, &wrapped(&patch_script(&ca, &mark)), wanted).await?;
    let did = did_rows(&text);
    let host = ctx.status().get("host").and_then(Value::as_str).map(str::to_string);
    let connection = takes_our_certificate(host.as_deref(), 3, Some(true)).await;
    let worked = !did.is_empty()
        && did
            .iter()
            .all(|r| matches!(r["did"].as_str(), Some("patched" | "have")));
    Ok(json!({
        "host": host,
        "driver": driver,
        "identity": fingerprints,
        "files": did,
        "worked": worked,
        "connection": connection,
        "controller": about(&text),
    }))
}

/// `unpatch`: take this program's authority back out. Each trust file is restored from the copy
/// kept beside it, or, when that copy is gone, our certificate is stripped out of it by its marker.
/// Then a connection with our own certificate is tried: it should now be refused.
pub async fn unpatch(ctx: &Ctx, args: &Args) -> AreaResult {
    let dry_run = args.bool_or("dry_run", false)?;
    let wanted = args.opt_i64("driver")?;
    let folder = folder();
    let ca = identity::ca_pem(&folder).map_err(|e| AreaError::internal(format!("Our authority: {e}")))?;
    let mark = marker(&ca)?;
    if dry_run {
        let (driver, text) = run(ctx, &wrapped(&plan_script(&mark)), wanted).await?;
        let mut would_restore: Vec<Value> = Vec::new();
        let mut would_strip: Vec<Value> = Vec::new();
        for l in text.lines() {
            let p: Vec<&str> = l.split(' ').collect();
            if p.first() == Some(&"plan") && p.len() >= 4 {
                if p[2] == "yes" {
                    would_restore.push(json!(p[1]));
                } else if p[3] == "yes" {
                    would_strip.push(json!(p[1]));
                }
            }
        }
        return Ok(json!({
            "dry_run": true,
            "host": ctx.status().get("host").cloned(),
            "driver": driver,
            "would_restore": would_restore,
            "would_strip": would_strip,
        }));
    }
    let (driver, text) = run(ctx, &wrapped(&unpatch_script(&mark)), wanted).await?;
    let did = did_rows(&text);
    let host = ctx.status().get("host").and_then(Value::as_str).map(str::to_string);
    // The Director keeps a removed authority in memory for a while: up to ten seconds of tries.
    let connection = takes_our_certificate(host.as_deref(), 8, Some(false)).await;
    // Restored and stripped both mean it is out; an empty list means there was nothing of ours left.
    let worked = did
        .iter()
        .all(|r| matches!(r["did"].as_str(), Some("restored" | "stripped")));
    Ok(json!({
        "host": host,
        "driver": driver,
        "files": did,
        "worked": worked,
        "connection": connection,
        "controller": about(&text),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    const CA: &str = "-----BEGIN CERTIFICATE-----\nMIIBhTCCASugAwIBAgIUZt7VbYw0t1m3uQ9mJp2n3oPq4RswCgYIKoZIzj0EAwIwHjEcMBoGA1UE\nAwwTUnV0aGxlc3MgQ29tcG9zZXIwHhcNMjYwMTAxMDAwMDAwWhcNMzYwMTAxMDAwMDAwWjAeMRww\nGgYDVQQDDBNSdXRobGVzcyBDb21wb3NlcjBZMBMGByqGSM49AgEGCCqGSM49AwEHA0IABJ0a\n-----END CERTIFICATE-----\n";

    #[test]
    fn the_mark_is_inside_the_authority_and_neither_header_nor_short() {
        let m = marker(CA).unwrap();
        assert_eq!(m.len(), 48);
        assert!(!m.contains('-'));
        // Inside the first line of base64: `grep` looks line by line, so a mark across two lines
        // would never be found in a controller's file.
        let body: String = CA
            .lines()
            .filter(|l| !l.starts_with("-----"))
            .flat_map(|l| l.chars())
            .filter(|c| !c.is_whitespace())
            .collect();
        assert!(body.contains(&m));
        assert!(body[..64].contains(&m), "the mark crosses the first line's end");
        assert!(marker("-----BEGIN CERTIFICATE-----\nAAAA\n-----END CERTIFICATE-----\n").is_err());
    }

    #[test]
    fn both_os_paths_are_in_every_script() {
        let m = marker(CA).unwrap();
        for s in [
            probe_script(&m),
            patch_script(CA, &m),
            unpatch_script(&m),
            plan_script(&m),
        ] {
            assert!(s.contains("/opt/control4/etc/ssl/certs/clientca-prod.pem"));
            assert!(s.contains("/etc/openvpn/clientca-prod.pem"));
        }
    }

    #[test]
    fn the_patch_writes_the_authority_as_it_is_and_expects_its_length() {
        let m = marker(CA).unwrap();
        let s = patch_script(CA, &m);
        assert!(s.contains(&format!("ADD={}", CA.len() + 2)));
        assert!(s.contains("-----BEGIN CERTIFICATE-----"));
        assert!(s.contains(&m));
        assert!(s.contains("$f.owner.bak"));
        // One more certificate, and exactly our length added; otherwise back from the copy.
        assert!(s.contains(r#"[ "$n1" -eq "$((n0 + 1))" ]"#));
        assert!(s.contains(r#"[ "$b1" -eq "$((b0 + ADD))" ]"#));
        assert!(s.contains("rolled_back"));
    }

    #[test]
    fn the_unpatch_drops_the_copy_only_after_it_reads_back() {
        let m = marker(CA).unwrap();
        let s = unpatch_script(&m);
        let back = s.find(r#"cp -p "$f.owner.bak" "$f""#).unwrap();
        let read = s.find(r#"n1=$(grep -c BEGIN "$f")"#).unwrap();
        let drop = s.find(r#"rm -f "$f.owner.bak""#).unwrap();
        assert!(back < read && read < drop);
        assert!(s.contains("mismatch"));
    }

    #[test]
    fn the_lua_wrapper_runs_a_file_through_sh_and_keeps_both_streams() {
        let w = wrapped("echo hi");
        assert!(w.starts_with("local s = [==[echo hi]==]"));
        assert!(w.contains("sh /tmp/owner-op.sh 2>&1"));
        assert!(w.contains("p:read([[*a]])"));
        assert!(w.contains("if os.remove then os.remove('/tmp/owner-op.sh') end"));
    }

    #[test]
    fn what_the_controller_said_is_read_as_rows() {
        let text = "/opt/control4/etc/ssl/certs/clientca-prod.pem 4 5816 1\n/etc/openvpn/clientca-prod.pem - - -\nkernel 4.3.0\nbuild 3.4.3.741643-res";
        let rows = file_rows(text);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0]["certs"], json!(4));
        assert_eq!(rows[0]["ours"], json!(true));
        assert_eq!(rows[1]["exists"], json!(false));
        assert_eq!(about(text)["kernel"], json!("4.3.0"));

        let did = did_rows(
            "patched /etc/openvpn/clientca-prod.pem 3 4 4388 5817\nrestored /etc/openvpn/clientca-prod.pem 3 4388",
        );
        assert_eq!(did.len(), 2);
        assert_eq!(did[0]["certs_before"], json!(3));
        assert_eq!(did[0]["bytes_after"], json!(5817));
        assert_eq!(did[1]["bytes"], json!(4388));
    }

    // Runs the strip script through `sh`/`awk`. Those exist on the Control4 controller (Linux) and on
    // Unix dev hosts, but not on a Windows dev host — and the script only ever runs on the controller,
    // so validating it on Unix hosts is enough. On Windows there is no `sh` to spawn.
    #[cfg(unix)]
    #[test]
    fn strip_removes_only_our_block_and_keeps_the_rest() {
        let m = marker(CA).unwrap();
        let other = "-----BEGIN CERTIFICATE-----\nQUFBQW90aGVyMQ\nQUFBQW90aGVyMg\n-----END CERTIFICATE-----\n";
        let combined = format!("{other}\n{CA}");
        let dir = std::env::temp_dir().join(format!("owner-strip-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("trust.pem");
        std::fs::write(&f, &combined).unwrap();
        let strip = STRIP_AWK.replace("@@MARK@@", &m);
        let out = std::process::Command::new("sh")
            .arg("-c")
            .arg(format!("{strip} '{}'", f.display()))
            .output()
            .unwrap();
        let got = String::from_utf8_lossy(&out.stdout);
        assert!(got.contains("QUFBQW90aGVyMQ"), "the other certificate stays");
        assert!(!got.contains(&m), "our certificate is gone");
        assert_eq!(got.matches("BEGIN CERTIFICATE").count(), 1, "one block left");
        std::fs::remove_dir_all(&dir).ok();
    }
}
