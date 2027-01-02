# Changes

Ruthless Composer, newest first.

## 0.2.46

- **The Update Manager names devices that are behind the controller, and can bring them up to it.** A touch screen
  can still run an older version than its controller. The page used to say "This controller runs the newest version
  Control4 offers" and offered nothing. Now it says which device is behind and on which version, and a button
  "Update Devices to (the controller's version)..." starts the update with the controller's own version, behind the
  same confirmation and the same backup as Start Update. With no device behind, nothing is sent.
  **This start was never tried on a real controller from this program.** The naming of the devices was.

## 0.2.45

- **What cannot be reached right now is a warning, and is not asked again and again.** 0.2.44 did this for the check
  for a newer controller OS. Now one rule covers everything that needs something outside the house: Control4's version
  list and account service, OvrC, the driver database and the makers' guides, the internet speed test and the network
  tools on their way to a device. Such a failure never raises the error count. An answer that came but is wrong, a
  refused sign-in and a fault in the program stay errors.
- **A question that just failed for reach is not asked again by itself for 10 minutes.** Before, it was asked again
  after every change in the house. A click on Refresh, Look Again or Try again still asks at once.
- **Control4's list of versions is kept for an hour.** "Look for Updates" asks anew.
- **Make a toggle scene right from the scene.** In Advanced Lighting, a scene's **Toggle Scene** setting offers
  "Create toggle scene (same lights, all off)" when it has none yet. The main edition has this since 0.2.42.

## 0.2.44

- **A failed check for a newer controller OS no longer shows as an error.** When Control4's update service can't be
  reached (for example a PC that blocks `services.control4.com`), the check used to be logged as an error and raised
  the error count on screen, over and over. It is now a quiet "couldn't reach Control4 right now"; the Update Manager
  still says so plainly when you look for updates.
- **OvrC: "nobody waiting" is no longer an error.** With the OvrC page open, the program asks OvrC now and then whether
  a customer chose you as their dealer. With nobody waiting, OvrC answers "Success" and sends no list, and the program
  logged "OvrC answered in a way this program does not know" each time. It says "Nobody yet." now.

## 0.2.43 — homeowner build

- **Writing programming into a saved project file no longer calls a file with missing steps "verified".**
  The tool that copies programming into a saved project (`.c4p`, used through an AI) could leave steps out,
  and it changed the number stored on every "Else" line, while the answer still said `verified: true`.
  Found and reported by a user, thank you ([#1](https://github.com/spongebobmoviept-lab/RuthlessComposerOwner/issues/1)).
  - Into a copy of the same project, every line now comes back exactly as it was.
  - Into another project, a step that cannot be matched is still left out, never guessed. The answer now says
    so first: `complete: false`, how many steps are missing, and which.
  - `verified` is only true when nothing is missing. Each result is compared with the original, not only
    with what the tool meant to write.
  - Where two devices in one room share a name and it is not clear which one is meant, the step is listed
    instead of going to the first one.
  - Files made with this tool by 0.2.22 to 0.2.42 may be incomplete: make them again from the original.
- **A click on a camera's page is no longer lost.** When the line about the live video came up at the very moment of a click,
  the buttons below it missed that click.
- **The Linux download is the right version again.** The `.deb` file of 0.2.42 (Homeowner edition) had 0.2.41 inside. Every download is now
  opened and checked for its version before it goes out.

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
