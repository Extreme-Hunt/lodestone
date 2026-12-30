# 3. HDOS (all systems)

Date: 30 December 2026. Status: approved. Comes after [the Dock icons](2026-12-30-1-dock-icons-design.md),
whose copies it uses, and [shared RuneLite settings](2026-12-30-2-runelite-settings-design.md).

## Why

HDOS is, with RuneLite, one of the two clients for Old School that Jagex allows besides its own. Lodestone can start
it for every character, as it does RuneLite.

**Goal:** choose HDOS, press Play, and be logged in as that character, on Windows, Linux and macOS.

**Not a goal**

- Handing out HDOS with Lodestone. Its licence doesn't allow that.
- Checking what HDOS downloads after its start, or changing its files.
- Separate HDOS folders per account or character. HDOS's own profiles do that, see below.

**Must not happen:** the session id where other users or logs can see it.

## What was found

- HDOS is a launcher of 437 KB, `https://cdn.hdos.dev/launcher/v8/hdos-launcher.jar`, that fetches the game itself
  (about 420 MB with the game's cache). It was last changed in 2022. Its SHA-256 is the one in HDOS's Flathub package:
  `d3475d791fa8bfa4e3ae7fa9b1c5e86a8e02d1e93f88ff4776582af78ea92fc0`.
- The game's files come with checksums over HTTPS, but without a signature that was found.
- It needs a Java, and takes the login from the `JX_*` variables.
- **HDOS puts `JX_SESSION_ID` on the command line of the game**, and writes that command line to
  `hdos/launcher.log`. On many systems other users can read a command line.
- On a Mac, two clients from one Java share one Dock icon after a Dock restart. With a copy of Java each they keep two.
  The Dock calls them "java".

- HDOS keeps plugins and settings in profiles, in `~/hdos/profiles2`, laid out as RuneLite's. Two characters of one
  account got the same profile, and their own data next to it. By its own text a profile can be made the default of a
  character, and HDOS then switches to it at the login. It can also import profiles of other clients. Neither was tried.
- Besides `~/hdos` it makes `jagexcache` and five small `.dat` files in the home folder itself.

Real logins from Lodestone 0.5.0 worked on macOS for two characters, one after the other, with the session id hidden as
described below. It wasn't found in HDOS's files afterwards.

## Hiding the session id

Java also reads options from `_JAVA_OPTIONS`, and those win from the command line. They can name a file. So:

1. Lodestone writes `-DJX_SESSION_ID=…` to a new file that only the user can read.
2. It starts HDOS **without** `JX_SESSION_ID`, and with `_JAVA_OPTIONS=-XX:VMOptionsFile=<file>`.
3. HDOS writes `MISSING-JX_SESSION_ID` on the command line, and Java replaces that with the real one.
4. Lodestone deletes the file when the game runs or when the launcher ends early. Not after a fixed time: the first
   start downloads 420 MB before the game reads the file. At its own start it deletes what an earlier run left.

| Way | Command line | Environment | HDOS's log |
|---|---|---|---|
| As HDOS does it | visible | visible | visible |
| The id itself in `_JAVA_OPTIONS` | hidden | visible | sometimes visible: Java prints the option |
| **A file (chosen)** | hidden | hidden | hidden |

Also: `-Dno_log_redir=true` for the launcher, so HDOS doesn't write Java's output to its log, and no output is kept.
The id must look like one (letters, digits and `._~+/=-`), or HDOS isn't started: anything else could add options.

This leans on how HDOS starts today. If the id is ever needed on the command line, HDOS must stop working in Lodestone
rather than show it.

## Approaches

1. **HDOS's own launcher, checked against a fixed checksum (chosen).** Little code, and HDOS updates its game itself.
2. **Fetching and starting the game without that launcher.** Lodestone could check every file, but would have to
   follow each change in how HDOS starts.
3. **Using an HDOS that the user installed.** Nothing to download, but there is no such app for every system, and it
   can't be checked.

## Design

### Getting it

- The launcher is downloaded from `cdn.hdos.dev` at the first start, and checked at every start. The address and
  checksum are in Lodestone, so a new launcher needs a new Lodestone. When HDOS replaces it at this address, the
  checksum fails, and the message says to update Lodestone.
- Java is Temurin 17: on Windows and Linux the one that Lodestone already has for RuneLite. It must also be installable
  without RuneLite, so Java gets its own record next to RuneLite's.
- On macOS, Java is new: the build for the processor of the Mac, about 43 MB. Its archive has another layout
  (`Contents/Home`), and may have links that the unpacker refuses today.
- On macOS every character gets its own copy of that Java, in `characters/<id>/hdos-java`, by the rules of the first
  design.

### Folders

HDOS always uses the user's normal home folder, so `~/hdos`, for every account and character. That is HDOS's own
default, so settings are shared with an HDOS that the user installed. The game is only downloaded once.

This is also so for an account that uses another RuneLite folder: that one is only for RuneLite.

Who wants other settings for a character uses HDOS's profiles. Lodestone doesn't read or change those.

### What the user sees

- **Game client** for Old School gets a third choice: RuneLite, HDOS, Official client. RuneLite stays the default.
- "Running now" says "HDOS".
- In Settings: the version of the launcher, a launch command, and "HDOS is made by others and is closed source.
  Lodestone checks its launcher, not the game that it downloads."
- A tip in Settings: "For other plugins per character, make a profile in HDOS and set it as that character's default."
- The first start says that HDOS downloads the game itself, in its own window.

### In the code

- `src/clients/`: `Client::Hdos` and its launcher, for all systems.
- HDOS is started with the user's own home folder, never with the RuneLite folder of the account.
- `src/preferences.rs`: the yes/no `official_old_school` becomes a choice of three. The old value is still read.
- `src/clients/runelite/install.rs`, `release.rs`: Java apart from RuneLite; macOS and its processors.
- A launch command wraps HDOS as it does RuneLite. That program gets the file's name, not the session id itself.
  `_JAVA_OPTIONS` joins the names that a launch command may not change for HDOS.

## Errors

| What | What happens |
|---|---|
| Wrong checksum of the launcher | not started; "update Lodestone, or try again later" |
| No connection at the first start | "Couldn't download HDOS — check your connection or try again later" |
| The private file can't be made or read by the user alone | not started |
| HDOS ends within some seconds | it goes from "Running now", and the file is deleted |

## Testing

Automatic, with a small Java program in place of HDOS:

- it gets the right session id, and the id is not in its command line, environment or output
- the file is only for the user, and is gone after a start, an early end, and a crash of Lodestone
- a session id with a space, quote or line break is refused
- HDOS gets the normal home folder, also for an account with another RuneLite folder
- a wrong checksum is refused; the old preference is read

By hand, on **each** system, as only macOS was tried:

1. Log in as a character. Look for the session id in the command line, environment and all of HDOS's files.
2. HDOS updating or restarting itself, when the private file is already gone.
3. Two clients open at once in `~/hdos`: this wasn't tested, and HDOS locks that folder while it updates. If it doesn't
   work, separate folders have to come back into this design.
4. With Java 17. The trial used 21.
5. macOS: two logged-in clients keep their icons after `killall Dock`.

6. Two characters with their own default profile each get the right one.

Items 1 to 3 come first in the build, as a small trial.

## Before it is released

Ask the HDOS team whether they are fine with this. Its licence only lets Flathub and hdos.dev hand it out. Lodestone
has each user download it from HDOS, but that is their call, and they can say when the launcher changes.
