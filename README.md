<p align="center">
  <img src="docs/images/banner.webp" alt="MojoClean: a clean, fast and roomy Mac. Free and open source, in Rust." width="100%">
</p>

<h1 align="center">The free, open source CleanMyMac alternative</h1>

<p align="center">
  <a href="LICENSE"><img src="docs/images/badge-license.svg" alt="License: Apache 2.0"></a>
  <img src="docs/images/badge-macos.svg" alt="macOS 13 or newer">
  <img src="docs/images/badge-size.svg" alt="Whole app: 4.7 MB">
  <img src="docs/images/badge-rust.svg" alt="Made in Rust">
</p>

<p align="center">
  <a href="https://mojoclean.sachinsharma.dev/"><b>Website</b></a> · <a href="#install">Install</a> ·
  <a href="#what-it-does">Features</a> ·
  <a href="#fast-with-numbers">Benchmarks</a> ·
  <a href="#mojoclean-vs-cleanmymac">Compare</a> ·
  <a href="#safe-by-design">Safety</a> ·
  <a href="#questions">Questions</a> ·
  <a href="CONTRIBUTING.md">Contribute</a> ·
  <a href="https://mojoclean.sachinsharma.dev/support/">Support</a>
</p>

**MojoClean is a CleanMyMac alternative that is free, tiny and open.** It finds what fills and slows your Mac, shows it to you in plain words, and removes only what you agree to. One small Rust program does it all: everyday junk, forgotten apps, double files, build leftovers and a live menu bar panel.

**No account. No tracking. No subscription.**

<p align="center"><img src="docs/images/poster-result.webp" alt="Smart Scan result with five cards" width="100%"></p>

| 4.7 MB | 11 MB | 0.3 s | 0 |
|:---:|:---:|:---:|:---:|
| the whole app | memory in the menu bar | to map a home folder again | things removed without your click |

## Why another cleaner?

Mac cleaners tend to be large, paid by the month and closed: you cannot see what they delete, or why. MojoClean takes the other road.

- **You can read every rule.** What is offered, what is ticked and what is refused is all in this repository, with tests.
- **It is small enough to forget.** One native program of 3.4 MB. The window is a separate process, so closing it gives its memory back.
- **It knows how developers fill a disk.** Not only caches, but old `node_modules`, Rust targets, simulators, tool versions and dev servers left running.
- **It would rather leave something than break something.** When MojoClean is not sure, it says so and leaves the box empty.

## What it does

### Smart Scan

Six checks in one click: junk, Trash, protection, speed, apps and copies. Each card shows the very file it is reading, how many it has seen and how fast.

It is made for **every day**. Build folders and package downloads are left out on purpose, because clearing them would only make tomorrow's work slower. They have their own page.

<p align="center"><img src="docs/images/poster-scanning.webp" alt="Smart Scan at work, with the file being read inside the card" width="100%"></p>

### Cleanup

Everything in one list you can sort, search and filter by age, size and safety. Each disk is counted on its own, so you see what it will have free afterwards.

<p align="center"><img src="docs/images/poster-cleanup.webp" alt="Cleanup page with filters" width="100%"></p>

| What it finds | Ticked for you? |
|---|---|
| Caches of apps you have not used for a week | Yes, apps make them again |
| Caches of apps you used this week | No, they help the app open faster |
| Browser-style caches inside app data (settings and logins stay) | Yes, if the app is closed and was not used this week |
| Logs and crash reports | Yes |
| Shared caches outside your home folder | Yes, except Apple's |
| Installers in Downloads (`.dmg`, `.pkg`, `.xip`) | No, and they go to the Trash |
| Trash, on this Mac and on external disks | No, look inside first |

### Space Map

Your home folder or a whole external disk as bubbles, each as big as what it holds. Walk in, tick things as you go, and look over the full list before anything moves. The first read takes seconds. After that MojoClean asks macOS which folders changed and reads only those.

<p align="center"><img src="docs/images/poster-space.webp" alt="Space Map with bubbles for each folder" width="100%"></p>

### Applications and Clutter

| | |
|:---:|:---:|
| <img src="docs/images/poster-applications.webp" alt="Applications page"> | <img src="docs/images/poster-clutter.webp" alt="Clutter page"> |

**Applications** shows the true size of each app: the app plus what it keeps in nine places of your Library. It finds apps nobody opened for half a year, and files left behind by apps that are long gone.

**Clutter** finds copies of the same file (5 MB and larger, compared byte by byte), files over 100 MB, downloads nobody touched for three months, and old screenshots. Of each set of copies the oldest always stays. Zip, rar, 7z and tar files open as a tree right in the list, without unpacking anything. Files inside code projects are never offered as copies.

### WhatsApp

Shows what WhatsApp keeps on your Mac, chat by chat and by name: photos, videos, voice messages, documents and stickers, with real previews. Filter by kind, by age, or by files that were sent more than once, look at them large, play voice messages, and move what you do not need to the Trash. The messages stay in the chat. The list of chats is opened for reading only, the text of your messages is never read, and nothing leaves your Mac. WhatsApp's own databases can never be picked. Starred files are never picked together with others.

### Protection and Speed

| | |
|:---:|:---:|
| <img src="docs/images/poster-protection.webp" alt="Protection page"> | <img src="docs/images/poster-speed.webp" alt="Speed page"> |

**Protection** checks FileVault, the firewall, Gatekeeper, System Integrity Protection and updates, with a button to the right settings page. It lists what starts by itself and who signed it, and apps by unknown makers. It is not an antivirus and does not pretend to be one.

**Speed** shows what really uses your memory. Helpers are counted with the app that started them, so a browser with 14 processes is one honest number. Quit asks the app politely, so it can save first.

### Made for people who write code

| | |
|:---:|:---:|
| <img src="docs/images/poster-dev.webp" alt="Work at risk"> | <img src="docs/images/poster-online.webp" alt="Updates and safety"> |

- **Work at risk.** Git projects with changed files, stashes or commits that exist only on this Mac.
- **Running servers.** Forgotten dev servers, their port and folder, and whether other devices on your network can reach them.
- **Tool versions.** Old Node (nvm, fnm, Volta), Python (pyenv, uv), Ruby, Rust, Flutter (fvm), Java, Go, Bun and Android SDK versions. The newest one and the one in use always stay.
- **Known problems.** Compares the packages in `package-lock.json`, `Cargo.lock` and `uv.lock` with [osv.dev](https://osv.dev), and asks Homebrew and npm for updates. Only after you say yes. Click a project to read what is wrong, then repair one or many at once: `npm audit fix`, `cargo update` or `uv lock` runs in the project's own folder, and the old lists are kept.

**Build leftovers** puts everything a project can make again on one row per project, with the date you last worked on it and a filter by language.

<p align="center"><img src="docs/images/poster-builds.webp" alt="Build leftovers in the light look" width="100%"></p>

<details>
<summary><b>Everything it knows how to find</b></summary>
<br>

| Language or tool | In your projects | Shared downloads |
|---|---|---|
| JavaScript | `node_modules`, `.next`, `.turbo` | npm, npx, Yarn, pnpm, Bun, Deno, TypeScript, node-gyp, Electron, Cypress, Playwright |
| Rust | `target` | Cargo registry |
| Python | virtual environments | pip, uv |
| Flutter and Dart | `build`, `.dart_tool` | pub cache |
| Android and Java | `.gradle` | Gradle caches, versions and logs, Maven |
| iOS and Mac | `Pods` | Derived Data, device files, archives, simulators, CocoaPods, Swift packages |
| Go, PHP | | Go build cache, Composer |
| AI models | | Hugging Face, PyTorch, Ollama |
| Mac tools | | Homebrew downloads |

A folder counts as build output only with proof beside it: `target` needs a `Cargo.toml`, `node_modules` needs a `package.json`. If even one file inside was committed to Git, it is your work and is never listed. A Python environment without a package list, or a build folder holding a finished app, is marked **Look first**.

</details>

### Always there in the menu bar

<p align="center"><img src="docs/images/poster-menu.webp" alt="The menu bar panel and its four detail pages, dark" width="100%"></p>

- **Disks:** free space, the biggest folders, health and temperature, and a button to eject
- **Memory:** what apps, macOS and compression use, pressure, swap, and a button that frees memory
- **Processor:** every core, chip temperature, and who is working the hardest
- **Network:** live traffic and an internet speed test that takes about two seconds
- **One suggestion**, only when something is really worth doing

It draws with AppKit alone and reads nothing while it is closed.

### Light or dark

Every page has its own colour in both. One switch with a sun and a moon changes all of them.

<details>
<summary><b>See the light look</b></summary>
<br>
<p align="center"><img src="docs/images/poster-menu-light.webp" alt="The menu bar panel, light" width="100%"></p>

| | |
|:---:|:---:|
| <img src="docs/images/home-light.webp" alt="Home, light"> | <img src="docs/images/result-light.webp" alt="Smart Scan result, light"> |
| <img src="docs/images/cleanup-light.webp" alt="Cleanup, light"> | <img src="docs/images/space-light.webp" alt="Space Map, light"> |

</details>

<sub>Every picture shows an invented Mac. No real person's files are in this repository.</sub>

## Install

**[Download for Apple chips](https://github.com/maisachinsharmahu/MojoClean/releases/latest/download/MojoClean-Apple-chip.dmg)** (M1 and newer) · **[Download for Intel](https://github.com/maisachinsharmahu/MojoClean/releases/latest/download/MojoClean-Intel.dmg)** · 4 MB, macOS 13 or newer

1. Open the file and drag MojoClean to Applications.
2. Open it once. macOS says it cannot check the app, because it is not notarized by Apple yet.
3. Go to **System Settings → Privacy & Security**, scroll down and click **Open Anyway**. You do this only once.

Mojo then appears in your menu bar. For complete results, allow Full Disk Access when the app offers it.

<details>
<summary><b>Or build it yourself</b></summary>
<br>

You need the Xcode command line tools (`xcode-select --install`) and [Rust](https://rustup.rs).

```bash
git clone https://github.com/maisachinsharmahu/MojoClean.git
cd MojoClean
bash scripts/build_app.sh
open dist/MojoClean.app
```

A build of your own is signed for your Mac only, so macOS asks for Full Disk Access again after each build. Releases are all signed with one key and keep it.

</details>

## Fast, with numbers

Apple M4, macOS 26.3, other apps open.

| | |
|---|---|
| Measure 144,653 files | **2.2 to 3.0 s** (`du`: 13.3 to 18.4 s, the same bytes) |
| Everyday junk | **0.3 to 0.7 s** |
| Protection check | **0.5 to 0.6 s** |
| Find copies in Downloads and Desktop | **0.5 to 0.6 s** |
| Look through 76 apps and their files | **5.8 to 6.4 s** |
| Map 1.14 million files | **9.3 s** the first time, **0.3 s** after that |
| Menu bar memory | **11 MB**, about 32 MB once its panel was used |
| Window memory, only while open | about **125 MB**, WebKit's helpers included |

Every number, and the command to repeat it, is in [docs/BENCHMARKS.md](docs/BENCHMARKS.md). How it works inside: [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).

## MojoClean vs CleanMyMac

CleanMyMac is a polished product by a professional team, and it does some things MojoClean does not. Here is the honest picture.

| | MojoClean 0.1 | CleanMyMac 5 |
|---|:---:|:---:|
| Price | **Free** | from $3.33 a month |
| Space on disk | **4.7 MB** | 320 MB |
| Source code you can read | ✅ | ❌ |
| One scan for five areas | ✅ | ✅ |
| Junk, logs, Trash, Xcode data | ✅ | ✅ |
| Uninstall apps with leftovers | ✅ | ✅ |
| Copies and large files | ✅ | ✅ |
| Map of your disk | ✅ | ✅ |
| Live menu bar panel | ✅ | ✅ |
| Leftovers of each code project, by language and age | ✅ | not listed |
| Git work that was never pushed | ✅ | not listed |
| Forgotten dev servers | ✅ | not listed |
| Known problems in your packages | ✅ | not listed |
| Finds and removes malware | ❌ | ✅ |
| Updates your apps | planned | ✅ |
| Similar photos | planned | ✅ |
| Cloud storage and mail attachments | ❌ | ✅ |
| Notarized by Apple | not yet | ✅ |

<sub>From MacPaw's [product page](https://macpaw.com/cleanmymac) and [feature list](https://macpaw.com/support/cleanmymac/knowledgebase/feature-plans), 28 December 2026. "Not listed" means it is not mentioned there. Speed and memory were not compared. See the <a href="#disclaimer">disclaimer</a>.</sub>

## Safe by design

What happens between your click and a file going away:

```mermaid
flowchart LR
  A["Scan finds it"] --> B{"Can it be<br>made again?"}
  B -->|yes| C["Shown, maybe ticked"]
  B -->|no| D["Shown, never ticked"]
  C --> E["You click Clean"]
  D --> E
  E --> F{"Checked again:<br>app open? project running?<br>protected?"}
  F -->|problem| G["Refused, with the reason"]
  F -->|fine| H["Removed, or moved to the Trash"]
  H --> I["Written to the history"]
```

- **Things you pick by hand only ever go to the Trash**, with a Put back button.
- **Some places are locked for good:** keychains, SSH and cloud keys, iCloud Drive, Mail, Messages, Safari, calendars, contacts, iPhone backups and app settings.
- **Links are followed first.** If something on your Mac points into a folder on another disk, that folder stays.
- **No administrator rights.** MojoClean never asks for your password, so it cannot touch macOS itself.
- **Everything is written down** in `~/Library/Application Support/MojoClean/history.log`.
- **Look without touching:** `MojoClean audit` in the terminal lists every single thing a scan would offer and removes nothing.

It is young software that removes files. Keep a backup, as you should anyway, and read the list before you click.

## Private

MojoClean collects nothing. There is no account, no analytics and no server of ours. It goes online only when you click:

| When you click | It talks to | It sends |
|---|---|---|
| Test speed | Apple's speed test servers | nothing about you |
| Yes, check now (Developer page) | osv.dev | names and versions of public packages, never private ones, code, files or paths |
| | Homebrew and npm | what those tools send themselves |
| A project with problems | osv.dev | the public numbers of those problems |
| Repair (Developer page) | npm, crates.io or PyPI, then osv.dev | what npm, Cargo or uv send themselves |

More in [SECURITY.md](SECURITY.md).

## Questions

<details><summary><b>Is it really free?</b></summary><br>Yes. No trial, no paid version, no ads. The code is open under the Apache License 2.0.</details>
<details><summary><b>Why does it ask for Full Disk Access?</b></summary><br>macOS hides the Trash, some app caches and parts of Desktop, Documents and Downloads from every app until you allow it. MojoClean works without it and tells you what it could not see.</details>
<details><summary><b>Does it remove viruses?</b></summary><br>No. It checks macOS's own guards and shows who made your apps. For malware, use a tool made for that.</details>
<details><summary><b>Will my apps be slower after cleaning?</b></summary><br>Caches make apps open faster, so MojoClean leaves the ones you used this week. A cleaned app makes its cache again the next time it opens.</details>
<details><summary><b>Can it clean by itself?</b></summary><br>No. Nothing is removed without your click.</details>
<details><summary><b>Does it work with external disks?</b></summary><br>Yes. Scans, Space Map and Trash cover connected disks that can be written to. Network disks are left alone.</details>
<details><summary><b>How do I remove MojoClean?</b></summary><br>Quit it from the menu bar and throw the app away. Its own files are in <code>~/Library/Application Support/MojoClean</code> and <code>~/Library/Caches/MojoClean</code>.</details>
<details><summary><b>Who is Mojo?</b></summary><br>The little robot who looks after your Mac. Made in Blender for this project, code included: <a href="art/render.py">art/render.py</a>.</details>

## What comes next

App updates, similar photos, more languages for build leftovers, Docker, startup items, and notarization by Apple. The full list is in [docs/PLAN.md](docs/PLAN.md).

## Take part

Ideas, bug reports, translations and code are all welcome. [CONTRIBUTING.md](CONTRIBUTING.md) gets you running in five minutes, with a demo mode that never touches your own files. Please read the [code of conduct](CODE_OF_CONDUCT.md) too.

## License and credit

Made by **Sachin Sharma** · [sachinsharma.dev](https://sachinsharma.dev) · [@maisachinsharmahu](https://github.com/maisachinsharmahu)

[Apache License 2.0](LICENSE). Use it, change it, share it, even sell what you build with it. In return, **keep the credit**: the [NOTICE](NOTICE) file with my name has to travel with your version. Please give that version its own name and icon.

Thanks to the projects MojoClean stands on: [THIRD-PARTY.md](THIRD-PARTY.md).

## Disclaimer

**Names and trademarks.** CleanMyMac and MacPaw are trademarks of MacPaw Way Ltd. Apple, Mac and macOS are trademarks of Apple Inc. All other names and logos belong to their owners. They appear here only to say what MojoClean works with, and to compare it fairly with a product people already know. MojoClean is an independent project. It is **not made, sponsored, approved or supported by MacPaw or Apple**, and is not connected to them.

**Our own work.** MojoClean contains no code, artwork or text from CleanMyMac. The program, the design, Mojo and the 3D objects were made for this project. Work by others is listed with its license in [THIRD-PARTY.md](THIRD-PARTY.md).

**The comparison.** Prices, sizes and features of CleanMyMac come from MacPaw's public pages and its public installer, read on 28 December 2026. They can change at any time, so please check [macpaw.com](https://macpaw.com/cleanmymac) before you decide. If something is wrong or out of date, [open an issue](https://github.com/maisachinsharmahu/MojoClean/issues) and it will be corrected.

**No warranty.** MojoClean is free software, provided "as is", without warranty of any kind, as sections 7 and 8 of the [Apache License 2.0](LICENSE) explain. It removes files that you choose. As far as the law allows, the authors are not liable for lost data or any other damage. Keep a backup, and use it only on a Mac you own or are allowed to manage.

**Rights holders.** If you believe something here uses your name or work in a way it should not, please write through [sachinsharma.dev](https://sachinsharma.dev) or open an issue. It will be looked at quickly.

---

**Does MojoClean help you?** Give it a star at the top of this page, so others find it too. You can also [send a small gift](https://mojoclean.sachinsharma.dev/support/) by UPI. Everything stays free either way.
