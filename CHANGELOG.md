# Changes

Ruthless Composer, newest first.

## Unreleased — homeowner build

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
