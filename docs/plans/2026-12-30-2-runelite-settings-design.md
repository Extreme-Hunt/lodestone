# 2. One RuneLite folder for all accounts (all systems)

Date: 30 December 2026. Status: waiting for approval. Comes after [the Dock icons](2026-12-30-1-dock-icons-design.md),
but doesn't need them.

## Why

The first account uses the normal RuneLite folder, and every later one gets its own in `Games/Jagex-Profiles`. So
plugins and settings differ per account, unless the user syncs them with a RuneLite account. Most people expect the
same RuneLite everywhere, as with RuneLite on its own.

**Goal:** all accounts use the normal RuneLite folder, and who wants an account apart can say so.

**Not a goal**

- Separate folders for RuneScape 3 and the official Old School client. The layout leaves room for them, and the official
  client already keeps settings per character.
- Separate folders per character. A RuneLite profile can be set as the default of a character, which does that already.
- Merging or copying settings from one folder to another.
- Moving Lodestone's own files. They stay where each system wants them.

**Must not happen:** settings of an existing user that seem gone after an update.

## How it is now

| | RuneLite's folder |
|---|---|
| First account | `~/.runelite` |
| Later accounts | `~/Games/Jagex-Profiles/<name>/.runelite`, or the only unused folder that is there |

This is the same on Windows, Linux and macOS. The full path is saved per account. RuneLite locks its profiles while it
saves them, so it expects that clients share a folder.

## Approaches

1. **Shared, with a switch per account (chosen).** The usual case needs no thought, and both ways stay possible.
2. **Separate, as now, with a switch to share.** No change for anyone, but the surprise stays for new users.
3. **One switch for all accounts.** Simpler, but then a single account can't be kept apart.

For the place of separate folders: `~/.lodestone` was chosen over `~/lodestone`, because these are files of programs,
as in `~/.runelite`. It was chosen over the data folder of each system because it is the same everywhere, has no space
in its path, and stays apart from games that can be downloaded again.

## Design

### Folders

    ~/.runelite                                   shared: all accounts, unless they are separate
    ~/.lodestone/<name>-<id>/runelite/.runelite   an account with separate settings

- `~` is the user's home folder on every system, `%USERPROFILE%` on Windows.
- `<name>` is the account's name with only plain letters, digits, spaces, `-` and `_`, for people to read. When
  nothing is left, the folder is called `<id>`.
- `<id>` is the start of a hash of Jagex's account id: 8 characters. Lodestone finds the folder by this part alone.
  It is a hash because Jagex's id is long, and this path ends up in RuneLite's logs, which people share.
- A folder is never renamed, also not when the account is.
- When there are more folders with that id, the one that is saved for the account counts, else the first by name.
- This is for RuneLite only. HDOS has one folder for everyone.

### The switch

In Settings, Old School, for each account: **Separate RuneLite settings**, off for new accounts.

- **On:** uses the folder that this account had before. Else an existing folder with its id, else a new one.
- **Off:** uses the shared folder.
- Nothing is copied, moved or deleted. The text below the switch says which folder is used, and that a new separate
  folder starts with RuneLite's default settings.
- It counts from the next start. A client that is open keeps its folder.
- **Change folder** stays, for separate accounts only. **Open folder** is new, for every account.

A tip next to the switches: "For other plugins per character, link a RuneLite profile to that character."

RuneLite's launch options, such as memory and scale, are in the same folder, so accounts that share it share those
too. The text that says that each account has its own changes along.

### Existing users

Every account keeps the folder that is saved for it, also in `Games/Jagex-Profiles`. An account is "separate" when its
folder isn't the shared one, so the switch shows what is true from the first start. Turning it off remembers the old
folder, and turning it on brings that one back.

New accounts no longer take over the only unused folder in `Games/Jagex-Profiles`: Lodestone can't know whose it was.
It stays, and can be picked with Change folder. The changelog says so.

### In the code

- `src/accounts.rs`: `default_runelite_home` becomes the shared folder; making and finding a separate one is new.
- `src/settings.rs`: one new optional field per account, for the separate folder that isn't in use now. Settings
  without it must still load.
- `src/controller.rs`, `src/ui/settings.rs`: the switch and Open folder.
- `PROFILES_DIR` goes, with the rule that used it.
- README ("Where things are"), smoke test and changelog.

## Errors

| What | What happens |
|---|---|
| The separate folder can't be made | the switch stays off, with the reason |
| The remembered folder is gone, such as on a drive that isn't connected | said so; no empty one is made in its place |
| Letters in the path that Java can't read | refused with the message that is there now |

## Testing

Automatic:

- the first and later new accounts get the shared folder
- settings from 0.5.0 load, and no account changes folder
- on, off and on again gives the same folder; nothing is deleted
- the folder is found by id after the account gets another name, and after it was removed and added again
- names with odd letters, reserved names on Windows, and two accounts with the same name

By hand, on each system:

1. Two accounts that share the folder, both open and logged in: plugins work, and a changed setting is there after both
   are closed and started again.
2. Two clients that start right after each other for the first time, while RuneLite still downloads its files.
3. An existing user with a folder in `Games/Jagex-Profiles` updates: nothing changes until they use the switch.
