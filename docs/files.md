# Where the games come from, and where files are

## Where the games come from

| | RuneLite | RuneScape 3 | Official Old School client |
|---|---|---|---|
| Windows | RuneLite's official jar (GitHub) and a Java 17 (Adoptium), checked against their published checksums, about 48 MB | Jagex's own download, must be signed by Jagex Limited, about 6 MB | The same, about 20 MB. It comes with a library that must be signed by Discord Inc. |
| Linux | The same | Jagex's AppImage, must be signed with Jagex's key, about 8 MB | Jagex doesn't make it for Linux |
| macOS | RuneLite's official `.dmg` (GitHub), checked against its published checksum and signature, about 43 MB | Jagex's own download, must be signed by Jagex, about 15 MB | The same, about 20 MB |

Every file is checked again before each launch. RuneLite is updated at most once
a day, Jagex's own clients at every launch. A RuneLite you installed yourself is
left alone, but its settings in your home folder are shared with your accounts.

On a Mac, RuneLite, HDOS and the official Old School client run from a copy for each character, in `characters` in
Lodestone's settings folder. The Dock shows one icon for all windows of the same app, and this way each game keeps its
own. The copies share their space on the disk with the original, and go away with the character.

**HDOS** is made by others and is closed source. Lodestone downloads its launcher (`cdn.hdos.dev`, under 1 MB) and only
starts it when it is exactly the one that Lodestone knows. That launcher downloads the game itself, about 420 MB, which
Lodestone doesn't check. HDOS runs with a Java 17 (Adoptium), the same one as RuneLite on Windows and Linux, and about
43 MB on a Mac, where Lodestone makes an app around it, with the icon that HDOS downloaded. Lodestone doesn't put your login on HDOS's command line, where other programs could read it.

RuneScape's launcher downloads the game itself, about 35 MB, and does so for each character. The data of the game,
several GB, stays in `Jagex` in your home folder (on Windows in `C:\ProgramData`), for all characters. You can close Lodestone while you play. But
when you also quit "Lodestone" in the background from the Dock, macOS ends RuneScape's launcher, and then RuneScape
closes itself. With two RuneScapes open, macOS may say that the second one quit unexpectedly when you
close it. That is a mistake in the game: it happens with Jagex's own launcher too, and you lose nothing by it.

## The login of HDOS

HDOS is an exception to [how safe the logins are](../README.md#how-safe-the-saved-logins-are) while it starts: it
gets the login of that session from a file in Lodestone's folder that only your user can open. Without it, HDOS would show the login where other users may read it. Lodestone removes the file some
seconds after HDOS's launcher ends, or at its next start when you closed Lodestone in between. HDOS's Java writes no
crash reports, because the login would be in them.

## Where things are

| | Windows | Linux | macOS |
|---|---|---|---|
| Settings | `%LOCALAPPDATA%\Lodestone` | `~/.config/lodestone` | `~/Library/Application Support/Lodestone` |
| Games and Java | `%LOCALAPPDATA%\Lodestone\games` | `~/.local/share/lodestone/games` | the same folder |
| Logins | `%LOCALAPPDATA%\Lodestone\accounts` | password store, with one empty item that checks whether it can save | login keychain |

The Flatpak keeps everything except the logins in `~/.var/app/io.github.extreme_hunt.lodestone`: the settings in
`config/lodestone`, the games in `data/lodestone/games`, and what RuneLite, HDOS and RuneScape keep in your home folder
in `data/lodestone/home`.

Small copies of news pictures are kept for 30 days: in `cache` in the settings folder
on Windows, in `~/.cache/lodestone` on Linux, and in `~/Library/Caches/Lodestone` on
macOS. You can delete them at any time. That also goes for `backgrounds` in the settings folder, with your own background
and the official ones that you used.

HDOS keeps its game and settings in `hdos` in your home folder, for all accounts, and some small files next to it. For
other plugins per character, make a profile in HDOS and set it as that character's default.

All accounts use your normal RuneLite folder, `.runelite` in your home folder, so they share plugins, settings and
launch options. For other plugins per character, link a RuneLite profile to that character.

Up to version 0.5.0 every account after the first had its own folder, in `Games/Jagex-Profiles` in your home folder.
Lodestone doesn't use those any more, but they are still there. To take a profile along, import it in RuneLite: its file
is in `.runelite/profiles2` of the old folder.

The logs of your last 10 games are in `logs` in the settings folder. Lodestone keeps them small, but only while it is
open. When it replaces a Java, the old one stays for two weeks, in case a game still uses it. RuneLite's own logs are in `.runelite/logs` in your
home folder.

Shortcuts are on your desktop, and on Linux in `~/.local/share/applications`, with names that start with `lodestone-start`.
Removing Lodestone leaves those on your desktop: delete them yourself. Shortcuts of the AppImage share one picture,
`~/.local/share/icons/hicolor/512x512/apps/lodestone.png`, which you can delete too.

On Windows, the graphics card that you chose for games is in Windows' own list, under Settings, Display, Graphics. To clear it,
choose **Let the system choose** in Lodestone and start a game once.

Removing Lodestone keeps all of this, also the logins. To sign out, remove your accounts in Lodestone first, with
an internet connection: Lodestone tells you when Jagex couldn't be told. KeePassXC moves removed logins to its
recycle bin, so empty that too. On a Mac,
also switch off "Start Lodestone when you sign in to your computer" before you move Lodestone to the Bin.
