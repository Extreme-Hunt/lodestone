# 2. One RuneLite folder for all accounts (all systems)

Date: 30 December 2026. Status: waiting for approval. Comes after [the Dock icons](2026-12-30-1-dock-icons-design.md),
but doesn't need them.

## Why

The first account uses the normal RuneLite folder, and every later one gets its own in `Games/Jagex-Profiles`. So
plugins and settings differ per account, unless the user syncs them with a RuneLite account. Most people expect the
same RuneLite everywhere, as with RuneLite on its own.

**Goal:** every new account uses the normal RuneLite folder. There is no setting for it.

**Not a goal**

- Separate folders made by Lodestone, per account or per character. RuneLite's profiles do that: one can be set as the
  default of a character, and RuneLite then switches to it at the login.
- Merging, copying or moving settings from one folder to another.

**Must not happen:** settings of an existing user that seem gone after an update.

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

- A new account gets the user's home folder as its RuneLite home, so `~/.runelite`.
- Existing accounts keep the folder that is saved for them, also in `Games/Jagex-Profiles`.
- **Change folder** stays. **Use default** shows only for an account with another folder than the default, and sets it
  back. It says that nothing is moved, and names the folder that stays behind.
- Both count from the next start. A client that is open keeps its folder.
- New accounts no longer take over the only unused folder in `Games/Jagex-Profiles`: Lodestone can't know whose it was.
  It stays, and can be picked with Change folder. The changelog says so.
- The text "Each account has its own RuneLite folder and launch options" goes. In its place a tip: "For other plugins
  per character, link a RuneLite profile to that character."

Accounts that share the folder also share RuneLite's launch options, such as memory and scale.

### In the code

- `src/accounts.rs`: `default_runelite_home`, `DefaultHome`, the search for unused folders and `PROFILES_DIR` go. The
  home folder takes their place.
- `src/controller.rs`: the message about a reused folder goes; Use default sends the home folder as Change folder does.
- `src/ui/settings.rs`: the button and the texts. The saved settings keep their form.
- README ("Where things are"), smoke test and changelog.

## Testing

Automatic:

- the first and every later new account gets the home folder, also when `Games/Jagex-Profiles` has folders
- settings from 0.5.0 load, and no account changes folder
- an account that signs in again keeps its folder
- Use default shows only for another folder, and changes nothing on the disk

By hand, on each system:

1. Two accounts that share the folder, both open and logged in: plugins work, and a changed setting is there after both
   are closed and started again.
2. Two clients that start right after each other for the first time, while RuneLite still downloads its files.
3. Two characters with their own default profile each get the right one.
4. An existing user with a folder in `Games/Jagex-Profiles` updates: nothing changes until they press Use default.
