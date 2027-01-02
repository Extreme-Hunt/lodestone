# When is it good enough?

What Lodestone aims for, per concern, and how to check it. A review compares the code with this page.

## What wins

When two of these pull in different directions, the higher one wins.

1. **The user's logins stay secret.** Better a game that doesn't start than a login that others can read.
2. **Nothing of the user's gets lost:** logins, settings, RuneLite profiles, game data.
3. **Only checked programs start.** Not checked and no way to check: say so, and only on the user's own choice.
4. **It works and says what is wrong,** also without a network, with a full disk or after a crash.
5. **Simple code.** Fewer lines and parts, over speed and over options nobody asked for.
6. **Speed and size.**

## Targets

| Concern | Target | Check |
|---|---|---|
| Correctness | Every bug that is fixed has a test that failed first | the commit |
| Errors | No `unwrap`, `expect` or `panic!` on input from a file, the network or the system. Every failure that the user notices has a text that says what to do. Causes that the window leaves out are in `log.txt` | search, tests |
| Concurrency | The window never waits for the network or another program, and for the disk only for something tiny that the user clicked. One worker changes the logins and settings | review |
| Data | A file is replaced in one step. Stopping at any moment leaves the old or the new one. Files of 0.5.0 still load | tests |
| Security | No login in a command line, an environment that others can read, a log or an error text. Every download over HTTPS, limited in size, and checked before it runs | tests, review |
| Privacy | No usage data, no account names or logins in `log.txt`. The README names every address that Lodestone contacts | search |
| Data that stays | `docs/files.md` says what is kept, where, and how to remove it. Nothing of a removed account stays behind | tests |
| Supply chain | No known vulnerability in a dependency that is used. No unused dependency. Licences fit GPL-3.0-or-later. Actions pinned by commit | `cargo deny` for every release, `cargo machete`, `packaging/licences` |
| Misuse | At most one start per click, for a group one for each of its characters. No polling faster than once a minute, except of the servers: every 30 seconds around announced work, and for the first 2 minutes without an answer | review |
| Speed | A frame without changes costs no redraw. Waiting costs the processor and the battery next to nothing: Lodestone looks at running games once a second, and at nothing else that often. Opens within 2 seconds. A start checks files in under 2 seconds | measuring |
| Size | Program under 40 MB per processor (on a Mac it holds two). Pictures and news on the disk are limited in number and age | measuring |
| Readable and simple | No dead code, no option without a use, comments say why. A name says what it is | clippy, review |
| Structure | Code per system only in `src/platform`. The window knows no files or network, only commands and events | review |
| Tests | Every rule in this table about logins, checks and data has a test. The suite takes under a minute | `cargo test` |
| Finding problems | `log.txt` shows the cause of every failed start, download and update | review |
| Going back | A bad release can be undone within an hour, and nobody's logins or settings get lost by it: see [developing.md](developing.md#when-a-release-is-bad) | by hand |
| Recovery | When a game's maker can't be reached, the installed one still starts; only signing in to Jagex needs the internet. A failed update leaves the old version | tests |
| Systems | Windows 10, Ubuntu 22.04 and macOS 15, or newer. Clippy without warnings on all three | CI, for the Mac at the latest before a release |
| Using it | Everything works with only the keyboard, and has a name for a screen reader. Text has a contrast of 4.5:1. Nothing is cut off at 720 by 560 | tests; `pictures_of_every_state` to look at |
| Language | English only. Names with any letters show and work, and a folder whose name Java can’t read is refused with a message that says so. Times say their time zone | by looking, as other alphabets come from the system's fonts |
| Law | GPL notice and licences of everything that is shipped. Says that it isn't Jagex's | release |

Not a goal: many users at once, a server, translations, touch screens.
