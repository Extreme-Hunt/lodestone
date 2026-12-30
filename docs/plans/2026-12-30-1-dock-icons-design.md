# 1. A Dock icon for every game client (macOS)

Date: 30 December 2026. Status: approved. First of three: then
[shared RuneLite settings](2026-12-30-2-runelite-settings-design.md) and [HDOS](2026-12-30-3-hdos-design.md).

## Why

When the macOS Dock restarts, it shows one icon for all clients that run from the same app. With two clients of the
same game open, one icon is lost, and with it the way to switch to that client from the Dock. The client looks closed
while it still runs. RuneLite, the official Old School client and RuneScape 3 all have this.

**Goal:** clients of different characters keep their own Dock icon, also after the Dock restarts. This is simply how
Lodestone works on macOS: there is no setting for it.

**Not a goal**

- Two clients of the *same* character. They share a copy, so they can still merge.
- Windows and Linux. HDOS comes with its own design.
- Clickable "Running now" entries, and finding out what restarts the Dock.

**Must not happen:** a weaker check of what Lodestone starts, a change to the user's own `RuneLite.app`, or files
being replaced under a client that is running.

## What was tested

On macOS 27, Apple Silicon, with RuneLite 2.8.1. First without a login, then with two logged-in characters of one
account, started and copied by Lodestone 0.5.0 through a launch command.

| Two clients | Icons before | As now, after a Dock restart | As designed, after a Dock restart |
|---|---|---|---|
| RuneLite | 2 | 1 | 2 |
| Official Old School | 2 | 1 | 2 |
| RuneScape 3 | 2 | 0 | 2 |

- With logins, each icon opened its own client. Replacing a closed character's copy while another client was open gave
  no message of macOS. Spotlight and the Apps view show only the installed RuneLite.
- The Dock goes by location, not by bundle id or name. It shows the name of the `.app` folder.
- Copies of the official Old School client start, and pass a full check of their signature.
- `RuneScape.app` is only a launcher. It downloads the game to `$HOME/Jagex/launcher/rs2client` and starts it there, one
  file for all characters. The Dock forgets a program that isn't in an app, so even a single game loses its icon.
- A game in an app keeps its icon, but not when it is started through a link, and Jagex's launcher can only do that.
- The game talks to its launcher through two options at the end, `launcher` and a code. Without the launcher it shows no
  window. Without those options it runs, but the size of the window isn't kept.
- Two launchers that update the game at the same moment make macOS stop one game ("Code Signature Invalid").
- macOS refuses a copy of a RuneLite that has run before ("damaged"). RuneLite rewrites its `config.json`, which
  breaks the seal of the app, and macOS checks an app in full when it is new.
- A copy from the official `.dmg` is accepted, and still opens after RuneLite has rewritten that file.
- RuneLite's launcher only updates itself when its folder is called exactly `RuneLite.app`. Its own update code, run in
  such a copy with an official download as the update, replaced the copy, started it again with the same environment
  and home, and it kept its Dock icon. A client in another folder went on undisturbed.
- That fails when the new version brings another Java, as from 2.8.0 to 2.8.1: the app is replaced and valid, but
  doesn't start again by itself, and the disk image stays open. This is RuneLite's own mistake, wherever it is installed.
- On 30 December 2026 RuneLite offers no update for macOS at all, so its updater alone would leave copies outdated.

## Approaches

1. **A copy per character (chosen).** Keeps the icons, and leaves every app as it was signed. For RuneLite it costs a
   download of about 43 MB; the Jagex apps (about 15 and 20 MB) are downloaded by Lodestone already.
2. **Clickable "Running now" entries.** Works whatever the Dock does, but the icons still merge. Can be added later.
3. **Making the Dock add the lost icon again.** Needs one app to change how another is registered. Not tested, and
   macOS may refuse it.

Copying the installed RuneLite was ruled out by the "damaged" message. A bundle id or icon per copy was ruled out because
it means changing signed files.

## Design

### Files

In `~/Library/Application Support/Lodestone/`:

    runelite/installed.json           the version of the original, and when it was last looked up
    runelite/original/RuneLite.app    from the .dmg; never started
    runelite/options/RuneLite.app     started by Configure RuneLite
    RuneScape.app                     as now
    oldschool/osclient.app            as now, but no longer started itself
    characters/<id>/RuneLite.app      started for that character
    characters/<id>/osclient.app
    characters/<id>/RuneScape Game.app    made by Lodestone; Jagex's launcher puts the game in it
    characters/<id>/rs3-home/         the home folder for Jagex's RuneScape launcher

A copy is only made when that character starts that game.

- `<id>` is Jagex's id of the character, which is a number, so the folder is easy to match with `settings.json`. An id
  with anything but the digits 0 to 9, or of more than 20, is hashed instead, so nothing unexpected becomes a path.
- Names play no part, so a character that is renamed keeps its copy.
- Every app keeps its own name. For RuneLite that is what keeps its own updater working. The price is that the Dock
  gives all clients of a game the same name.
- Copies of characters that are gone are removed once nothing runs from them.
- Copies are clones where the disk supports that, so they share their space until something changes.

### Getting RuneLite

The same way as on Windows and Linux: the newest release of `runelite/launcher` on GitHub, looked up at most once a
day when a game is started, with its published SHA-256. The file is `RuneLite-aarch64.dmg` or `RuneLite-x64.dmg`, by
the processor of the Mac, also when Lodestone itself runs under Rosetta. No separate Java is needed.

1. Download, and compare the checksum.
2. Open the `.dmg` and copy `RuneLite.app` to `original/`.
3. Check the signature in full: RuneLite's bundle id and team, **without** the exception for `config.json`.
4. Only then write `installed.json`. An interrupted update changes nothing.

Lodestone doesn't remove a quarantine mark or work around a refusal of macOS.

### Starting RuneLite

1. Make sure that there is an `original`, and check it in full. When it is damaged, download it again.
2. Make the character's copy if it isn't there, or if it is older than the original and not in use. It is made
   under a temporary name and then put in place in one step, so there is never half a copy.
3. Check the copy as `RuneLite.app` is checked today: only `config.json` may differ, and its Java options must be on
   the allow-list. A copy with **anything else changed** is made again, once. That includes a `settings.json` that
   RuneLite's updater leaves in it when it fails. A Java option that isn't allowed stays a refusal that names the
   option, as today; making the copy again must not hide it.
4. Start it with the same environment as today, including the account's RuneLite home.

A copy that is in use is never replaced or removed. If it fails its check then, the start is refused with the advice
to close that client first. "In use" is asked from macOS, by the path of the running programs, because clients keep
running when Lodestone closes.

### Starting the official Old School client

Lodestone installs and updates it as today. Then it checks the installed app in full, makes the character's copy if
that is missing or differs in version, and checks the copy in full too: nothing may differ. A copy that fails is made
again, once. The start itself doesn't change.

An outdated copy that is in use is started as it is, when it passes its check.

### Starting RuneScape 3

A small helper, Lodestone's own program with another argument, stays as long as the game, also when Lodestone closes.

1. Make `RuneScape Game.app` with only an `Info.plist`, and let `rs3-home/Jagex/launcher` point to its
   `Contents/MacOS`. The first time, copy the user's `~/Jagex/launcher/preferences.cfg` there, with `cache_folder` and
   `user_folder` on `~/Jagex`. After that the launcher keeps its choices in it, and Lodestone leaves it alone.
2. Start the installed `RuneScape.app` with `rs3-home` as `HOME`. It downloads the game (35 MB) and starts it.
3. Read the options of that game, hold it (`SIGSTOP`), and start the same file by its real path in the app, with the
   same options and the user's own `HOME`. The launcher stays, for the size of the window.
4. When the game ends, end the held one. The launcher then closes by itself; after 8 seconds it is ended.

The game data (several GB) stays in `~/Jagex`, for all characters.

**Safety net.** The helper waits for the game as long as the launcher is open, because the launcher first
downloads it. When the launcher closes without a game, the helper ends too. When the game's options can't be read, or when the new start fails,
the helper holds nothing, or lets the held game go on, and that is the game. It has no lasting icon, as today, but it can be
played. When this character's game is already open, the second one starts exactly as today.

The options are never logged: they may hold something of the login. As today, macOS can't tell that `rs2client` is
Jagex's, because Jagex doesn't sign it; its launcher checks it.

### Updates of RuneLite

Lodestone looks for a new version, because RuneLite may not offer one. It replaces `original`, and each copy at the
next start of its character. A copy that is in use stays as it is until then.

RuneLite's own updater is left alone. Lodestone is usually first, and then it finds nothing to do. When it is first,
the copy is newer than the original; Lodestone checks it like any other and never puts an older version back.

When the look-up or download fails, the installed version is used, with the note that Windows and Linux already show.

### The user's own RuneLite.app

- **Chosen in Settings:** it is used directly, as today, and Lodestone makes no copies. These clients can still merge.
  Settings says so.
- **Not chosen (the default):** Lodestone's own copies are used. RuneLite no longer has to be installed.
- **First start without a download possible:** when RuneLite is installed, that one is used, with a note. The next
  start tries the download again.

Lodestone finds an installed RuneLite by its bundle id, which the copies share. That look-up must skip everything in
Lodestone's own folder, because macOS may otherwise answer with a copy.

RuneLite's profiles and settings stay in each account's home folder. Nothing moves.

### What the user sees

- The first time: "Downloading RuneLite (~43 MB)…" with progress, once for all characters.
- In the Dock: an icon for each character, with the name of the game.
- In Settings, "RuneLite": "Official version 2.8.1, with a Dock icon for each character", with **Choose**. With an own
  app: "Using <path>. Clients can share one Dock icon", with **Use official**.

### In the code

- `src/platform/macos/`: the copies for RuneLite and Old School, made in one place, and a launcher that uses them.
  `verify.rs` gets a check without the exception.
- `src/clients/runelite/release.rs`: also reads the `.dmg` from the release that it already looks up.
- The daily look-up, `installed.json` and the fallback in `install.rs` are for a jar plus Java. Share what is really
  the same; don't bend them to fit.
- Opening a `.dmg` exists in `src/platform/macos/update.rs` and is used for both.
- Without a login, Configure RuneLite starts the `options` copy with the account's home.
- README, `docs/developing.md`, `docs/smoke-test.md` and `CHANGELOG.md` say that RuneLite.app must be installed, or
  how it is found. They change along.

## Errors

| What | What happens |
|---|---|
| Wrong checksum or signature | refused; nothing of it is kept or started |
| Disk full | said so; the installed version stays usable |
| No connection, no copy yet, RuneLite not installed | "Couldn't download RuneLite — check your connection or try again later" |
| Copy damaged while its client runs | refused, with the advice to close that client first |

## Testing

Automatic, with a made-up web and small signed test apps:

- the right `.dmg` for each processor, and refusal of a wrong checksum
- an id of digits is used as it is; `..`, `/`, an empty one and letters are hashed
- two characters get two paths; a renamed character keeps its own; the app is always called `RuneLite.app`
- a changed `config.json` passes for a copy and not for the original; any other change is repaired or refused
- a Java option that isn't allowed is refused, not repaired
- a copy in use is not replaced; an outdated one that isn't in use is; a newer one is never put back
- the copy of a character that is gone is removed, but not while it is in use
- an own app is started directly; the look-up never returns a copy
- a copy of the Old School client with any change is made again or refused
- RuneScape: with a made-up launcher, the game runs from its app with the same options, everything ends with it, and each
  case of the safety net leaves a running game
- offline: the installed version, then an installed RuneLite.app, then the message

By hand, added to the smoke test:

1. Two **logged-in** clients of each game keep their icons after `killall Dock`.
2. macOS opens a copy that Lodestone downloaded itself, without a "damaged" message.
3. Replacing or removing a copy doesn't make macOS ask for permission to change other apps.
4. The copies don't show up in Spotlight or the Apps view. If they do, find out how to keep them out.
5. Start, update and start again with one client left open.
6. The same on an Intel Mac, when there is one.

7. RuneScape 3 keeps the size of its window, and "don't ask me again" when closing.

Items 1 to 4 and 7 passed in the trial. They are repeated with the real thing.
