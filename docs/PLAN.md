# Plan

Everything asked for, and what is done. A feature is done only when it is tested in the real app.

## Look
- [x] Mojo, our own character, with moods
- [x] Sidebar layout, read left to right, roomy
- [x] Colour Lab: 12 themes, 9 background styles, own colours, Mojo's colour, shuffle
- [x] Glass 3D symbols and glass cards
- [x] Light and dark mode, with 12 separate dark themes

## CleanMyMac parity
- [x] Smart Scan, cleanup with review, simulators, heavy apps with quit, space map
- [x] Applications: uninstall with leftovers, unused apps, left-behind files
- [ ] Applications: updates
- [x] Clutter: large files, copies (byte for byte), old downloads, screenshots
- [ ] Clutter: similar photos
- [ ] Startup items, maintenance tasks
- [x] Protection: macOS guards, what starts by itself, apps by unknown makers. Says plainly that it is not an antivirus
- [ ] Protection: privacy clean-up, app permissions
- [ ] Mail attachments, unused languages, universal binaries
- [x] Menu bar panel: disk, memory, processor and temperature, network speed, connected devices with eject, heaviest apps, one suggestion a day
- [ ] Runs all day: target under 30 MB. Automatic cleaning is off until the user turns it on, and touches only safe items

## Developer Care
- [x] Old node_modules and build output for JavaScript, Rust, Flutter, iOS, Gradle, Python
- [ ] More languages: Go, Java (Maven), .NET, PHP, Ruby, Swift, C++ (CMake), Elixir, Haskell, Zig, Unity, Unreal
- [x] Old tool versions, the newest and the one in use always stay
- [x] Known vulnerabilities from lock files, checked live with OSV.dev, only after a yes
- [ ] Outdated global packages: npm, pip, cargo, Homebrew
- [ ] Homebrew: outdated, unused dependencies, old downloads, doctor
- [ ] Docker: unused images, volumes and build cache
- [x] Forgotten dev servers holding a port
- [x] Git: repositories with work not pushed
- [ ] Huge .git folders

### Going online
Nothing is sent until the user agrees. The request goes from their own Mac straight to the package
service. The consent screen lists exactly what is sent: package names and versions, never code, file
names, paths or anything about the user. Private package names can be left out. It can be turned off again.

## At the end
- [ ] Benchmarks on a quiet machine (see BENCHMARKS.md) and a showcase page

## Cleanup filters

- [x] Each disk on its own: used, free, junk, picked, free after cleaning
- [x] Untouched for 1 month, 6 months, 1 year, 2 years, then pick all at once
- [x] Find by name, biggest or oldest first, everything in one list
- [x] Clean removes only what the filter shows
- [ ] Remember the last filter; saved rules such as "projects older than a year, every month"

## Look (one theme, since 27 Dec 2026)

- [x] Light and warm: mango orange, one soft colour per page, white cards, no glows. Figtree, M logo, Mojo with the Mac, real app icons, tool logos (Simple Icons, CC0). Dark versions were tried and dropped
- [x] Work pages have a slim sidebar with icons only. A scan opens the review directly, Back leads to the summary
- [x] Opening: a mango drop falls and becomes the sun, then the Mac and Mojo land
- [x] Space Map: ring with the biggest folders, list with everything, live count while measuring
- [x] Every page has Back, its name, Find and Sort by in one bar

## Smart Scan (28 Dec 2026)

- It is for every day, so it never offers what must be built or downloaded again. Build folders, npm, Gradle and Xcode live only on the Developer page, under Build leftovers.
- Caches of apps used in the last 7 days are shown but not picked: clearing them makes the app slower.
- It looks for copies only in Downloads and Desktop. The Clutter page can look everywhere.
- Cards: waiting is brown and dim, working is larger with half its colour, done is full colour. The 3D toys (`art/render.py t-<page> 320 40 14`) turn while their card works.
- The line below shows the file being read and the files a second (`src/now.rs`).

## Safety rules (tested, see `src/clean.rs` and `src/guard.rs`)

- Only things that can be made again are deleted. Everything else can at most go to the Trash
- Folders with files committed to Git are never listed
- Running projects, open apps and booted simulators are refused, checked again right before removing
- Python environments without a package list, finished apps (APK, IPA) and simulators are marked "Look first" and never picked in bulk
- Every removal is written to `~/Library/Application Support/MojoClean/history.log`
- `MojoClean audit` lists everything a scan offers, one line each, and removes nothing

## Space Map engine (28 Dec 2026)

`src/map.rs` keeps the size of every folder of a disk; `src/changes.rs` asks FSEvents which folders changed, so only those are read again. Files with several names are shared evenly between them. Saved in `~/Library/Caches/MojoClean`.

| `MojoClean map <folder>` | Folders | Files | First read | Later |
|---|---|---|---|---|
| Home folder (inside disk) | 215,212 | 1.13 million | 9.5 s | 0.2 s |
| SSD over USB | 759,356 | 6.1 million | 90 s | 0.6 s |

Measured on an M4 while other programs were running.

## Picking by hand in Space Map

- `src/picked.rs`: hand-picked things only go to the Trash, and "Put back" returns the last ones without replacing anything. Every pick is checked again just before it moves.
- Locked: protected home folders, macOS's hidden folders on a disk, MojoClean itself, folders that a link on this Mac leads into, anything a running program uses.
- Not yet tried for real: the final move to the Trash and "Put back" (the checks before it have a test).

## Menu bar

`src/bar.rs` is what starts and stays on; it is native and reads nothing until clicked. The window is a second process (`MojoClean window <page>`), told what to show through its standard input; it quits when the icon quits.

`src/sense.rs` gives the readings: memory split, each core, heat sensors, network, Bluetooth, and Apple's `networkQuality` for the speed test (only on a click). "Free up memory" lets a throwaway process ask for memory until macOS's first sign of pressure, at most 8 s, never with under 8 GB of disk left. Measured on 28 Dec 2026: 1.1 GB gained in 5 s, nothing moved to swap; the panel uses about 4% of one core while open, 0% closed, 26 MB after use.

Dark is the standard look; `~/Library/Application Support/MojoClean/light` exists when light was chosen.
