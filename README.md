# Lodestone

A launcher for RuneScape and Old School RuneScape with several Jagex accounts. Sign in once per
account, then start any of your characters with one click, on Windows, Linux and Mac.

![Lodestone's window with the dark red and gold banner of the Dragonkin: the news of Old School RuneScape, and next to it the Play button, the chosen character and the choice between RuneLite, HDOS and the official client](docs/full-view.png)

**Lodestone is unofficial.** Jagex didn't make it and doesn't support it. You sign in on Jagex's own page, in
a window that Lodestone opens, and Jagex sees it as a sign-in by its own launcher.

**This page is about the next version**, which isn't out yet. The download is still 0.5.0, which doesn't have everything
that you read here: see [what is new](CHANGELOG.md).

## What it does

- **All your accounts:** it keeps several Jagex accounts signed in, and you can play with several characters
  at once.
- **Every client:** RuneLite, HDOS, the official Old School client (Windows and Mac) and RuneScape. It opens
  Dragonwilds in Steam.
- **Groups and shortcuts:** start the characters that you play together with one click, or one character from your desktop.
- **Ready when you are:** it downloads updates of your games ahead of time, from their makers, and checks every file before
  each start. HDOS updates itself: of that one Lodestone only checks the launcher.
- **When a game stops by itself:** it says why, if that is known, and shows the log.
- **Your look:** two themes, 88 banners, and a Play button that wears with use.
- **The news:** with maintenance notices, whether the servers work, and how many people are playing.
- **With a controller:** also from your Steam library.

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
| Linux with Flatpak, from the next version | `lodestone-<version>-linux-x86_64.flatpak` |
| Mac with Apple Silicon or Intel, macOS 15 or newer | `lodestone-<version>-macos-universal.dmg` |

Click your system for the steps:

<details>
<summary><b>Windows</b></summary>

Open the file and press Install. It doesn't need an administrator. Windows may warn about an unknown publisher,
because the file isn't signed: choose "More info", then "Run anyway". To remove Lodestone, go to Settings, Apps.

The **`.zip`** needs no installing: unpack it in a folder of your own and open `Lodestone.exe`. Keep the files
together, then it can update itself. Your accounts and settings aren't in that folder but stay on that computer, so
on another one you sign in again. To remove it, switch off starting by itself in **Settings** and delete the folder.

Signing in uses Microsoft's WebView2 Runtime, which most computers have. If the sign-in window doesn't open,
[install it](https://developer.microsoft.com/microsoft-edge/webview2/).

</details>

<details>
<summary><b>Linux</b></summary>

Lodestone needs a password store, such as GNOME Keyring or KDE Wallet, which most desktops have. RuneScape 3 also
needs the ALSA library (`libasound2` or `alsa-lib`).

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

</details>

<details>
<summary><b>Mac</b></summary>

1. Open the `.dmg` and drag Lodestone to Applications.
2. Open it. macOS says that it can't check Lodestone, because it isn't signed through Apple.
3. Go to System Settings, Privacy & Security, scroll down and press "Open Anyway". This is needed again when you
   install an update yourself, not when Lodestone does it.

After an update, macOS also asks for your password, once, before Lodestone may use its saved logins: choose "Always Allow".
Jagex only makes the official Old School client for Intel Macs. On Apple Silicon it needs Rosetta: `softwareupdate --install-rosetta` in Terminal.

</details>

To make sure that a file is the real one, compare its SHA-256 with the one on the release page. When there
is a newer version, Lodestone tells you, and **Update** installs it. If you closed that notice, you find it again in
**Settings**, **About**.

It has been used on Windows, on a Mac with Apple Silicon, and with real accounts on Kubuntu. On other Linux systems and
on an Intel Mac only the automatic tests ran so far. Please [report](https://github.com/Extreme-Hunt/lodestone/issues) how
it goes.

**Before you remove Lodestone**, remove your accounts in it: otherwise your logins stay on your computer.
[What else stays, and where](docs/files.md#where-things-are).

## First start

1. Press **Sign in to Jagex** and sign in in the window that opens. Add more accounts under **Accounts**.
2. Choose a character and press **Play**. The first start downloads the game.

All your accounts have the same RuneLite plugins and settings. For other plugins per character, link a RuneLite profile to
that character.

## Everyday use

### Quick launch

**Quick launch**, at the top, shows every character with a button per game. You can click the next one straight
away: it starts after the one before it.

<img src="docs/simple-view.png" width="540" alt="Quick launch: at the top the group Evening, of which one of three characters is running, and below it each character with a button for RuneLite and one for RuneScape">

- **Which buttons:** choose them and their order in **Settings**, **Quick launch**. For example only RuneScape, or RuneLite
  next to the official Old School client.
- **Which characters:** untick the ones that you don't play in **Settings**, **Characters**. They stay on your Jagex account,
  and you can show them again at any time. There you also drag your accounts and characters by their dots into the order
  you want. The up and down keys work too, after a click on the dots.

### Groups

Do you often play with the same characters together? Click **Make a group** at the bottom of Quick launch, tick them and
choose the client for each. The group gets a line at the top, with one button that starts them one after the other. Who
already plays is skipped. When all of them play, the same button stops them, after a question.

### Running games

- **Stop one** with the cross under **Running now** on Home, or with **Stop** below the character in Quick launch. Lodestone asks
  first. On Linux, what you changed in RuneLite in the last minutes can get lost.
- **Bring its window to the front** with a click on the running game (Windows and Mac).

### Starting without Lodestone's window

- **A shortcut:** in **Settings**, **Characters**, click **Shortcut** next to a character and choose a client. It comes on
  your desktop, or on Linux in your applications menu (not in the Flatpak). It only says which character to start: it
  doesn't hold your login. You delete it like any other file: it stays when you remove the account from Lodestone.
  Make it again after you move Lodestone itself.
- **The menu of the icon:** right-click Lodestone in the Dock on a Mac while it is open, or next to the clock on Windows
  when it stays in the system tray. Your groups and characters are in that menu.

### Opening, closing and updates

- **With your computer:** in **Settings**, **Startup and closing**, you can let Lodestone open by itself when you sign in to
  your computer.
- **In the system tray:** on Windows it can also stay there when you close it, with its icon next to the clock. Click it to
  open Lodestone again, or right-click it to quit.
- **Updates of your games:** Lodestone downloads them while it is open, so that Play doesn't have to. It waits while you
  play. **Settings**, **General** shows how it goes and switches it off.

### RuneScape

- **The plugin test world:** on the tab **RuneScape**, set **World** to **Plugin test** to try plugins that Jagex hasn't
  finished. That world has a save of its own. Only Play next to that choice goes there, until you close Lodestone; everything else
  starts the live game.
- **Room on your disk:** **Settings**, **RuneScape** shows how much the game has downloaded, and can clear it. Your settings,
  characters and screenshots stay.

### Old School

**Settings**, **Old School** opens the folder with your RuneLite screenshots, and the one with RuneLite's own logs. You also
set how much memory RuneLite gets there, and more: see [Settings for RuneLite and launch commands](docs/settings.md).

## How it looks

You choose how Lodestone looks in **Settings**, under **Makeover Mage**: click what you want to change in the small Lodestone there.

![Makeover Mage in the settings: a small Lodestone with the red banner of Zamorak, and below it the banners to choose from](docs/makeover-mage.png)

- **A banner** next to Play, out of 88: that of a god or another power, an elven clan, a vampyre house or a goblin tribe.
  With **Colours** on **Full** the whole window takes its colours.
- **The wall behind it** is smooth, of stone or rough, or a background of your choice.
- **The Play button** wears with use: a little with every game you start, until it is new again next month. You can also
  choose how fast that goes, or one look that stays, from new to old.
- **The theme** is that of RuneScape, as above, or of Old School:

<img src="docs/full-view-old-school.png" width="720" alt="Lodestone in the Old School theme: darker, with the small letters of that game, and the menu of the characters of three accounts open">

## Steam and controllers

**Settings**, **Startup and closing** has **Add to Steam**. Close Steam first: it would undo the change. Then Lodestone is in
your library, also on a Steam Deck (add it in desktop mode). The same button removes it.

- Add it again after you move Lodestone, and remove it there before you uninstall Lodestone.
- In Lodestone's Flatpak, and with Steam as a Flatpak, the button isn't there. In Steam itself, **Add a Non-Steam Game** does
  the same.

With a controller, the arrows or the left stick move, **A** chooses, **B** goes back, **X** stops a game after a question, and
**Y** opens Settings. Those are the places of the buttons on an Xbox controller.

<img src="docs/controller.png" width="540" alt="The bottom of Quick launch with a controller: a white line around the chosen button, and a bar that says what A, X and Y do">

It only works while Lodestone's own window is in front; in a game, Steam or the game handles the controller. You can switch
it off on the same page.

## Graphics cards

On Windows and Linux, **Settings**, **Graphics** shows which graphics cards your computer has, and on which one RuneLite ran
the last time if its GPU plugin is on. With both a fast and an economical card, such as in many laptops, you choose there which
one your games use. Until you choose, that is up to your system. On Linux this needs `switcheroo-control`, which most desktops
have; without it the page says so.

With an NVIDIA card on Wayland there is also Jagex's own fix for a RuneScape that is very slow or finds no graphics card.
In the Flatpak the page tells you when NVIDIA's driver for it is missing, with the command to install it.

## How safe the saved logins are

Lodestone never saves a login unencrypted, but the systems differ:

| | Where | Protects against |
|---|---|---|
| macOS | Login keychain, tied to Lodestone's signature | Other users, a stolen disk, and your other programs (macOS asks first) |
| Windows | A file encrypted by Windows for your user | Other users and a stolen disk. **Not** other programs that run as you |
| Linux | Your desktop's password store | Other users and a stolen disk. **Usually not** other programs that run as you while the store is unlocked |

So on Windows and Linux, a malicious program that you run can read your saved
logins. Without asking for a password at every start, a launcher can't prevent that.

This is about the *saved* logins. A game that is running has the login of its session, and RuneLite and Jagex's own
clients only take it in a way that other programs of the same user can read, on a Mac too. Such a program could also
change your launch command. So on every system: a malicious program that already runs under your user can play
as you. HDOS gets its login in another way: see [the login of HDOS](docs/files.md#the-login-of-hdos).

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

## When something goes wrong

When a game stops by itself, Lodestone says so. **See what happened** shows what is known about it, and the log of that game:

<img src="docs/what-happened.png" width="720" alt="What happened: RuneLite ran out of memory, with a button to give it more, a button to play again, and its log">

- You find the logs of your last 10 games in **Settings**, **Old School** or **RuneScape**, under **Logs**. Once a game has
  ended, your login isn't in its log, but names can be: look through it before you share it. Removing an account also
  removes the logs of its characters.
- When a game hangs, [stop it](#running-games).
- Lodestone says what it couldn't do at the bottom of its window. Errors stay until
  you close them or start something else.
- `log.txt` in the [settings folder](docs/files.md#where-things-are) has the cause of what went wrong, without your logins
  or account names. It stays on your computer and is at most 200 KB. Look through it before you add it to a report.
- Ctrl (on a Mac Cmd) and + make everything in the window larger, with - smaller.
- Settings file damaged: Lodestone names the file. Delete it and add the accounts again.
- Overlays that work through `LD_PRELOAD` don't reach the games on Linux:
  Lodestone removes it, since it can load any code into them.
- Anything else: [report it](https://github.com/Extreme-Hunt/lodestone/issues). Leave out your logins and
  character names.

## More

- [Where the games come from, and where files are](docs/files.md)
- [Settings for RuneLite and launch commands](docs/settings.md)
- [Building and changing Lodestone](docs/developing.md)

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
