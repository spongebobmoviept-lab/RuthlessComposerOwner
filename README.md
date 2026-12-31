<!-- EDITION BANNER -->
> [!IMPORTANT]
> ### 🏠 This is the **Homeowner edition** — for programming your *own* Control4 system.
> It is the **same program** as the dealer version, only with homeowner sign-in: it makes its own certificate, with no dealer account. Bugs and fixes are shared between the two.
> **Are you a dealer, working on customers' systems?** → **[Go to the Dealer edition »](https://github.com/spongebobmoviept-lab/RuthlessComposer)**

> [!NOTE]
> **Heads-up, and sorry:** the download buttons on this page used to point at the *dealer* build by mistake, so some people downloaded the wrong program. That is fixed — the buttons below are the homeowner edition. If you got the dealer one from here, please download again.

<p align="center"><a href="../../releases/tag/v0.2.41"><img src="docs/pictures/banner.png" width="100%" alt="Ruthless Composer 0.2.41 — Homeowner Edition. Program your own Control4 from Windows, Mac or Linux. Free."></a></p>

<p align="center">
  <a href="../../releases/download/v0.2.41/composer-0.2.41-homeowner-windows-x86_64.zip"><img src="docs/pictures/get-windows.svg" width="270" alt="Windows — Homeowner edition"></a>
  <a href="../../releases/download/v0.2.41/composer-0.2.41-homeowner-macos-aarch64.dmg"><img src="docs/pictures/get-mac.svg" width="270" alt="Mac — Homeowner edition"></a>
  <a href="../../releases/download/v0.2.41/composer-0.2.41-homeowner-linux-x86_64.deb"><img src="docs/pictures/get-linux.svg" width="270" alt="Linux — Homeowner edition"></a>
</p>

<p align="center">
  <b>Version 0.2.41</b> (first beta) &nbsp;·&nbsp;
  <a href="../../releases">All versions</a> &nbsp;·&nbsp;
  <b><a href="docs/README.md">Guide</a></b> &nbsp;·&nbsp;
  <a href="docs/coming-from-composer.md">Coming from Composer Pro</a> &nbsp;·&nbsp;
  <a href="../../issues/new/choose">Report a bug</a>
</p>

Ruthless Composer is a free program for setting up and servicing Control4 systems — whether you are a homeowner working on your own house or a dealer working on customers' systems. It has the pages you already know, in the places you expect them, and it runs on a Mac or Linux as well as Windows.

**Homeowners get the whole program** — every page and all the programming of your own house, the same as a dealer, not a cut-down version. See [Who can use it?](#who-can-use-it) and [Using an existing certificate](docs/jailbreak.md).

It also puts an end to the pile of extra programs. Diagnostics, updates, device logs, a network scanner, live cameras and your OvrC account are all in the same window.

> **This is the first beta.** It works on the live controller, so what you click really happens. Start with a test system, and make a backup first.

## The pages you already know

| | |
|---|---|
| [![System Design](docs/pictures/system.png)](docs/system-design.md)<br>**System Design**: rooms, devices and their properties | [![Connections](docs/pictures/connections.png)](docs/connections.md)<br>**Connections**: what is plugged into what |
| [![Agents: Advanced Lighting](docs/pictures/agents.png)](docs/agents.md)<br>**Agents: Advanced Lighting**: scenes, loads, levels and rates | [![Programming](docs/pictures/programming.png)](docs/programming.md)<br>**Programming**: events, scripts and actions |
| [![Media](docs/pictures/media.png)](docs/media.md)<br>**Media**: what each room can watch and hear | [![Agents: Scheduler](docs/pictures/scheduler.png)](docs/agents.md)<br>**Agents: Scheduler**: what runs, and when |
| [![Keypads](docs/pictures/keypad.png)](docs/system-design.md)<br>**Keypads**: every button, its colors and its job | [![Control](docs/pictures/control-receiver.png)](docs/control.md)<br>**Control**: run any device, up to a full audio matrix |
| [![Agents: Macros](docs/pictures/macros.png)](docs/advanced-programming.md)<br>**Agents: Macros**: with variables, timers and notifications | [![Drivers](docs/pictures/drivers.png)](docs/drivers.md)<br>**Drivers**: what is installed, what is out of date |
| [![Project settings](docs/pictures/project.png)](docs/system-design.md)<br>**Project settings**: location, time zone, lighting defaults | [![System Diagnostics](docs/pictures/tools.png)](docs/tools.md)<br>**System Diagnostics**: services, logs, reports and backups |

## New in Ruthless Composer

| | |
|---|---|
| [![Remotes beside the room](docs/pictures/room.png)](docs/navigator.md)<br>**Remotes beside the room**: press a button on the SR-260 without leaving your chair | [![Connections as a map](docs/pictures/map.png)](docs/connections.md)<br>**Connections as a map**: follow the signal, box to box |
| [![A script as a chart](docs/pictures/chart.png)](docs/advanced-programming.md)<br>**A script as a chart**: see where yes and no lead | [![Find Anything](docs/pictures/palette.png)](docs/shortcuts.md)<br>**Find Anything**: press Ctrl+K (Mac: Cmd+K) and type what you want |
| [![Network](docs/pictures/network.png)](docs/network.md)<br>**Network**: every device in the house, and its web page | [![Plan](docs/pictures/blueprints.png)](docs/plan.md)<br>**Plan**: design the house on its blueprints |

## Get started

<table>
<tr><td width="52%" valign="top"><h3>1. Download and open it</h3><p><b>Windows:</b> unzip the whole folder, then open <code>composer.exe</code>. Windows doesn't know the program yet, so choose <b>More info</b>, then <b>Run anyway</b>.</p><p><b>Mac:</b> drag Composer to Applications and open it. The first time, your Mac refuses. <a href="docs/start.md#first-start-on-a-mac">Here is how to allow it</a>.</p><p><b>Linux:</b> install the package, then start Composer from the menu.</p></td><td width="48%"><img src="docs/pictures/start.png" alt="The first window: your systems on the left, connecting on the right"></td></tr>
<tr><td width="52%" valign="top"><h3>2. Your certificate is set up for you</h3><p>A controller only accepts changes from a computer it trusts. In homeowner mode the program makes its own certificate the first time it runs — no dealer account, nothing to buy, and the private key never leaves your computer.</p><p>Already opened your controller with the <a href="https://github.com/black-ops-drivers/Control4.Jailbreak">Control4 jailbreak</a>? Point the program at that certificate under <b>Settings &gt; Certificate</b> instead, and it uses that. <a href="docs/jailbreak.md">How</a>.</p></td><td width="48%"><img src="docs/pictures/settings.png" alt="Settings: where this computer's certificate lives"></td></tr>
<tr><td colspan="2" valign="top"><h3>3. Connect on your own network</h3><p>On the connect page choose <b>Owner</b>, press <b>Look on this network</b>, and double-click your controller (or type its address). You're on your own home network — no sign-in, no relay, no VPN.</p><p>The first time, if the program made its own certificate, press <b>Trust this computer</b> so the controller accepts it. This only adds your computer to what the controller trusts — it changes nothing in your programming, and <b>Remove this computer</b> undoes it. (If you used the jailbreak, your controller already trusts you, so there's nothing to do here.)</p><p>Only want to look? Switch on <b>Look only</b>, and nothing can be changed.</p></td></tr>
<tr><td width="52%" valign="top"><h3>4. Make a backup</h3><p>Press <b>Ctrl+S</b> (Mac: Cmd+S), or choose <b>File &gt; Back Up</b>. Now you have a way back.</p><p><b>Edit &gt; Undo</b> takes back most changes too, and <b>Undo History</b> lists every one of them.</p></td><td width="48%"><img src="docs/pictures/editmenu.png" alt="The Edit menu with Undo"></td></tr>
<tr><td width="52%" valign="top"><h3>5. No system at hand? Look around anyway</h3><p>Open <b>Plan</b> and choose <b>Look at the example house</b>: 13 rooms and 39 devices, with blueprints, keypads, scenes and programming.</p><p>It's all made up, so you can't break anything.</p></td><td width="48%"><img src="docs/pictures/blueprints.png" alt="The example house on its blueprint"></td></tr>
</table>

## Jobs it makes shorter

| The problem | What you do |
|---|---|
| **"Everything is slow."** | **Tools > System Health** says in a sentence what is wrong. **Controller Performance** shows which driver keeps eating memory |
| **The TV got a new address** | **Network > Control4** lists it with the old address and the new one. One click updates the project |
| **Which zone is making that noise?** | Double-click the amplifier and mute one output after the other |
| **The menus on the TV are frozen** | **Tools > Services**, restart only that one. The rest of the house keeps running |
| **What did the last installer change?** | **Tools > Detective Suite** compares the house with an older backup |
| **Forty drivers are out of date** | **Drivers > Update all...** It shows you the list and asks first |
| **You need a driver nobody has made** | Say what it should do in the **Workshop**. Your AI writes it, and you test it before it goes into a house |
| **A new house, and only a proposal** | Drop the PDF into **Plan**. It becomes rooms, devices, keypads and connections you can check and load |

## Where did it go?

| In Composer Pro | Here |
|---|---|
| Properties > Control tab | Double-click the device |
| Update Manager, a program of its own | **Tools > Update Manager** |
| C4 ToolBox | **Tools > C4 ToolBox**, with every job under its own name |
| DriverEditor and DriverWizard | **Drivers > Workshop** |
| SDDP Trace | **Network > Control4 > Announcements** |
| Virtual Director | **Plan** |
| The OvrC website | The **OvrC** page |
| Restart Composer after editing a driver | Not needed. The new version loads while the house runs |

The **[full list](docs/coming-from-composer.md)** has every menu of Composer Pro. In the program, **Ctrl+K** finds all of them by their old names.

## Who can use it?

| | Today |
|---|---|
| **Homeowners** | **The whole program for your own house** — every page and all the programming, the same as a dealer, not a cut-down version. The program makes its own certificate and asks your controller to trust it; or, if you already opened your controller with the [Control4 jailbreak](https://github.com/black-ops-drivers/Control4.Jailbreak), it uses that certificate instead ([how](docs/jailbreak.md)). No dealer account |
| **Dealers and installers** | Everything on this page, with your own dealer account and Control4's relay for systems away from you |
| **Just curious** | The example house and the network tools, with no account at all |

## Found a bug?

<img src="docs/pictures/step-report.png" alt="Help, Report Issue: write what happened, and see what will be sent">

Choose **Help > Report Issue...** and write what happened. The program takes out the names of customers, rooms and devices, addresses and passwords. Then it shows you the whole report. Nothing is sent by itself: you post it with your own GitHub account, or [write one here](../../issues/new/choose).

**Fixes come to you.** The program looks for a new version every hour and tells you once. Restart when it suits you. If a new version won't start, the one before comes back by itself. When something is badly broken, a short notice says so.

## What we're working on

- **OvrC:** some of its pages still show errors.
- **The touch screen in Navigator:** it's our own drawing for now. It will get the real icons of the house.
- **Homeowners:** an easier built-in sign-in for your own house. The full program already works today — it sets up its own certificate, or uses a jailbreak's.
- **Cameras:** sound, and pictures from H.265 cameras.

Something missing? [Tell us](../../issues/new/choose).

## Questions

<details>
<summary><b>Is it safe to use on a customer's system?</b></summary>
<br>

It's a beta, so try it on a test system first. It works on the live controller like Composer Pro does. Make a backup before you change anything, and use **Look only** when you just want to read.

</details>

<details>
<summary><b>Can I go back to Composer Pro?</b></summary>
<br>

Any time. The project stays an ordinary Control4 project.

</details>

<details>
<summary><b>Can both be open at the same time?</b></summary>
<br>

Yes. Change things in only one of them at a time, and press **Refresh** (F5) before you go on in the other.

</details>

<details>
<summary><b>Do I need an AI?</b></summary>
<br>

No. Everything works by hand. If you have one, it can write programming, plans and drivers with you, on your own account. You see what it does, and **Undo** takes it back.

</details>

<details>
<summary><b>What does it send out?</b></summary>
<br>

No customer data goes to us. It looks at this GitHub page for new versions and notices, and you can switch that off under **Help > Check for Updates**. Signing in talks to Control4 or OvrC. An AI, if you connect one, gets what you write to it.

</details>

<details>
<summary><b>Which Macs does it run on?</b></summary>
<br>

Macs with Apple silicon (M1 or newer). There is no download for Intel Macs yet.

</details>

<details>
<summary><b>Already opened your controller with the Control4 jailbreak?</b></summary>
<br>

Then you're set. Homeowner mode connects with the certificate the [Control4 jailbreak](https://github.com/black-ops-drivers/Control4.Jailbreak) put on your controller — point the program at that certificate under **Settings > Certificate** and connect on your own network. No dealer account, and nothing on the controller changes. [More here](docs/jailbreak.md).

</details>

<details>
<summary><b>Windows or my Mac says it doesn't know the program</b></summary>
<br>

The program isn't signed yet. Only open a copy you downloaded from this page.

**Windows:** choose **More info**, then **Run anyway**.

**Mac:** follow [these steps](docs/start.md#first-start-on-a-mac) once.

</details>


More answers are in the **[Guide](docs/questions.md)**.

## Build it yourself

All of the source is here, and **[BUILD.md](BUILD.md)** has the steps for Windows, Mac and Linux. It's written in Rust.

Bug reports and ideas are welcome. For now, only the owner changes the code. There is no license yet: you may use the program, read the source and build it for yourself, but please don't publish your own version until there is one. The libraries inside are listed in [THIRD-PARTY.md](THIRD-PARTY.md).

---

<sub>Ruthless Composer is an independent project. It isn't made, approved or supported by Control4 or Snap One. Control4, Composer and OvrC are trademarks of their owners.</sub>
