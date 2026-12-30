# Dock icons Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** On macOS every character's game client runs from its own copy of the app, so it keeps its Dock icon when the Dock restarts.

**Architecture:** `copies.rs` makes, checks and replaces copies of RuneLite and the official Old School client. `rs3_game.rs` runs RuneScape 3 from an app per character. `runelite.rs` keeps an original RuneLite from the official `.dmg`. The macOS launcher joins them: get the original, make the copy ready, start the copy with the commands it uses today.

**Tech Stack:** Rust 2024, egui, Security.framework, `rustix`, and macOS's own `cp`, `hdiutil`, `ditto`, `plutil`.

**Spec:** [2026-12-30-1-dock-icons-design.md](2026-12-30-1-dock-icons-design.md)

## Global Constraints

- macOS only: Windows and Linux behave exactly as before. No setting for it.
- Never replace or remove a copy that is in use, never change the user's own `RuneLite.app`, never remove a quarantine mark.
- Every check runs before the start. No new crates.
- Copies keep their app name: `RuneLite.app`, `osclient.app`.
- Everything is in `platform::data_dir()`: `runelite/{installed.json,original/,options/}` and `characters/<id>/`.
- The repo is public: no names of users, characters or employers in files or commits. No attribution lines in commits.
- Before each commit: `cargo fmt --check`, `cargo clippy --all-targets --locked -- -D warnings`, `cargo test --locked`.

## Review Focus

1. Lodestone was closed while it made a copy: the next start works and leaves nothing behind. (Task 2)
2. The path has spaces or accents, or the Lodestone folder is a link to another disk: a running copy is still seen as in use. (Task 2)
3. The disk is full halfway a new copy: the old copy is still there and whole. (Task 2)
4. A release on GitHub has no `.dmg` for this Mac: the installed version starts, with a note. (Task 3)
5. The clock was set back: the daily look-up still happens. (Task 3)

---

### Task 0: Trial with real logins

Decides whether the rest is built. Done with a script that Lodestone 0.5.0 starts through its launch command, so that
macOS sees Lodestone as the one that copies and replaces.

Done on 30 December 2026: all of it passed for RuneLite and the official Old School client. RuneScape 3 needed another way,
which passed too. The results are in the design.

### Task 1: Full check of an original, and one way to open a .dmg

**Files:**
- Create: `src/platform/macos/disk.rs`
- Modify: `src/platform/macos/{mod,update,verify}.rs`

**Interfaces:**
- Produces: `disk::Disk::open(dmg: &Path) -> std::io::Result<Disk>` and `Disk::path(&self) -> &Path`; it closes when dropped. `verify::verify_runelite_original(app: &Path) -> Result<(), VerifyError>`. In `update.rs` tests: `pub(super) fn app(at: &Path, text: &str)` and a new `pub(super) fn dmg(source: &Path, file: &Path)`, taken from the existing test.

- [ ] **Step 1:** In `verify.rs`, split what `verify_runelite` tolerates into `fn runelite_with(app, is_original: bool)`, and write the ignored test `an_original_may_not_have_a_changed_config`: copy the app in `LODESTONE_TEST_RUNELITE_APP`, assert that both checks pass; append a space to `Contents/Resources/config.json`, assert `verify_runelite` is `Ok` and `verify_runelite_original` is `BadSignature`.
- [ ] **Step 2:** Run it with an app from the official `.dmg`. Expected: FAIL, `verify_runelite_original` not found.
- [ ] **Step 3:** Implement it: the same requirement and `full_check()`, with `|_, _| false`.
- [ ] **Step 4:** Move `Disk` out of `update.rs` unchanged in behaviour; `update.rs` maps an error to its present text "the download couldn’t be opened".
- [ ] **Step 5:** Run the ignored test and `cargo test --locked platform::macos`. Expected: PASS, including the existing update tests.
- [ ] **Step 6:** Commit: `Share opening a .dmg, and check an original RuneLite in full`.

### Task 2: Copies

**Files:**
- Create: `src/platform/macos/copies.rs` (tests inside)
- Modify: `src/platform/macos/mod.rs`, `src/clients/launch.rs` (`LaunchError`)

**Interfaces:**
- Consumes: the test helper `app` of Task 1.
- Produces:

```rust
pub struct App {
    pub name: &'static str,                                // "RuneLite.app"
    pub check: fn(&Path) -> Result<(), VerifyError>,       // of a copy
    pub is_outdated: fn(copy: &Path, original: &Path) -> bool,
}
/// Digits only and at most 20: the id itself. Otherwise `sha256_hex` of it.
pub fn folder_name(character_id: &str) -> String;
/// Whether a program runs from inside `app`.
pub fn is_in_use(app: &Path) -> bool;
/// The checked copy in `folder`, made or made again where needed.
pub fn ready(app: &App, original: &Path, folder: &Path) -> Result<PathBuf, LaunchError>;
/// Removes the folders in `characters` of ids that aren't in `keep`.
pub fn keep_only(characters: &Path, keep: &[String]);
/// `CFBundleShortVersionString` as numbers; `None` when it can't be read.
pub fn version(app: &Path) -> Option<Vec<u64>>;
pub fn older_version(copy: &Path, original: &Path) -> bool;   // RuneLite
pub fn other_program(copy: &Path, original: &Path, exe: &str) -> bool; // osclient
```

- `LaunchError::CopyInUse(&'static str)`: "{0} was changed while it runs, so it can't be checked — close that client first".

Decisions:
- Order in `ready`: remove a leftover `.new-<name>`; if there is no copy, or it isn't in use and is outdated or fails `check`, make it; then `check` the result. Fails and in use: `CopyInUse`. Fails after it was made: that `VerifyError`.
- Making: `/bin/cp -Rcp` to `.new-<name>` in the same folder, then `renameat_with` with `EXCHANGE`, or `NOREPLACE` when there is no copy; then remove `.new-<name>`, which now is the old one.
- `is_in_use` lists programs with `proc_listallpids` and `proc_pidpath` (declared `extern "C"`, as `verify.rs` does), and compares with the canonical path of `app`.
- `version` uses `/usr/bin/plutil`, not `CFBundle`: that remembers a path's old contents after a replacement.
- `other_program` compares the bytes of the main program. Its signature covers `Info.plist` and the list of all resources, so any other release differs.
- `keep_only` only touches names that `folder_name` can give, and skips a folder with any app in use.

- [ ] **Step 1: Write the failing tests** (apps from the helper; the check is `codesign --verify --strict`; a "client" is a copy of `/bin/sleep` as the main program, signed again)

```rust
fn only_ids_of_digits_are_used_as_they_are()
    // "123456789" and 20 nines: the same. "", "..", "a/b", "12a", 21 digits, "１２": 64 hex digits
fn each_character_gets_its_own_copy_with_the_apps_name()
    // two folders, both end in "RuneLite.app", contents equal the original
fn a_changed_copy_is_made_again()             // an added settings.json; a changed resource
fn an_outdated_copy_is_replaced_but_a_newer_one_stays()   // 2.8.0 -> 2.8.1; 2.8.10 stays over 2.8.9
fn another_release_of_the_old_school_client_replaces_the_copy()
fn a_copy_in_use_is_left_alone()              // outdated and in use: same inode, Ok
fn a_changed_copy_in_use_is_refused()         // Err(CopyInUse("RuneLite.app"))
fn in_use_is_seen_through_a_link_and_with_spaces_and_accents()
fn a_leftover_of_an_interrupted_copy_is_no_problem()      // half a .new-RuneLite.app: Ok, and gone after
fn a_copy_that_cannot_be_made_leaves_the_old_one()        // the original is gone: Err, old one intact
fn copies_of_characters_that_are_gone_are_removed_unless_in_use()  // "notes" in the same folder stays
```

- [ ] **Step 2:** `cargo test --locked copies`. Expected: FAIL, module not found.
- [ ] **Step 3:** Implement the functions above.
- [ ] **Step 4:** `cargo test --locked copies`. Expected: 11 passed.
- [ ] **Step 5:** Commit: `Copies of game clients, one for each character (macOS)`.

### Task 3: The original RuneLite

**Files:**
- Create: `src/platform/macos/runelite.rs` (tests inside)
- Modify: `src/clients/runelite/release.rs`, `src/clients/runelite/mod.rs`, `src/platform/macos/mod.rs`

**Interfaces:**
- Consumes: `Disk` and `verify_runelite_original` (Task 1), `Web`, `Step`, `sha256_hex`, `files::replace`.
- Produces: `release::latest_runelite_file(json: &[u8], name: &str) -> Result<Release, RuneLiteError>`; `latest_runelite` calls it with `"RuneLite.jar"`. In `runelite.rs`:

```rust
pub struct Getting<'a> {
    pub web: &'a dyn Web,
    pub dir: &'a Path,                                  // <data>/runelite
    pub check: fn(&Path) -> Result<(), VerifyError>,    // verify_runelite_original
    pub is_arm: bool,
}
impl Getting<'_> {
    pub fn ensure(&self, now: i64, tell: &dyn Fn(Step)) -> Result<PathBuf, RuneLiteError>;
}
pub fn installed_version(dir: &Path) -> Option<String>;  // from installed.json, for display
pub fn is_arm() -> bool;  // `sysctl -n hw.optional.arm64` is 1, so also right under Rosetta
```

Decisions:
- `installed.json` is `{checked, version, sha256}`, written last with `files::replace`.
- The original is usable when `check` passes. A look-up is due when it isn't usable, or when `now - checked` is outside `0..DAY`. The same checksum as recorded: only `checked` is renewed.
- The `.dmg` goes to `<dir>/new.dmg`, at most 100 MB, and is removed afterwards, also on failure. The app goes to `original/.new-RuneLite.app` with `ditto`, is checked there, and then takes its place as in Task 2.
- A failed look-up or download with a usable original gives that one, with the note that `install.rs` has: "Couldn't update RuneLite ({reason}); using the installed version". `RuneLiteError::reason` becomes `pub`.

- [ ] **Step 1: Write the failing tests** (`FakeWeb`; a `.dmg` from the Task 1 helper)

```rust
// release.rs
fn the_dmg_is_found_by_its_name()             // both names; a name that isn't there: Malformed
// runelite.rs
fn each_processor_gets_its_own_dmg()          // RuneLite-aarch64.dmg, RuneLite-x64.dmg
fn the_first_time_it_is_downloaded_with_progress()   // Downloading{bytes}, version "2.8.1", no new.dmg left
fn within_a_day_nothing_is_asked()            // 0 calls; after a day 1; after the clock was set back 1
fn a_wrong_checksum_or_signature_leaves_nothing()    // Err; no original, no record, no new.dmg
fn a_newer_release_takes_its_place()
fn without_internet_the_installed_one_is_used_with_a_note()
fn a_release_without_a_dmg_for_this_mac_uses_the_installed_one()
fn a_damaged_original_is_downloaded_again()   // with the note of install.rs, also within a day
```

- [ ] **Step 2:** `cargo test --locked runelite`. Expected: the new ones FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** `cargo test --locked runelite`. Expected: PASS, including the existing ones for the jar.
- [ ] **Step 5:** Commit: `Get RuneLite for macOS from its official release`.

### Task 4: Start the copies

**Files:**
- Modify: `src/platform/macos/{launch,mod}.rs`, `src/clients/mod.rs`, `src/controller.rs`

**Interfaces:**
- Consumes: Tasks 2 and 3.
- Produces: `SystemLauncher { dir: PathBuf, web: Box<dyn Web> }`, made in `system_launcher()` with `data_dir()` and `HttpWeb::new()`. `Launcher::keep_copies_of(&self, character_ids: &[String]) {}` with an empty default.

Decisions:
- `runelite`, no own app: `Getting::ensure`, `copies::ready` in `characters/<id>`, then the present `launch_runelite_with` on the copy: its Java options are checked there and are never repaired.
- `runelite`, own app: as today, without copies.
- If `ensure` fails with `RuneLiteError::Download` and an installed RuneLite.app is found, start that one directly, with `Step::Note("Couldn't download RuneLite; using the installed RuneLite.app")`. Any other error is shown.
- `configure_runelite` does the same with the folder `runelite/options`.
- `old_school`: check the installed app in full, `copies::ready`, then the present command on the copy. The Rosetta check stays. `rs3` is Task 6.
- The look-up of an installed RuneLite uses `URLsForApplicationsWithBundleIdentifier` and takes the first outside `dir`, compared by canonical path. `find_runelite(None)` gives `runelite/original/RuneLite.app` when it exists.
- `runelite_version()` gives `installed_version`.
- The controller calls `keep_copies_of` with all characters in the settings after a successful `launch` and `remove`.
- The text of `Step::Downloading` says "RuneLite" where `platform::CHOOSES_RUNELITE`, else "RuneLite and Java". `InvalidRuneLiteOverride`: "The RuneLite you chose in Settings isn't valid — choose it again or click Use official".

- [ ] **Step 1: Write the failing tests**

```rust
// launch.rs
fn the_lookup_skips_our_own_copies()          // [<dir>/characters/1/RuneLite.app, /Applications/RuneLite.app] -> the second; also through a link
fn an_own_app_is_started_itself()             // no request to the web, nothing made in dir
fn without_a_download_the_installed_app_is_used_with_a_note()
fn a_wrong_checksum_does_not_fall_back()
fn a_forbidden_java_option_in_a_copy_is_refused_and_stays()   // ForbiddenVmArg twice in a row
// controller.rs
fn copies_are_kept_for_the_characters_that_are_there()  // after Remove: only ids of the other account
```

The existing busy test expects "Downloading RuneLite and Java (~48 MB)…"; on macOS that becomes "Downloading RuneLite (~48 MB)…".

- [ ] **Step 2:** `cargo test --locked`. Expected: the new ones FAIL.
- [ ] **Step 3:** Implement. Keep `launch_runelite_with` and its order test as they are.
- [ ] **Step 4:** Extend the ignored `live_installs_verify` with RuneLite for both processors: download, check, and make a copy that passes.
- [ ] **Step 5:** `cargo test --locked`, then `cargo test --locked --lib live_installs -- --ignored`. Expected: PASS.
- [ ] **Step 6:** Commit: `Start every character's client from its own copy (macOS)`.

### Task 5: Settings and texts

**Files:**
- Modify: `src/ui/settings.rs`, `src/ui/window_tests.rs`, `src/platform/macos/mod.rs` (comment of `CHOOSES_RUNELITE`), `README.md`, `docs/developing.md`, `docs/smoke-test.md`, `CHANGELOG.md`

Exact copy, for the entry "RuneLite" on macOS:

| State | Text | Buttons |
|---|---|---|
| Official, installed | "Official version 2.8.1, with a Dock icon for each character" | Choose |
| Official, not yet | "Not installed yet. The first start downloads it." | Choose |
| Own app | "Using <path>. Clients can share one Dock icon" | Choose, Use official |
| Own app, not there | "The RuneLite.app you chose isn’t there. Choose it again or use the official one." | Choose, Use official |

- [ ] **Step 1:** Write window tests for the four rows: the text and the buttons; Use official sends `SetRuneLiteApp { path: None }`.
- [ ] **Step 2:** `cargo test --locked window_tests`. Expected: FAIL.
- [ ] **Step 3:** Implement in `runelite_choice`.
- [ ] **Step 4:** `cargo test --locked window_tests`. Expected: PASS.
- [ ] **Step 5:** Docs: the README table and "Where things are" (RuneLite is downloaded, about 43 MB); `developing.md` (the three new files, and why copies); the smoke test (the six items by hand of the design, and row 15 now changes a copy of the character); the changelog, new version: "**Dock icons:** on a Mac every character's game now keeps its own icon in the Dock, also when the Dock restarts. RuneLite no longer has to be installed: Lodestone downloads the official one, once for all characters."
- [ ] **Step 6:** Commit: `Say how RuneLite is installed on macOS now`.

### Task 6: RuneScape 3 from its own app

**Files:**
- Create: `src/platform/macos/rs3_game.rs` (tests inside)
- Modify: `src/main.rs` (the helper's argument, next to the sign-in helper), `src/platform/macos/{launch,mod}.rs`, `README.md`, `docs/smoke-test.md`, `CHANGELOG.md`

**Interfaces:**
- Consumes: `copies::{folder_name, is_in_use}` (Task 2).
- Produces:

```rust
pub const HELPER: &str = "--rs3-game";
/// The command of the helper: this program, HELPER, the installed app, the character's folder, then Jagex's arguments.
pub fn command(exe: &Path, app: &Path, folder: &Path, id: &LaunchIdentity) -> Command;
/// Makes the app, the link and, the first time, the preferences.
pub fn prepare(folder: &Path, user_home: &Path) -> std::io::Result<()>;
/// The helper's work; returns when the game has ended.
pub fn run(app: &Path, folder: &Path, user_home: &Path, args: &[OsString]) -> std::io::Result<()>;
/// The arguments of a running program, only when it runs from `file`.
fn arguments_of(pid: i32, file: &Path) -> Option<Vec<OsString>>;
```

Decisions: as in the design, "Starting RuneScape 3". Arguments come from `sysctl` `KERN_PROCARGS2`; children from `proc_listchildpids`; look every 30 ms. The order is hold, start, and on a failed start `SIGCONT`. `rs3` uses today's command when `is_in_use(folder/"RuneScape Game.app")`, or when `prepare` fails.

- [ ] **Step 1: Write the failing tests** (the "launcher" is a small shell script app that copies a test program to `$HOME/Jagex/launcher/rs2client` and starts it with options)

```rust
fn the_preferences_are_copied_once_and_then_left_alone()   // confirm_quit=0 stays; both folders on <home>/Jagex
fn without_preferences_of_the_user_the_launcher_gets_the_folders()
fn the_game_runs_from_its_app_with_the_same_options()       // proc_pidpath in "RuneScape Game.app"; an empty option too
fn everything_ends_with_the_game()                          // held one and launcher gone
fn a_game_that_cannot_be_taken_over_goes_on_as_it_is()      // unreadable options; a start that fails: not held
fn a_launcher_that_ends_without_a_game_ends_the_helper()
fn a_second_game_of_a_character_starts_as_before()
```

- [ ] **Step 2:** `cargo test --locked rs3_game`. Expected: FAIL, module not found.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** `cargo test --locked rs3_game`. Expected: 7 passed.
- [ ] **Step 5:** Texts: the smoke-test items for RuneScape, the README table, and in the changelog entry of Task 5 that it holds for all three clients.
- [ ] **Step 6:** Commit: `Run RuneScape 3 from an app for each character (macOS)`.

### Task 7: Try the real thing

- [ ] **Step 1:** Build the app as `packaging/macos/package.sh` does and run it from its own folder, after the installed Lodestone is closed.
- [ ] **Step 2:** With the user: the smoke-test items by hand, except Intel. Expected: as in the design.
- [ ] **Step 3:** Remove what the trial of Task 0 left, after its clients are closed.
- [ ] **Step 4:** Review of the whole branch, then a draft pull request. No merge or release without the user.
