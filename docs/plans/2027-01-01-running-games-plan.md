# Running games: how it is built

Implements [the design](2027-01-01-running-games-design.md). Each step starts with a test that fails.

| Step | Files | What it gives |
|---|---|---|
| 1. Window tests | `ui/window_tests.rs` | A renderer without the debug layer |
| 2. The log | `clients/game_log.rs`, `clients/launch.rs`, launchers, `controller.rs` | `Logs` keeps one file per start and `starts.json`; `GameLog` is one of them; `How { wrapper, log }` replaces `&Wrapper` where a game starts |
| 3. Stop | `clients/launch.rs`, `platform/*`, `ui/play_panel.rs`, `ui/simple.rs` | `Running::stop: Stop`; `Family::close`, `end` and `is_playing` |
| 4. Message and What happened | `controller.rs`, `ui/messages.rs`, `ui/what_happened.rs`, `feeds/loader.rs` | `Event::GameClosed { id, end: GameEnd }`; the window reads through the loader |
| 5. Folders | `ui/settings.rs`, `platform` | `Open folder` |
| 6. The rest | README, CHANGELOG, smoke test, pictures, review | |

## Rules for every step

- A log never stops a game from starting: without one, the output is thrown away as before.
- What the window shows, copies, and keeps after the end has no login in it. Two nets: the values of that start, and the shape
  of a login.
- When an account is removed, the logs of its characters go too.
- Which programs are the game's own: the one that was started, and those in the folders of Lodestone, RuneLite, HDOS and
  Jagex. On macOS all of the group, because the system opens a browser there.
- RuneScape's helper on macOS is never ended first: it ends the held launcher.

## To look at in the review

- A game that goes on when Lodestone closes, and one that is still going when it opens again
- A full disk, a `logs` folder that can't be written, a damaged `starts.json`
- Two games of the same client that end at once
- Stop while a launcher still downloads, and a click on Stop twice
- A removed account while its game runs
