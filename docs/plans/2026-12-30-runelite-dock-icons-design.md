# A Dock icon for every RuneLite (macOS)

Date: 30 December 2026. Status: waiting for approval.

## Why

When the macOS Dock restarts, it shows one icon for all clients that run from the same app. With two RuneLite
clients open, one icon is lost, and with it the way to switch to that client from the Dock. The client looks closed
while it still runs.

**Goal:** clients of different characters keep their own Dock icon, also after the Dock restarts. This is simply how
Lodestone works on macOS: there is no setting for it.

**Not a goal**

- Two clients of the *same* character. They share a copy, so they can still merge.
- RuneScape 3, the official Old School client, Windows and Linux.
- Clickable "Running now" entries, and finding out what restarts the Dock.

**Must not happen:** a weaker check of what Lodestone starts, a change to the user's own `RuneLite.app`, or files
being replaced under a client that is running.

## What was tested

On macOS 27, Apple Silicon, with RuneLite 2.8.1, not logged in:

| Two clients from | Icons before | After each of two Dock restarts |
|---|---|---|
| the same `RuneLite.app` | 2 | 1 |
| two copies with their own names | 2 | 2 |
| two copies both called `RuneLite.app`, in different folders | 2 | 2 (five restarts) |

- The Dock goes by location, not by bundle id or name. It shows the name of the `.app` folder.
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

1. **A copy per character, from the official download (chosen).** Keeps the icons, and leaves RuneLite as it was
   signed. Costs a download of about 43 MB and some disk space.
2. **Clickable "Running now" entries.** Works whatever the Dock does, but the icons still merge. Can be added later.
3. **Making the Dock add the lost icon again.** Needs one app to change how another is registered. Not tested, and
   macOS may refuse it.

Copying the installed app was ruled out by the "damaged" message. A bundle id or icon per copy was ruled out because
it means changing signed files.

## Design

### Files

In `~/Library/Application Support/Lodestone/runelite/`:

    installed.json                  the version of the original, and when it was last looked up
    original/RuneLite.app           from the .dmg; never started
    characters/<id>/RuneLite.app    started for that character
    options/RuneLite.app            started by Configure RuneLite

- `<id>` is a hash of the character id, so that nothing from Jagex becomes a path. Names play no part, so a character
  that is renamed keeps its copy.
- The name stays `RuneLite.app`, as RuneLite made it, so its own updater keeps working. The price is that the Dock
  calls every client "RuneLite".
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

### Starting a character

1. Make sure that there is an `original`, and check it in full. When it is damaged, download it again.
2. Make the character's copy if it isn't there, or if it is older than the original and not in use. It is made
   under a temporary name and then put in place in one step, so there is never half a copy.
3. Check the copy as `RuneLite.app` is checked today: only `config.json` may differ, and its Java options must be on
   the allow-list. A copy with **anything else
   changed** is made again, once. That includes a `settings.json` that RuneLite's updater leaves in it when it fails. A Java option that isn't allowed stays
   a refusal that names the option, as today; making the copy again must not hide it.
4. Start it with the same environment as today, including the account's RuneLite home.

A copy that is in use is never replaced or removed. If it fails its check then, the start is refused with the advice
to close that client first. "In use" is asked from macOS, by the path of the running programs, because clients keep
running when Lodestone closes.

### Updates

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
- In the Dock: a "RuneLite" for each character.
- In Settings, "RuneLite": "Official version 2.8.1, with a Dock icon for each character", with **Choose**. With an own
  app: "Using <path>. Clients can share one Dock icon", with **Use official**.

### In the code

- `src/platform/macos/`: the copies, and a launcher that uses them. `verify.rs` gets a check without the exception.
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
- two characters get two paths; a renamed character keeps its own; the app is always called `RuneLite.app`
- a changed `config.json` passes for a copy and not for the original; any other change is repaired or refused
- a Java option that isn't allowed is refused, not repaired
- a copy in use is not replaced; an outdated one that isn't in use is; a newer one is never put back
- the copy of a character that is gone is removed, but not while it is in use
- an own app is started directly; the look-up never returns a copy
- offline: the installed version, then an installed RuneLite.app, then the message

By hand, added to the smoke test. The first four weren't covered by the test above:

1. Two **logged-in** clients keep their icons after `killall Dock`.
2. macOS opens a copy that Lodestone downloaded itself, without a "damaged" message.
3. Replacing or removing a copy doesn't make macOS ask for permission to change other apps.
4. The copies don't show up in Spotlight or the Apps view. If they do, find out how to keep them out.
5. Start, update and start again with one client left open.
6. The same on an Intel Mac, when there is one.

Items 1 to 3 come first in the build, as a small trial: if one fails, this design has to change.
