# How MojoClean is built

One Rust program, two processes. The menu bar icon is native and stays on all day. The window is a second copy of the same program (`MojoClean window <page>`), so its memory is given back when you close it.

```mermaid
flowchart LR
  bar["Menu bar process"] -->|starts, sends a page name| win["Window process"]
  win -->|hosts| page["ui/index.html in WKWebView"]
  page -->|"ask('scan')"| win
  win -->|"mojo.progress(…)"| page
  win --> scan["Scanners"]
  scan --> bulk["bulk.rs reads folders"]
  win --> clean["clean.rs, picked.rs remove"]
  clean --> guard["guard.rs may say no"]
```

The page is one file without a framework or a build step. A strict content policy keeps it from loading anything from the internet, and everything it wants goes through `command()` in `src/window.rs`.

## The files

| File | What it does |
|---|---|
| `main.rs` | Picks a mode: menu bar, window, or a terminal command |
| `bar.rs`, `pop.rs` | The menu bar panel, and Mojo's button at the edge of the window |
| `window.rs` | The window, and the bridge between the page and Rust |
| `bulk.rs` | Reads whole folders in one system call (`getattrlistbulk`) |
| `size.rs` | Measures many folders in parallel; files with several names count once |
| `junk.rs` | Everyday junk and developer leftovers, as two separate scans |
| `apps.rs`, `clutter.rs`, `dev.rs`, `protect.rs` | The pages of the same name |
| `whatsapp.rs` | WhatsApp files by chat. Reads its list with the SQLite of macOS, read only |
| `preview.rs` | Small pictures of files through Quick Look, and playing voice messages |
| `map.rs`, `changes.rs` | Space Map: remembers every folder, then reads only what FSEvents says has changed |
| `clean.rs`, `picked.rs`, `guard.rs` | Removing, moving to the Trash, putting back, and refusing |
| `procs.rs`, `sense.rs` | Memory, processor, heat, network, disks, speed test |
| `inside.rs` | The tree inside an archive or a folder, read without unpacking |
| `now.rs` | The file being read right now, for the live line |
| `settings.rs`, `mac.rs` | Choices that are remembered; app icons and quitting apps |
| `demo.rs` | The invented Mac for pictures, in development builds only |

## Why it is fast

- **One call for a whole folder.** `getattrlistbulk` returns names and sizes together, instead of one question for every file.
- **Threads where they help.** Folder reading waits on the disk, so several folders are read at once.
- **Copies in three steps.** Files are compared only if their size matches, then a sample, and only then every byte.
- **Space Map does not start over.** The second visit reads only folders that changed.

## Terminal commands

| Command | |
|---|---|
| `MojoClean report` | A read-only summary |
| `MojoClean audit` | Every single thing a scan offers. Removes nothing |
| `MojoClean bench <folder>...` | Times folder measuring |
| `MojoClean map <folder>` | Times Space Map |
