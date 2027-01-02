# Lodestone

A launcher for RuneScape and Old School RuneScape with several Jagex accounts. Sign in once per
account, then start any of your characters with one click, on Windows, Linux and Mac.

| RuneScape theme | Old School theme |
|---|---|
| ![Lodestone's window: the news of Old School RuneScape, and next to it the Play button with a menu of the characters of three accounts](docs/full-view.png) | ![The same window in the Old School theme: darker, with the small letters of that game](docs/full-view-old-school.png) |

You choose how Lodestone looks in **Settings**, under **Makeover Mage**: click what you want to change in the small
Lodestone there. In the RuneScape theme Play wears with use: a little with every game you start, until it is new again
next month. You can also choose how fast that goes, or one look that stays, from new to old.

![Makeover Mage in the settings: a small Lodestone with the red banner of Zamorak, and below it the banners to choose from](docs/makeover-mage.png)

You can also hang a banner next to Play, out of 88: that of a god or another power, an elven clan, a vampyre house or a
goblin tribe. With **Colours** on **Full** the whole window
takes its colours. The wall behind it is smooth, of stone or rough, or a background of your choice.

**Lodestone is unofficial.** Jagex didn't make it and doesn't support it. You sign in on Jagex's own page, in
a window that Lodestone opens, and Jagex sees it as a sign-in by its own launcher.

## What it does

- Keeps several Jagex accounts signed in, and starts games for different accounts one after another.
- Starts **RuneLite**, **HDOS**, the **official Old School client** (Windows and Mac) and **RuneScape 3**, and opens
  **Dragonwilds** in Steam. It downloads them from their makers, keeps them up to date and checks them before every
  start. For HDOS that is only its launcher, which gets the game itself.
- Gives all your accounts the same RuneLite plugins and settings.
- Shows whether the servers work, how many people are playing, the news, and maintenance notices.
- Has a Quick launch view, with only your characters and their buttons.
- Works with a controller, and adds itself to your Steam library when you ask for it.

## Install

Download Lodestone from the [latest release](https://github.com/Extreme-Hunt/lodestone/releases/latest), and from
nowhere else:

| Your computer | File |
|---|---|
| Windows 10 or 11, 64-bit | `lodestone-<version>-windows-x64.msi` |
| Windows, without installing | `lodestone-<version>-windows-x64.zip` |
| Ubuntu 22.04, Debian 12, or newer | `lodestone-<version>-linux-amd64.deb` |
| Fedora | `lodestone-<version>-linux-x86_64.rpm` |
| Arch and other Linux, x86-64 | `lodestone-<version>-linux-x86_64.tar.gz` |
| Any of these Linux systems, without installing | `lodestone-<version>-linux-x86_64.AppImage` |
| Linux with Flatpak | `lodestone-<version>-linux-x86_64.flatpak` |
| Mac with Apple Silicon or Intel, macOS 15 or newer | `lodestone-<version>-macos-universal.dmg` |

To make sure that a file is the real one, compare its SHA-256 with the one on the release page. When there
is a newer version, Lodestone tells you, and **Update** installs it. If you closed that notice, you find it again in
**Settings**, **About**.

**On Linux** Lodestone passes its automatic tests, and works with real accounts on Kubuntu. Please
[report](https://github.com/Extreme-Hunt/lodestone/issues) how it goes. It has been used on Windows and on a
Mac with Apple Silicon. On an Intel Mac only the automatic tests ran so far.

### Windows

Open the file and press Install. It doesn't need an administrator. Windows may warn about an unknown publisher,
because the file isn't signed: choose "More info", then "Run anyway". To remove Lodestone, go to Settings, Apps.

The **`.zip`** needs no installing: unpack it in a folder of your own and open `Lodestone.exe`. Keep the files
together, then it can update itself. Your accounts and settings aren't in that folder but stay on that computer, so
on another one you sign in again. To remove it, switch off starting by itself in **Settings** and delete the folder.

Signing in uses Microsoft's WebView2 Runtime, which most computers have. If the sign-in window doesn't open,
[install it](https://developer.microsoft.com/microsoft-edge/webview2/).

### Linux

On **Ubuntu and Debian**, install the `.deb` from the folder with the download. `sudo apt remove lodestone` removes it.

    sudo apt install ./lodestone-*-linux-amd64.deb

On **Fedora**, install the `.rpm` the same way. `sudo dnf remove lodestone` removes it.

    sudo dnf install ./lodestone-*-linux-x86_64.rpm

On **other systems**, first install the libraries it needs:

    sudo pacman -S webkit2gtk-4.1 gtk3 libxkbcommon-x11        # Arch

Then unpack the `.tar.gz` and run the script in it. It installs to `~/.local/bin` with a menu entry, without root.
`./install.sh --uninstall` removes it.

    tar -xzf lodestone-*-linux-x86_64.tar.gz
    cd lodestone-*-linux-x86_64
    ./install.sh

The **AppImage** needs no installing and no libraries. Put it in a folder of your own, allow it to run, and open it:

    chmod +x lodestone-*-linux-x86_64.AppImage
    ./lodestone-*-linux-x86_64.AppImage

It has its own WebKit, the part that shows Jagex's sign-in page. Your system's updates don't reach that one, so
always use the newest Lodestone. With the `.deb`, the `.rpm` and the `.tar.gz`, your system keeps WebKit up to date. To remove
the AppImage, switch off starting by itself in **Settings** and delete the file.

The **Flatpak** runs Lodestone and its games in a sandbox: they can't read the files in your home folder. The first time
it also downloads GNOME's libraries from Flathub, several hundred MB. Flatpak keeps those, and WebKit in them, up to date with
`flatpak update`, but not Lodestone itself. When there is a newer version, Lodestone tells you: download the new file
and install it the same way.

    flatpak install --user ./lodestone-<version>-linux-x86_64.flatpak
    flatpak run io.github.extreme_hunt.lodestone

It doesn't see the accounts, plugins and settings of another Lodestone, RuneLite or HDOS on your computer, and launch
commands such as `gamemoderun` don't work in it. To remove it, first remove your accounts in Lodestone and switch off starting
by itself. This also deletes the games and the settings of RuneLite and HDOS in the sandbox:

    flatpak uninstall --user --delete-data io.github.extreme_hunt.lodestone

The Flatpak is new, and only passed its automatic tests so far.

Lodestone needs a password store, such as GNOME Keyring or KDE Wallet, which most desktops have. RuneScape 3 also
needs the ALSA library (`libasound2` or `alsa-lib`).

### Mac

1. Open the `.dmg` and drag Lodestone to Applications.
2. Open it. macOS says that it can't check Lodestone, because it isn't signed through Apple.
3. Go to System Settings, Privacy & Security, scroll down and press "Open Anyway". This is needed again when you
   install an update yourself, not when Lodestone does it.

After an update, macOS also asks for your password, once, before Lodestone may use its saved logins: choose "Always Allow".
Jagex only makes the official Old School client for Intel Macs. On Apple Silicon it needs Rosetta: `softwareupdate --install-rosetta` in Terminal.

To build it yourself instead, see [Developing Lodestone](docs/developing.md#building).

## First start

1. Press "Sign in to Jagex" and sign in in the window that opens. Add more accounts under **Accounts**.
2. Choose a character and press Play. The first start downloads the game.

**Quick launch**, at the top, shows every character with a button per game. You can click the next one straight
away: it starts after the one before it.

<img src="docs/simple-view.png" width="480" alt="Quick launch: three accounts, each character with a button for RuneLite and one for RuneScape">

In **Settings**, under **Characters**, you choose which characters you see: untick the ones you don't play. They stay on
your Jagex account, and you can show them again at any time. There you also drag your accounts and characters by their
dots into the order you want. The up and down keys work too, after a click on the dots.

In **Settings**, **Quick launch**, you choose which buttons it has and in which order, for example only RuneScape, or
RuneLite next to the official Old School client.

Do you often play with the same characters together? Click **Make a group** at the bottom of Quick launch, tick them and
choose the client for each. The group gets a line at the top, with one button that starts them one after the other. Who
already plays is skipped. When all of them play, the same button stops them, after a question.

Lodestone downloads updates of the games that you have while it is open, so that Play doesn't have to. It waits while you
play, and **Settings**, **General** shows how it goes and switches it off.

You can also start a game without Lodestone's window:

- In **Settings**, **Characters**, click **Shortcut** next to a character and choose a client. That puts a shortcut on your
  desktop, or on Linux in your applications menu (not in the Flatpak). It only says which character to start: it doesn't
  hold your login. You delete it like any other file: it stays when you remove the account from Lodestone. Make it again
  after you move Lodestone itself.
- Right-click Lodestone's icon: in the Dock on a Mac while Lodestone is open, or next to the clock on Windows when it stays
  in the system tray. Your groups and characters are in that menu.

On the tab **RuneScape**, **World** has Jagex's worlds for trying plugins that aren't finished. They have a save of their
own. Only Play next to that choice goes there, until you close Lodestone; everything else starts the live game.
**Settings**, **RuneScape** shows how much room the files take that RuneScape downloaded, and can clear them.

On macOS and Windows, a click on a running game brings its window to the front: under **Running now**, or below the
character in Quick launch.

In **Settings**, **Startup and closing**, you can let Lodestone open by itself when you sign in to your computer. On
Windows it can also stay in the system tray when you close it: its icon is then always next to the clock. Click it to
open Lodestone again, or right-click it to quit.

## Steam and controllers

**Settings**, **Startup and closing** has **Add to Steam**. Close Steam first: it would undo the change. Then Lodestone is in
your library, also on a Steam Deck (add it in desktop mode). The same button removes it. Add it again after you move
Lodestone, and remove it there before you uninstall Lodestone. In Lodestone's Flatpak, and with Steam as a Flatpak, the button isn't there; in Steam itself, **Add a Non-Steam
Game** does the same.

With a controller, the arrows or the left stick move, **A** chooses, **B** goes back, **X** stops a game after a question, and
**Y** opens Settings. Those are the places of the buttons on an Xbox controller. It only works while Lodestone's own window
is in front; in a game, Steam or the game handles the controller. You can switch it off on the same page.

## Graphics cards

On Windows and Linux, **Settings**, **Graphics** shows which graphics cards your computer has, and on which one RuneLite ran
the last time if its GPU plugin is on. With both a fast and an economical card, such as in many laptops, you choose there which
one your games use. Until you choose, that is up to your system. On Linux this needs `switcheroo-control`, which most desktops
have; without it the page says so.

With an NVIDIA card on Wayland there is also Jagex's own fix for a RuneScape that is very slow or finds no graphics card.
In the Flatpak the page tells you when NVIDIA's driver for it is missing, with the command to install it.

## Settings for RuneLite and launch commands

In **Settings**, under **Old School** and **RuneScape**:

- **Game client** chooses between RuneLite, HDOS and Jagex's official client for Old School (Windows and Mac). The same
  buttons are below Play.
- **Configure RuneLite** opens RuneLite's own launch options for all accounts, such as memory, scale and safe mode.
- **Your own RuneLite jar** starts a RuneLite that you built yourself (Windows and Linux). Lodestone can't check
  that file, and it gets your login, so only use one that you trust.
- **Launch command** starts a game through another program, as in Steam. `%command%` stands for the game:
  `gamemoderun mangohud %command%`, or `NAME=value %command%` to set a variable. Put a path with spaces in double
  quotes. No shell reads the text, so things like `&&` don't work. That program can use your login too.

## How safe the saved logins are

Lodestone never saves a login unencrypted, but the systems differ:

| | Where | Protects against |
|---|---|---|
| macOS | Login keychain, tied to Lodestone's signature | Other users, a stolen disk, and your other programs (macOS asks first) |
| Windows | A file encrypted by Windows for your user | Other users and a stolen disk. **Not** other programs that run as you |
| Linux | Your desktop's password store | Other users and a stolen disk. **Usually not** other programs that run as you while the store is unlocked |

So on Windows and Linux, a malicious program running as you can read your saved
logins. Without asking for a password at every start, a launcher can't prevent that.

This is about the *saved* logins. A game that is running has the login of its session, and RuneLite and Jagex's own
clients only take it in a way that other programs of the same user can read, on a Mac too. Such a program could also
change your launch command. So on every system: a malicious program that already runs as you can play as you.

HDOS is an exception while it starts: it gets the login of that session from a file in Lodestone's folder that only your
user can open. Without it, HDOS would show the login where other users may read it. Lodestone removes the file some
seconds after HDOS's launcher ends, or at its next start when you closed Lodestone in between. HDOS's Java writes no
crash reports, because the login would be in them.

Lodestone sends no usage data. It talks only to:

| Who | For what |
|---|---|
| Jagex | Signing in, RuneScape, news with its pictures, maintenance notices, whether the game servers answer, the official torches background |
| GitHub, Adoptium | RuneLite and Java |
| Jagex, GitHub and Adoptium | Whether there is a newer client of a game that you already have: soon after the start and then every four hours, for RuneLite once a day, and not while a game is open that Lodestone started. You can switch that off in Settings, General; then only when you start, install or check one |
| cdn.hdos.dev | HDOS's launcher, when you start HDOS for the first time |
| GitHub | The newer Lodestone when you press Update, and whether there is one: at the start and once a day. You can switch that off in Settings, General; then only when you press Check now in Settings, About |
| Cloudflare | The "are you human" check on Jagex's sign-in page |
| Steam | News of Dragonwilds with its pictures, when you open that tab |
| framerusercontent.com, which hosts Jagex's website | The official wall, when you open **Background** under Makeover Mage or use it |

Like any website, these see your internet address, but no account details with the
news. The games connect to their own servers.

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
several GB, stays in `Jagex` in your home folder, for all characters. You can close Lodestone while you play. But
when you also quit "Lodestone" in the background from the Dock, macOS ends RuneScape's launcher, and then RuneScape
closes itself. With two RuneScapes open, macOS may say that the second one quit unexpectedly when you
close it. That is a mistake in the game: it happens with Jagex's own launcher too, and you lose nothing by it.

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

Shortcuts are on your desktop, and on Linux in `~/.local/share/applications`, with names that start with `lodestone-start`.
Removing Lodestone leaves those on your desktop: delete them yourself.

On Windows, the graphics card that you chose for games is in Windows' own list, under Settings, Display, Graphics. To clear it,
choose **Let the system choose** in Lodestone and start a game once.

Removing Lodestone keeps all of this, also the logins. To sign out, remove your accounts in Lodestone first, with
an internet connection: Lodestone tells you when Jagex couldn't be told. KeePassXC moves removed logins to its
recycle bin, so empty that too. On a Mac,
also switch off "Start Lodestone when you sign in to your computer" before you move Lodestone to the Bin.

## When something goes wrong

- Lodestone says what it couldn't do at the bottom of its window. Errors stay until
  you close them or start something else.
- `log.txt` in the settings folder has the cause of what went wrong, without your logins or account names. It stays
  on your computer and is at most 200 KB. Look through it before you add it to a report.
- When a game stops by itself, Lodestone says so. **See what happened** shows what is known about it and the log of that
  game. You find the logs of your last 10 games in **Settings**, **Old School** or **RuneScape**, under **Logs**; they are in
  `logs` in the settings folder. Once a game has ended, your login isn't in its log, but names can be: look through it before you share it.
  Removing an account also removes the logs of its characters.
- When a game hangs, stop it with the cross under **Running now** on Home, which has every running game, or with
  **Stop** below the character in Quick launch.
- Ctrl (on a Mac Cmd) and + make everything in the window larger, with - smaller.
- RuneLite's own logs are in `.runelite/logs` in your home folder.
- Settings file damaged: Lodestone names the file. Delete it and add the accounts again.
- Overlays that work through `LD_PRELOAD` don't reach the games on Linux:
  Lodestone removes it, since it can load any code into them.
- Anything else: [report it](https://github.com/Extreme-Hunt/lodestone/issues). Leave out your logins and
  character names.

## Building and changing it

See [Developing Lodestone](docs/developing.md).

## Licence

Copyright (C) 2026 Extreme-Hunt. Lodestone is free to use, change and share under the
[GNU General Public License](LICENSE), version 3 or any later version. Whoever shares a changed version has to share its
source code too. It comes without any warranty.

As an additional permission under section 7 of that licence, you may combine Lodestone with Microsoft's WebView2 loader
(`WebView2Loader.dll`), or a changed version of it, and share the result. The source code that you have to offer doesn't
need to include that of the loader.

## Made by others

- Lettering, in `assets/fonts`: [Noto Sans](https://github.com/notofonts/latin-greek-cyrillic) and
  [Cinzel](https://github.com/NDISCOVER/Cinzel), under the SIL Open Font License, and RuneScape Plain 12 and
  Bold 12 by [RuneStar](https://github.com/RuneStar/fonts) (CC0), with curly quotes, an en dash and an ellipsis added.
- Castle wall, Torchlit ruin and its other colours: made from `japanese_stone_wall` and `broken_wall` by
  [Poly Haven](https://polyhaven.com), free for any use (CC0).
- The banners, in `assets/gods`: the cloth and the walls come from
  [runescape-banners](https://github.com/Extreme-Hunt/runescape-banners). The symbols are Jagex's artwork, or drawn after it, and that
  of Mah follows [a fan design](https://www.reddit.com/r/runescape/comments/lj5hsd/). The licence of Lodestone doesn't
  cover the symbols.

Lodestone is not made or endorsed by Jagex. News pictures and the official backgrounds
belong to their makers and are loaded from their own sites, never shipped with Lodestone.
