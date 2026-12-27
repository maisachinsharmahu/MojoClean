# Benchmarks

Only measured numbers, with the way to repeat them.

**Machine:** Apple M4, 10 cores, 16 GB, macOS 26.3.1, 28 December 2026. Other apps were open, so a quiet Mac should do a little better. MB and GB are decimal (1 MB = 1,000,000 bytes).

## Size

| | |
|---|---|
| Program | 3.4 MB |
| Whole app | 4.7 MB |
| Zipped | 3.9 MB |

## Measuring folders

144,653 files in two package folders. File lists were already in the system's cache for every run.

| Tool | Runs | Bytes reported |
|---|---|---|
| `du -sk`, part of macOS | 13.3 s, 18.4 s | 4,670,537,728 |
| MojoClean, 1 thread | 18.3 s, 19.2 s | 4,670,537,728 |
| **MojoClean** | **2.2 s, 2.4 s, 3.0 s** | 4,670,537,728 |

The same answer to the byte, about six times sooner. The speed comes from reading folders side by side; one thread alone is no faster than `du`.

Repeat it: `MojoClean bench <folder>...`, with `MOJO_THREADS=1` for one thread.

## Each scan

Three runs each, on a Mac with 76 apps.

| Scan | Time |
|---|---|
| Everyday junk | 0.3 to 0.7 s |
| Protection | 0.5 to 0.6 s |
| Clutter in Downloads and Desktop | 0.5 to 0.6 s |
| Applications, with the files each one keeps | 5.8 to 6.4 s |

In the window every card is shown for at least 0.9 s, so you can see what it does. Everyday junk took 0.95 s on its very first run. Developer leftovers across a home folder and a full external SSD take about a minute.

## Space Map

| Home folder: 215,520 folders, 1.14 million files, 104 GB | |
|---|---|
| First read | 9.3 s |
| Every later visit | 0.3 s |

Repeat it: `MojoClean map <folder>`.

## Memory

Apple's `footprint`, right after opening.

| | |
|---|---|
| Menu bar icon, window closed | 10 to 11 MB |
| Menu bar icon after using its panel | about 32 MB |
| Window, only while it is open | 38 to 57 MB, plus 68 MB in WebKit's helper processes |

The window is a process of its own. Closing it gives all of its memory back.

## Internet speed test

1.4 to 2.1 s in four runs on a 1 Gbit line, about 935 Mbps down.

## Next to CleanMyMac

Sizes and price are MacPaw's own published numbers, read on 28 December 2026.

| | MojoClean 0.1.0 | CleanMyMac 5 | Source |
|---|---|---|---|
| Space on disk | 4.7 MB | 320 MB | [macpaw.com/cleanmymac](https://macpaw.com/cleanmymac), system requirements |
| Download | 3.9 MB | 192 MB | size of MacPaw's installer, version 5.3.1 |
| Price | free | from $3.33 a month | [macpaw.com/cleanmymac](https://macpaw.com/cleanmymac) |

Speed and memory of the two were **not** compared. A fair race needs both on the same Mac, freshly installed, over the same files. If you do that, please share your numbers.
