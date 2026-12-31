# Changes

Ruthless Composer, newest first.

## 0.2.42 — homeowner build

- **Coming from the jailbreak now just works — no setup.** If you opened your
  controller with the community
  [Control4 jailbreak](https://github.com/black-ops-drivers/Control4.Jailbreak),
  homeowner mode now finds the certificate the jailbreak left on your computer
  and opens it for you by itself. Open Ruthless Composer and connect — no
  Settings, no hunting for a file, no password to type.

  _Why this note is here:_ 0.2.41 could already use the jailbreak's certificate,
  but only if you went into **Settings > Certificate**, found the file yourself
  and typed its password. For most people coming from the jailbreak that was a
  confusing extra step — so it was effectively missing the "just connect" part.
  This release does that step for you: the program knows where that jailbreak
  puts the file and the one fixed password it locks it with (the same for
  everyone who uses it), so it loads it automatically.

  _Why it is safe:_ if there is no jailbreak certificate to find — or a
  different tool made one with a different password — the program quietly falls
  back to the old ways (a certificate you pick yourself, then one it makes for
  itself). So this can only make connecting easier, never harder than before.
  Checked against a live controller before release, and anyone coming from the
  jailbreak should now be able to connect with nothing to set up.

## 0.2.41 — homeowner build

- **Works with a jailbreak you already have.** Homeowner mode now connects
  with any certificate your controller already trusts — including one installed
  by the community [Control4 jailbreak](https://github.com/black-ops-drivers/Control4.Jailbreak).
  Point the program at the jailbreak's certificate under **Settings >
  Certificate** and it connects on your local network: no dealer account, no
  sign-in, and nothing changed on the controller. If you have no certificate,
  homeowner mode still makes its own and asks your controller to trust it, as
  before. A certificate you choose now wins over the one the program would make.
  See [Using an existing certificate](docs/jailbreak.md).

  Verified end to end against a live controller: the controller opened with the
  jailbreak, and Ruthless Composer reading the whole live system (read-only)
  through the jailbreak's certificate over mutual TLS 1.3.
