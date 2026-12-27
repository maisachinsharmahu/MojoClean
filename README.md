<p align="center">
  <img src="docs/images/banner.webp" alt="MojoClean: a clean, fast and roomy Mac. Free and open source, in Rust." width="100%">
</p>

<p align="center">
  <a href="https://github.com/maisachinsharmahu/MojoClean/actions/workflows/check.yml"><img src="https://github.com/maisachinsharmahu/MojoClean/actions/workflows/check.yml/badge.svg" alt="Checks"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-Apache_2.0-ff7a14" alt="License: Apache 2.0"></a>
  <img src="https://img.shields.io/badge/macOS-13_or_newer-1b1009" alt="macOS 13 or newer">
  <img src="https://img.shields.io/badge/app_size-4.7_MB-18a06a" alt="App size: 4.7 MB">
</p>

<p align="center">
  <a href="#install">Install</a> ·
  <a href="#what-it-does">Features</a> ·
  <a href="#fast-with-numbers">Benchmarks</a> ·
  <a href="#mojoclean-and-cleanmymac">Compare</a> ·
  <a href="#safe-by-design">Safety</a> ·
  <a href="CONTRIBUTING.md">Contribute</a>
</p>

MojoClean finds what fills and slows your Mac, shows it to you in plain words, and removes only what you agree to. One small Rust program does it all: everyday junk, forgotten apps, double files, build leftovers and a live menu bar panel.

**No account. No tracking. No subscription.**

<p align="center"><img src="docs/images/result.webp" alt="Smart Scan result: 10.4 GB can go today, with five cards" width="88%"></p>

| 4.7 MB | 11 MB | 0.3 s | 0 |
|:---:|:---:|:---:|:---:|
| the whole app | memory in the menu bar | to map a home folder again | things removed without your click |

## What it does

### Smart Scan
Five checks in one click: junk, protection, speed, apps and copies. Each card shows the very file it is reading. It is made for every day, so it never offers anything that would slow down your tomorrow.

<p align="center"><img src="docs/images/scanning.webp" alt="Smart Scan at work, with the file being read inside the card" width="80%"></p>

### Everything on its own page

| | |
|:---:|:---:|
| <img src="docs/images/cleanup.webp" alt="Cleanup page"><br>**Cleanup**<br>Caches, logs, old installers and Trash, with filters for age, size and safety | <img src="docs/images/space.webp" alt="Space Map page"><br>**Space Map**<br>Your whole disk as bubbles. Walk in, pick, review, remove |
| <img src="docs/images/applications.webp" alt="Applications page"><br>**Applications**<br>Uninstall with the leftovers, find apps nobody opens | <img src="docs/images/clutter.webp" alt="Clutter page"><br>**Clutter**<br>Copies, huge files, old downloads and screenshots |
| <img src="docs/images/protection.webp" alt="Protection page"><br>**Protection**<br>macOS's own guards, what starts by itself, apps by unknown makers | <img src="docs/images/speed.webp" alt="Speed page"><br>**Speed**<br>What really uses your memory, helpers included |

### Made for people who write code

| | |
|:---:|:---:|
| <img src="docs/images/dev.webp" alt="Work at risk"><br>**Work at risk**<br>Git projects with commits that exist only on this Mac, and dev servers you forgot | <img src="docs/images/online.webp" alt="Updates and safety"><br>**Known problems**<br>Checks your packages with [osv.dev](https://osv.dev), and Homebrew and npm for updates, only after you say yes |

**Build leftovers** gathers `node_modules`, `.next`, Cargo `target`, Flutter, Gradle, Python environments, Xcode data and simulators, one row per project, with the date you last worked on it. Files you committed to Git are never offered.

<p align="center"><img src="docs/images/builds-light.webp" alt="Build leftovers in the light look" width="80%"></p>

### Always there in the menu bar

Disks, memory, every processor core, heat, network, connected devices, a speed test in about two seconds, and one useful suggestion.

<p align="center"><img src="docs/images/menu.webp" alt="The menu bar panel and its four detail pages, dark" width="100%"></p>

<details>
<summary><b>See the light look</b></summary>
<br>
<p align="center"><img src="docs/images/menu-light.webp" alt="The menu bar panel, light" width="100%"></p>

| | |
|:---:|:---:|
| <img src="docs/images/home-light.webp" alt="Home, light"> | <img src="docs/images/result-light.webp" alt="Smart Scan result, light"> |
| <img src="docs/images/cleanup-light.webp" alt="Cleanup, light"> | <img src="docs/images/space-light.webp" alt="Space Map, light"> |

</details>

<sub>Every picture shows an invented Mac. No real person's files are in this repository.</sub>

## Install

You need macOS 13 or newer, the Xcode command line tools (`xcode-select --install`) and [Rust](https://rustup.rs).

```bash
git clone https://github.com/maisachinsharmahu/MojoClean.git
cd MojoClean
bash scripts/build_app.sh
open dist/MojoClean.app
```

Mojo appears in your menu bar. Drag `dist/MojoClean.app` to Applications to keep it. For complete results, allow Full Disk Access when the app offers it.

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

## MojoClean and CleanMyMac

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

<sub>From MacPaw's [product page](https://macpaw.com/cleanmymac) and [feature list](https://macpaw.com/support/cleanmymac/knowledgebase/feature-plans), 28 December 2026. "Not listed" means it is not mentioned there. Speed and memory were not compared. CleanMyMac is a trademark of MacPaw; MojoClean is not connected to MacPaw. Something wrong? Please open an issue.</sub>

## Safe by design

- **Looks first, asks, then removes.** Each item shows its place, size and age.
- **Ticked by default: only what comes back by itself.** Caches of apps you used this week stay unticked.
- **Things you pick by hand go to the Trash**, with a Put back button.
- **Checked twice.** Open apps, running projects and protected folders are refused again right before removing.
- **Of every set of copies, the oldest stays.**
- **Everything is written down** in a history file on your Mac.

It is young software that removes files. Keep a backup, as you should anyway, and read the list before you click.

## Private

MojoClean collects nothing. It goes online only when you click: the speed test uses Apple's servers, and the package check sends package names and versions, never your code or file names. Details are in [SECURITY.md](SECURITY.md).

## What comes next

App updates, similar photos, more languages for build leftovers, Docker, startup items, and a signed download. The full list is in [docs/PLAN.md](docs/PLAN.md).

## Take part

Ideas, bug reports, translations and code are all welcome. [CONTRIBUTING.md](CONTRIBUTING.md) gets you running in five minutes, with a demo mode that never touches your own files. Please read the [code of conduct](CODE_OF_CONDUCT.md) too.

## License and credit

Made by **Sachin Sharma** · [sachinsharma.dev](https://sachinsharma.dev) · [@maisachinsharmahu](https://github.com/maisachinsharmahu)

[Apache License 2.0](LICENSE). Use it, change it, share it, even sell what you build with it. In return, **keep the credit**: the [NOTICE](NOTICE) file with my name has to travel with your version. Please give that version its own name and icon.

Thanks to the projects MojoClean stands on: [THIRD-PARTY.md](THIRD-PARTY.md).
