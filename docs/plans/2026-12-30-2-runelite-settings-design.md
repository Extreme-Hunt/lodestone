# 2. One RuneLite folder for all accounts (all systems)

Date: 30 December 2026. Status: approved. Comes after [the Dock icons](2026-12-30-1-dock-icons-design.md),
but doesn't need them.

**Changed on 31 December 2026:** Change folder goes too, and so does the new field for a chosen folder. There is one
place for everyone, as with HDOS, and Settings shows it once. What this design says about Change folder no longer holds.

## Why

The first account uses the normal RuneLite folder, and every later one gets its own in `Games/Jagex-Profiles`. So
plugins and settings differ per account, unless the user syncs them with a RuneLite account. Most people expect the
same RuneLite everywhere, as with RuneLite on its own.

**Goal:** every account uses the normal RuneLite folder, new and existing ones. There is no setting for it.

**Not a goal**

- Separate folders made by Lodestone, per account or per character. RuneLite's profiles do that: one can be set as the
  default of a character, and RuneLite then switches to it at the login.
- Migration. Lodestone doesn't copy, move, merge or delete anything. Who wants something from an old folder copies it.

**Must not happen:** an old folder that is changed or deleted.

## How it is now

| | RuneLite's folder |
|---|---|
| First account | `~/.runelite` |
| Later accounts | `~/Games/Jagex-Profiles/<name>/.runelite`, or the only unused folder that is there |

This is the same on Windows, Linux and macOS. The full path is saved per account, and Change folder in Settings can set
any other. RuneLite locks its profiles while it saves them, so it expects that clients share a folder.

## Approaches

1. **One shared folder (chosen).** Nothing to explain or choose, and the user's own RuneLite settings are there.
2. **Shared, with a switch for a separate folder per account.** Only adds separate launch options, screenshots, logs and
   RuneLite sign-in to what profiles do. Change folder already covers the few who want that.
3. **One shared folder of Lodestone's own.** Bolt does this. It keeps the home folder tidy, but everyone would start
   without their settings, and have two sets when they also use RuneLite without Lodestone.

## Design

- Every account uses the user's home folder as its RuneLite home, so `~/.runelite`. After the update that is also so
  for accounts that had their own folder, or one that the user had chosen.
- The old folders stay as they are, in `Games/Jagex-Profiles` or elsewhere. Lodestone no longer looks at them.
- **Change folder** stays, for who still wants another one, and for home folders with letters that Java can't read. What
  was chosen before the update doesn't count, so it has to be chosen again.
- The changelog starts with this: which folder is used now, that the old ones are still there and where, and how to
  copy a profile or go back to an old folder with Change folder.
- The text "Each account has its own RuneLite folder and launch options" goes. In its place a tip: "For other plugins
  per character, link a RuneLite profile to that character."

Accounts that share the folder also share RuneLite's launch options, such as memory and scale.

### In the code

- `src/settings.rs`: the saved `runelite_home` is no longer read. A new optional field holds a folder that is chosen from
  now on; without it, the home folder is used. So old settings load without being converted.
- `src/accounts.rs`: `default_runelite_home`, `DefaultHome`, the search for unused folders and `PROFILES_DIR` go.
- `src/controller.rs`: the message about a reused folder goes.
- `src/ui/settings.rs`: the text.
- README ("Where things are"), smoke test and changelog.

## Testing

Automatic:

- every account gets the home folder, new or from settings of 0.5.0, whatever folder was saved there
- a folder that is chosen after the update is used, and is still there after a restart
- nothing in the old folders changes

By hand, on each system:

1. Two accounts that share the folder, both open and logged in: plugins work, and a changed setting is there after both
   are closed and started again.
2. Two clients that start right after each other for the first time, while RuneLite still downloads its files.
3. Two characters with their own default profile each get the right one.
4. An existing user with a folder in `Games/Jagex-Profiles` updates: RuneLite starts with the settings of `~/.runelite`,
   and the old folder is unchanged. Change folder brings it back.
