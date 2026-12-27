# Benchmarks

Only measured numbers go here, with how they were taken. They feed the showcase page.

Machine: 10 cores, 16 GB memory, macOS (Darwin 25.3.0). Other apps were open.

## Folder measuring (27 Dec 2026)

`~/.npm/_cacache` and `~/.pub-cache/hosted`: 159,365 files. File lists already in the system's cache.

| Tool | Time | Bytes reported |
|---|---|---|
| `du -sk` (one run) | 21.5 s | 12,801,245,184 |
| MojoClean, 1 thread (2 runs) | 20.8 s, 21.1 s | 12,801,245,184 |
| MojoClean, 8 threads (2 runs) | 3.6 s, 3.1 s | 12,801,245,184 |

Repeat with `MojoClean bench <folder>...`; `MOJO_THREADS` sets the thread count.

## Full first scan (27 Dec 2026)

Home folder and one external SSD, with a heavy unrelated job running: 51 to 53 s,
19 MB peak memory footprint. To be repeated on a quiet machine.

After measuring categories side by side (one run, other apps open): 36.6 s, 20 MB peak.

## CleanMyMac 5, for comparison (27 Dec 2026)

Window open: 604 to 694 MB for the app, 465 MB for its health monitor, 50 MB for its menu.
