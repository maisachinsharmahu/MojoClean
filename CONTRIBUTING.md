# Contributing to MojoClean

Thank you for looking in here. Bug reports, ideas, translations, code and better words are all welcome, and small changes are the easiest to say yes to.

## Set up

You need a Mac with macOS 13 or newer, the Xcode command line tools and [Rust](https://rustup.rs). The right Rust version installs itself from `rust-toolchain.toml`.

```bash
git clone https://github.com/maisachinsharmahu/MojoClean.git
cd MojoClean
cargo test
bash scripts/build_app.sh
open dist/MojoClean.app
```

## Work without touching your own files

Demo mode shows an invented Mac. It reads nothing real and removes nothing, which makes it the right place for design work and screenshots:

```bash
cargo build
MOJO_DEMO=1 target/debug/MojoClean window smart
```

The invented files are in `demo/data.json`, written by `demo/make.py`.

`MojoClean audit` lists everything a real scan would offer, one line each, and removes nothing. Run it after changing a scan rule.

## The one rule that matters

**A cleaner may never remove something a person needed.** When you are unsure, leave it out.

- Tick by default only what is made again by itself, without slowing anyone down tomorrow.
- Everything a person made can go to the Trash at most, never away for good.
- Check again right before removing. Things change between the scan and the click.
- Nothing goes online without a clear yes, and the screen says exactly what is sent.
- Every new cleaning rule needs a test that shows what it must **not** touch.

Developer leftovers never go into Smart Scan. It is for every day, and nobody wants to rebuild a project each morning.

## Before you open a pull request

```bash
cargo fmt
cargo clippy --all-targets
cargo test
```

- One idea per pull request.
- Say what changed for the person using the app, and how you checked it.
- Add a picture for anything visible, taken in demo mode.
- A speed claim needs numbers: the command, the machine, and before and after.
- Please talk about new dependencies first. There are only nine, and that is on purpose.

## Never share real file names

Use demo mode for pictures. In logs and reports, replace names and folders. `history.log` and the output of `audit` contain your real paths.

## Where things are

[docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) explains every file in a line. [docs/PLAN.md](docs/PLAN.md) lists what is still open. Good first pieces:

- another language for build leftovers (Go, Maven, .NET, PHP, Ruby, Swift, CMake)
- unused Docker images and build cache
- finding similar photos
- translating the window

## License and credit

Your contribution is shared under the [Apache License 2.0](LICENSE), like the rest. You keep your copyright, and your name stays in the Git history and on the contributors page.
