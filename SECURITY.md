# Security

MojoClean removes files, so a mistake here matters.

**Found a hole, or a way to make it remove something it should not?** Please do not open a public issue. Use [Report a vulnerability](https://github.com/maisachinsharmahu/MojoClean/security/advisories/new), which only the maintainer can see. Say which version you use, the steps, and what happened. Please leave out real file names.

Only the newest version gets fixes.

## What it promises

- **No account, no tracking, no ads.** Nothing about you or your Mac is collected.
- **It goes online only for two things, each after a click:** the speed test, which uses Apple's servers, and the package check on the Developer page. The check sends names and versions of public packages to [osv.dev](https://osv.dev); Homebrew and npm ask their own servers for updates.
- **It never asks for your password** and does not run as administrator.
- **Every removal is written down** in `~/Library/Application Support/MojoClean/history.log`, on your Mac only.
- **It is not an antivirus.** The Protection page checks macOS's own guards, what starts by itself, and who signed your apps. It does not look for malware.
