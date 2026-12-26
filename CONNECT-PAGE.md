# The connect page: Connect, Install patch, Remove patch

This is the spec for owner mode: the app connects to a local system without a dealer login,
and the controller is prepared (or un-prepared) only when someone presses the button that says so.

## The page

Every system the program knows or finds, on the row where Connect is:

```
  Control4 CORE 3 · 192.168.1.50     Patch: none                 [ Connect ]  [ Install patch ]
  Beach house     · 192.168.1.60     Patch: installed            [ Connect ]  [ Remove patch  ]
  Lake house      · 192.168.1.70     Patch: from another tool    [ Connect ]  [ Install patch ]
```

The patch state is read from the controller (read only) as soon as the row is known:

- **none** — no certificate of ours in the controller's trust files.
- **installed** — our CA is there; found by fingerprint, never by name.
- **from another tool** — a CA that is not ours (for example C4Jailbreak's). Install patch adds
  ours beside it; Remove patch never touches it. Both may be trusted at once.

## The rules

1. **Connect writes nothing.** It opens the session and reads. Browsing and editing change the
   project as they always did; they never change certificates.
2. **A dealer connection is today's program.** With a dealer certificate the local connection just
   works, and no patch is installed or removed unless the person presses the button.
3. **Install patch and Remove patch are the only two things that touch certificates**, they are
   pressed by a person, they are one op each, and both are proven by reading the controller back.
4. **Install is idempotent.** Our CA already there means nothing is written.
5. **Remove takes out ours only**: the certificate whose fingerprint is in our record, and the
   backups that install made. Another tool's certificates and every other line stay as they are.
6. **Every touch is reversible and recorded**: each file is backed up with a timestamp before it
   changes, and the system's record (in the known-systems file) keeps the fingerprint, the files,
   the date and the route that was used.

## No login to connect locally

The sign-in page has one switch: **Owner mode (skip dealer sign-in)**. On, the dealer certificate
and the sign-in are gone from the page, and Connect opens the system with the program's own
certificate; off, everything is as it was. The choice is kept with the other settings.

The program makes its own certificate on first run (a root CA and a client certificate in the
config folder, private key never leaving the machine). A controller that trusts the program answers
at once; no account and no dealer sign-in are involved in a local connection. A controller that
does not trust it yet says so (`unknown ca`), and the page then says what to do: connect once with
a dealer certificate and press Install patch.

## Install patch: how it gets in (chosen by itself)

| System | Route | What the person sees |
|---|---|---|
| Connected with a dealer certificate | `run_lua` in a driver | one confirmation, then done |
| OS 4.2 or older | SSH as root, password derived from the MAC | done, no prompt |
| OS 4.3 and later | local token, then `LUA_COMMANDS` in a driver that is not locked | one sign-in with the homeowner's own Control4 account, once |
| OS 4.3, first to be tried | `POST /api/v1/localjwt` with our own certificate | *if the controller answers, no sign-in at all* |

The certificate is not sent to any cloud service anywhere in this. On OS 4.3 the controller itself
checks the account.

A driver takes the Lua when its maker has not locked it (`GET_STATUS`; `c4-area-system/src/write.rs`,
`lua_allowed`). Encryption of the source alone does not matter; a locked driver does.

## What Install patch writes

On the controller, and nothing else:

- `/opt/control4/etc/ssl/certs/clientca-prod.pem` — our CA appended (the 5021 door).
- `/opt/control4/etc/ssl/certs/api.pem` — our CA appended (the web service and MQTT).
- `/etc/openvpn/clientca-prod.pem` and `/etc/mosquitto/certs/ca-chain.pem` — our CA appended.
- `/etc/ssl/dh2048.pem` — deployed only when missing (stock OS 4.3.0 images lack it and the
  director's TLS on 5021 fails without it; a fixed public parameter set, not a secret).

Then the program reconnects with its own certificate. That reconnect is the proof.

Not done, ever: no hosts-file entries, no Composer `.exe.config` patching, no `authorized_keys`.

## Remove patch

Strips the certificate with our fingerprint from those files, restores the backup install made
when there is one, and reconnects to prove the state. It never removes anything it did not add.

## Compatibility

- A system jailbroken by C4Jailbreak works here without any patch (its `Certs/` can be imported as
  our identity).
- A system patched by us keeps working in Composer Pro and with a real dealer certificate: trust is
  only ever added, and nothing on this PC's Composer changes.

## Proven on a controller (2026-12-26, EA1 at 10.10.90.102, OS 3.4.3.741643-res)

What the first live run established, with the dealer-certificate route over `run_lua` (a driver named
"ESL Probe" that accepts Lua):

- Driver Lua runs as **root** and has `io.popen`. A session with a dealer certificate is therefore
  a shell on the controller; no SSH, no key, no account is needed for the patch when a dealer
  certificate is already in hand.
- On this build the trust file the Director uses is **`/etc/openvpn/clientca-prod.pem`** (three
  certificates: the Control4 root, `ca-prod`, `ca-beta`; 4388 bytes). The 4.x paths
  (`/opt/control4/etc/ssl/certs/…`) do not exist here.
- **The Director re-reads that file while it runs.** Appending the authority made a connection with
  our own certificate succeed at once, and removing it made the same connection fail again with
  `unknown ca` — with no reboot and no service restart. (The 4.x tool asks for a reboot; on this OS
  it is not needed. The rule for the program: try the connection after the patch, and only ask for a
  restart when the connection still fails.)
- The patch itself: the file was backed up first, the authority was appended, the file was re-read
  (certificates 3 → 4, bytes 4388 → 5816, exactly the size of `ca.pem`), and the unpatch restored
  the backup byte for byte (4 → 3, 5816 → 4388). The dealer session stayed connected throughout.
- `dh2048.pem` is present at `/etc/ssl/dh2048.pem` on this build (the stock-4.3 gap does not apply).
- SSH offers **publickey only** on this build, so the password route is not available here; the SSH
  route stays for systems where the server offers `password`.
- The AI door of the open window (`composer --mcp`) hides base64 and hex in what it returns, so a
  patch checks its work on the controller (counts, sizes, subjects) rather than by moving files to
  the PC.

## Second run: the ops themselves, on the same controller (2026-12-26)

`probe`, `patch` and `unpatch` were then run through `c4-area-system` on that EA1
(`crates/areas/c4-area-system/tests/owner.rs`, with a certificate made for the run in a folder of
its own), and the whole cycle held:

- before: `/etc/openvpn/clientca-prod.pem` 3 certificates, 4388 bytes, our authority not in it,
  and a connection with our own certificate refused (`unknown ca`).
- `patch`: every file that exists got the authority (a copy beside it first), was read back at
  exactly one certificate more and exactly `len + 2` bytes more (a blank line, the authority, the
  newline `echo` adds), and the connection with our own certificate was taken — as EA1 —
  **within one second**.
- `probe` after it: `ours` found in both files by the fingerprint's first base64 line, and the
  connection taken.
- `unpatch`: both files back byte for byte (5818 → 4388, 3170 → 1740), copies dropped, and the
  connection with our own certificate refused again.

Two timings are worth knowing for the program, and both are now waited for rather than assumed:

- **A removed authority is not forgotten at once.** One second after the file was put back the
  controller still took the certificate; about a minute later it refused it. Nothing is restarted:
  the Director drops it by itself. `unpatch` keeps trying for ten seconds and says which state it
  saw; the connect page says the same.
- **A handshake is not a reply.** A controller that does not take the certificate can finish the
  TLS handshake and refuse the first reading after it. "Taken" means a Director answered, not that
  the handshake ended.

A driver whose maker locked its Lua drops the code without a word: an empty answer is treated as
"this driver did not run it" and the next one is tried. The scripts run through `sh` from a
temporary file, and `os.remove` is guarded — it is nil in that driver's sandbox.



`c4-core` — the identity (generate, import, export, fingerprint), the token routes
(`localjwt`, `/api/v1/jwt`), the driver command call.
`c4-area-system` — the ops: a read-only probe, `provision`, `unprovision`, and their status; the
patch text itself, one idempotent Lua string plus the SSH/SFTP path (`russh`, already in the
lockfile).
`c4-ctx` — the identity slots (dealer, own), the remembered choice per controller, the record.
`ui-shell` — the two buttons and the patch state on the connect page; the rest of the window is
unchanged.

Follows Ruthless Composer 0.2.1 and the proven parameters of Control4.Jailbreak v9.3 and the
OS 4.3 findings in its open PR (#77: `dh2048.pem`, X.500 order of subjects).
