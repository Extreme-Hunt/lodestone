# Lodestone smoke test

Run by hand after installing. For each item, fill in Observed. The first part is for
Windows and Linux; the rest is for macOS.
Never paste session, token or code values into this file.

## Windows and Linux

Needs real accounts and, on Linux, a real desktop (WSL is not enough).

| # | Check | Expected | Windows | Linux |
|---|-------|----------|---------|-------|
| P1 | Install with the script, open from the Start or applications menu | opens with its icon, no black window | | |
| P2 | Open it a second time | Windows: the first window comes to the front. Linux: "Lodestone is already open" | | |
| P3 | Add an account, paste the password with Ctrl-V, sign in completely | "Signed in as …"; the login window closes. If it stalls, close it: the message names the address that Lodestone blocked | | |
| P4 | Add a second account | starts at an empty form | | |
| P5 | Restart Lodestone | both accounts are there, no new sign-in needed | | |
| P6 | Start RuneLite for one character of each account | first time downloads about 48 MB; both run at once, each logged in as its own character, no black window | | |
| P7 | Close Lodestone while RuneLite runs | RuneLite keeps running | | |
| P8 | Start RS3 | downloads, then starts logged in as the character | | |
| P9 | Start RS3 for a second character | record whether both run | | |
| P10 | Change one byte of `games/runelite/runelite-….jar`, start RuneLite | "damaged or changed; downloading them again", then it starts | | |
| P11 | Go offline and start RuneLite | "Jagex can’t be reached — check your connection, any VPN and your computer’s clock, and try again"; the account is not marked | | |
| P12 | End Lodestone in the task manager while the login window is open | the login window closes within a second | | |
| P13 | Linux: lock the password store, start a game | the desktop asks to unlock; cancelling gives a message and doesn't mark the account | n/a | |
| P14 | Remove an account | gone after a restart; `~/.runelite` is still there | | |
| P16 | Uninstall with the script | program and menu entry gone; it says what is kept | | |
| P17 | Start a game and look at Lodestone again, then close the game | Lodestone stays open, or minimises when that is switched on in the settings; "Running now" lists it and stops doing so when it closes | | |
| P18 | Dragonwilds tab, Play on Steam | Steam opens the game or offers to install it | | |
| P19 | Settings, Makeover Mage, Background: the official wall, your own picture, a text file renamed to `.png` | the first two show at once and after a restart; the third gives a message and changes nothing | | |
| P20 | With a maintenance notice of Jagex active (usually Wednesday morning, UTC) | the red bar shows it on the tab of that game and in Quick launch; closed with the cross it stays away, also after a restart | | |
| P21 | Quick launch: click RuneLite for a character of each account, right after each other | both start, one after the other; the window stays open; "RuneLite running" shows below both names until they close | | |
| P22 | Windows installer: open it on a computer without Rust | installs without asking for an administrator, "Open Lodestone" starts it, listed with its icon under Settings, Apps | | n/a |
| P23 | Open a newer installer while Lodestone is open | asks to close it first, then updates; accounts and settings are still there | | n/a |
| P24 | Settings, Characters: drag an account and a character by their dots, and untick a character | the same order in the character menu and Quick launch, without that character, also after a restart; Play starts one that is shown | | |
| P25 | During a weekly update of a game: the light above Play | orange once Jagex announces it, red while the worlds are down, green and without the red bar within a minute after they are back | | |
| P26 | Settings, Old School: Configure RuneLite; set a scale and save; start that account and another one | RuneLite's options open; both games have the new scale, because the accounts share the folder | | |
| P27 | Choose your own RuneLite jar and press Play, then Use official and press Play | first your own RuneLite starts, logged in; then the official one | | |
| P28 | Linux: launch command `gamemoderun mangohud %command%` for RuneLite and for RuneScape | both start with MangoHud; Running now goes away when the game closes | | |
| P29 | Settings, Makeover Mage, Background: Official torches | the preview and the background load | | |
| P30 | Windows, macOS: choose Official client below Play and press Play | "Downloading Old School (first time, ~20 MB)…", then it starts, logged in as the character | | |
| P31 | Start the official client for a second character, while the first is open | record whether both run | | |
| P32 | Quick launch with the official client chosen | the button says Old School; "Old School running" shows below the name | | |
| P33 | Settings, Startup and closing: start Lodestone when you sign in; restart the computer | Lodestone opens by itself, and the news appears once there is internet | | |
| P34 | Windows: switch Lodestone off in Task Manager, Startup apps, then open Lodestone's settings | the box is no longer ticked; ticking it switches it on again | | n/a |
| P35 | Windows: choose to keep it in the system tray and close the window; click the icon; close again and start Lodestone from the Start menu; close again, right-click the icon and quit | the icon appears as soon as it is chosen and stays while the window is open; the window comes back to the front both times; quitting removes the icon | | n/a |
| P36 | With a newer version published: press Update in the notice, with a game open that Lodestone started | it downloads, closes, installs and opens again as the new version, and says so; the game stays open; accounts and settings are still there. On Ubuntu and Debian it asks for your password | | |
| P37 | Update again, but press Cancel: in the download; on Windows in the installer; on Ubuntu in the password question | the old version stays or opens again, says what happened, and offers Download after the last two | | |
| P38 | macOS and Windows: start RuneLite for two characters and RuneScape for one, minimise one of them, and click each in "Running now" and in Quick launch | the right window comes to the front each time, also the minimised one; on Linux the list can't be clicked | | |
| P39 | Settings, Quick launch: tick all buttons, drag RuneScape to the top, and switch off the Old School notices | each character has the buttons in the new order and each starts its own client; the notice of P20 is only on its own tab | | |
| P40 | Choose HDOS below Play and press Play | "Downloading HDOS…", then HDOS downloads the game in its own window and starts, logged in as the character | | |
| P41 | While HDOS is open: look for the session in the command lines (`ps -axww`, or Task Manager's column "Command line"), in the environment, in `hdos-logins` and in all files in `hdos` | nowhere; `hdos-logins` is empty some seconds after the game opened | | |
| P42 | Start HDOS for a second character right after the first | it waits some seconds and starts; both stay open and logged in | | |
| P43 | Two characters with their own default profile in HDOS | each gets the right one at the login | | |
| P44 | Close Lodestone while HDOS is open, start it again and start HDOS for another character | the first game goes on, and the second starts | | |
| P44a | Close Lodestone while HDOS still downloads the game for the first time, and open Lodestone again | HDOS starts logged in, and `hdos-logins` is empty some seconds later | | |
| P44b | HDOS updates or restarts itself | it stays logged in, or starts again from Lodestone; record it | | |
| P45 | Windows: while HDOS runs, is its launcher still in Task Manager? | record it: the login file stays until that ends | | |
| P46 | macOS: two HDOS clients, not for the first time; `killall Dock` | two icons with HDOS's logo, before and after, and each opens its own window | | |
| P47 | Settings, Makeover Mage, Theme: choose Old School and back, then restart Lodestone | the whole window changes at once, nothing moves or is cut off, and the choice stays; the letters are sharp | | |
| P48 | Update from 0.5.0 without ever having chosen a background, and once with Teal ruin chosen | the first shows the plain background, the second keeps Teal ruin | | |
| P49 | Settings, Makeover Mage, Background, without a god: choose your own picture, then Plain | the picture goes at once and stays away after a restart | | |
| P50 | Flatpak: install it, sign in, and restart Lodestone | the desktop may ask to unlock its password store; the account is still there after the restart | n/a | |
| P51 | Flatpak: start RuneLite, HDOS and RuneScape, on Wayland and on X11 | each opens, logged in as the character, with sound; RuneLite's settings are still there the next time | n/a | |
| P52 | Flatpak: close Lodestone while a game is open, and open it again | the game goes on, and another one starts | n/a | |
| P53 | Flatpak: a news item, Dragonwilds, and your own background | the browser, Steam and the desktop's file window open | n/a | |
| P54 | Flatpak: start Lodestone when you sign in; restart the computer | the desktop may ask first; Lodestone opens by itself | n/a | |
| P55 | Flatpak: install a newer file over it | the accounts and settings are still there | n/a | |
| P56 | Settings, Makeover Mage, Play button: choose each look, then Wears with use and Quickly; start a few games from Home and from Quick launch; restart Lodestone | every change is smooth and the small Lodestone shows it too; Play is as worn after the restart | | |
| P57 | Set the system to show less movement, restart Lodestone and choose another look | it changes at once | | |
| P58 | Settings, Makeover Mage: click the Play panel, the wall, the top bar and Play in the small Lodestone; choose a few banners, also a clan, a house and a tribe, with both colours, all three walls and in both themes; look at Home and Quick launch; restart Lodestone | each click opens those choices; the banner, the wall and the stone below the top bar change at once and everything stays easy to read; the same banner hangs after the restart | | |
| P59 | With a banner: make the window as small and as large as it goes, start a game, then choose a background, and after that a wall of the god | the symbol is whole or left out, no button moves; your background is there instead of the god's wall until you choose that again | | |
| P60 | With a banner: remove RuneLite from Lodestone's data folder and click Play, on a slow connection if possible; then choose another god | the banner rolls up, comes down with the download and hangs when it is done, and its roll turns the right way; the new one drops in about a second; nothing else moves | | |
| P61 | During such a download, switch the internet off | after five seconds Play says "Waiting for data…", after half a minute there is a message and the banner hangs | | |
| P62 | Start RuneLite, log in, change a setting in it and stop it in Lodestone at once; do the same with HDOS, RuneScape and the official client | Lodestone asks first; the game closes within about twenty seconds and nothing of it is left in the task manager; no message that it stopped by itself. Windows: RuneLite comes to the front and asks too; after OK it still has the setting. A browser opened from the game stays open | | |
| P63 | Stop RuneLite while its launcher still downloads | it stops, and starts normally after that | | |
| P64 | Close each client the normal way after more than ten seconds | no message that it stopped by itself; What happened says that it was closed | | |
| P65 | End a game with a fault (Linux: `kill -SEGV` its process) | RuneLite and HDOS: the message that it stopped by itself. RuneScape and the official client: record what happens | | |
| P66 | Set RuneLite's memory to 128 MB in its options and play | it stops; the message says that it ran out of memory | | |
| P67 | Play each client, close it, and search the files in `logs` in the settings folder for the session and the character id | not there, also not when Lodestone was closed first and opened again after the game | | |
| P68 | Flatpak: P62, P64, and Open folder for screenshots and logs | the same, and the file manager opens | n/a | |
| P69 | On a laptop with two graphics cards: Settings, Graphics; choose each card in turn and start RuneLite (GPU plugin on), HDOS, RuneScape and the official client | both cards are named. The task manager, or `nvidia-smi` on Linux, shows each game on the chosen card, and the page names it for RuneLite | | |
| P70 | Windows: set RuneLite's `java.exe` to another card under Settings, Display, Graphics in Windows itself; choose a card in Lodestone and play; then let the system choose and play | the choice in Windows stays; all others that Lodestone made are gone after the last start | | n/a |
| P71 | Linux with NVIDIA on Wayland: start RuneScape without and with the fix | record both: whether it starts, how fast it is, and whether `zink` is in the name of the card that it says it uses. If not, try `__GLX_VENDOR_LIBRARY_NAME=mesa` in front of the launch command | n/a | |
| P72 | Flatpak with NVIDIA: remove the package `org.freedesktop.Platform.GL.nvidia-…`, open Settings, Graphics, and run the command that it shows | the page warns, and after the command and a restart it says that the driver fits | n/a | |
| P73 | Windows with the screen at 150%: start RuneLite | its text is sharp | | n/a |
| P74 | Quick launch: make a group of three characters of two accounts, each with another client; start it, close one game, start it again, and stop all of them; restart Lodestone | they start one after the other, the second time only the one that was closed; Lodestone asks once and all three stop; the group is still there | | |
| P75 | Settings, Characters: make a shortcut for RuneLite; use it with Lodestone closed, with Lodestone open, twice quickly, and while the game runs | Lodestone opens and the game starts, once; an open Lodestone starts it without a second window; a running game comes to the front (not on Linux) | | |
| P76 | Use that shortcut after removing that account from Lodestone; and, with the account there, without internet while Lodestone is in the tray | the window opens and says what is wrong | | |
| P77 | Windows: switch on "Keep it in the system tray", close the window, right-click the icon and start a character and a group; then quit there | the games start, the window stays closed, and a name that has changed is right. With the menu open while an account changes, nobody else starts | | n/a |
| P78 | Put an older RuneScape in place (or wait for a new version), start Lodestone and open Settings, General | the update downloads by itself; Pause and Continue work; Home says "Newest version is ready", and Play starts at once | | |
| P79 | During such a download press Play for another client, and once for the same one | the other starts within some seconds, and the download goes on when you stopped playing; for the same one Play shows the download | | |
| P80 | On a computer without any game: start Lodestone and wait a minute | nothing is downloaded; the list says "Not installed" | | |
| P81 | Home, tab RuneScape: choose **Plugin test** under World and press Play; then start the same character in Quick launch, and once more after Lodestone was closed and opened | the first is on a test world, with a save of its own (record what the game calls it); the other two are in the live game | | |
| P82 | Settings, RuneScape: with RuneScape open, and once more after it closed, clear the downloaded files. Also with RuneScape started by something else than Lodestone, and (Flatpak) with Lodestone closed and opened again while RuneScape runs | while it is open they stay, with a message; after that the size is gone, and the game starts, downloads again and still has its settings | | |
| P83 | Settings, Startup and closing, **Add to Steam** with Steam open, then with Steam closed; open Steam. Remove it again. Do this with other games from elsewhere in the library | with Steam open it says so and changes nothing. After that Lodestone is in the library with its icon, and starts from there; the other games are as they were | | |
| P84 | With a controller: start a game in Quick launch, stop it with X, open Settings with Y and go back with B; hold the stick down. Then play with the controller while Lodestone is open behind the game | the bar at the bottom says what A does; the focus is always in view; in the game nothing happens in Lodestone | | |
| P85 | P84 on a Steam Deck, with Lodestone started from Steam, also in gaming mode | the same, and one press is one step, also with Steam’s desktop layout for the controller and with its overlay open and closed | n/a | |
| P86 | P84 in the Flatpak, with Flatpak older and newer than 1.15.6 | the newer one works as P84; in the older one the controller does nothing and the rest works | n/a | |

## macOS: setup checks

| # | Check | Expected | Observed |
|---|-------|----------|----------|
| S1 | `packaging/macos/create-signing-identity.sh`, then `security find-identity -v -p codesigning \| grep "Lodestone Local Signing"` | one line; running the script again exits 0 with no duplicate | |
| S2 | `packaging/macos/bundle.sh --install` (a "codesign wants to sign using key" prompt appears: click Allow, not Always Allow), then `codesign -dv ~/Applications/Lodestone.app 2>&1 \| grep 'Authority=Lodestone Local Signing'` | one matching line; a second `bundle.sh` asks for the key again (proves no always-allow ACL on the key) | |
| S3 | Keychain: with two or more accounts, rebuild with `--install` and start a game for each account; choose Always Allow | macOS asks once for access to the saved logins, not for each account, and not again until the next build | |

## macOS: checklist

| # | Check | Expected | Observed |
|---|-------|----------|----------|
| 0 | Since the Windows and Linux work: put a harmless `{"scale":2}` in `<home>/.runelite/launcher/settings.json` and start RuneLite | RuneLite uses it (it is twice as large), which shows that this is the file its launcher reads | |
| 1 | `LODESTONE_TEST_RS3_APP=/path/to/an/installed/RuneScape.app LODESTONE_TEST_RUNELITE_APP=/path/to/an/installed/RuneLite.app LODESTONE_TEST_JAVA=/path/to/a/JDK/bin/java cargo test --lib -- --ignored --skip readme_images --skip pictures` (library tests only: the login-window test is item 2, and `real_rs3_verifies` needs the first variable) | passes (keychain, signatures, live RS3 install). The keychain test runs unsigned, so it does not prove the signed-app grant: S3 does | |
| 2 | Login window | 500x800; Cmd-V and Cmd-A work; closing the window reports Cancelled; Cmd-Q reports Cancelled; a full sign-in reports Captured. The first three are also covered by `cargo test --test helper_smoke -- --ignored --nocapture` | |
| 3 | Add both Jagex accounts | the second starts at an empty form (no reuse of the first login) | |
| 4 | Consent loads right after stage-1 capture | consent page appears. If it fails, record it and add the `Continue` round-trip | |
| 5 | Allowed hosts: run with `LODESTONE_DEBUG=1` (stderr) and sign in | stderr shows `allowed host:` only for `account.jagex.com` and `challenges.cloudflare.com`, and no `blocked host:` line. If a sign-in stalls, close the window: the error names the blocked host ("The sign-in page needed <host>, which Lodestone doesn't allow yet"); check what it is before adding it to `LOGIN_ALLOWED_HOSTS` | **Settled 2026-12-02:** a real sign-in navigated only to `account.jagex.com` and `challenges.cloudflare.com`; these became the allowlist |
| 6 | `aud` values of both id_tokens | match `com_jagex_auth_desktop_launcher` and `1fddee4e-b100-4f4e-b2b0-097f9088f9d2` | **Settled 2026-12-02:** consent id_token `aud` = `["1fddee4e-b100-4f4e-b2b0-097f9088f9d2"]`, launcher id_token `aud` = `["com_jagex_auth_desktop_launcher"]`, exactly what the strict checks expect. The temporary `debug_aud` print was removed; a mismatch now shows only as a rejected sign-in |
| 7 | Cloudflare check | completes inside the login window (about:blank / srcdoc frames allowed) | |
| 8 | Launch RuneLite for one character per account at once, both logged in | both use `~/.runelite`; plugins work in both, and a setting changed in one is there after both are closed and started again. Then put a deliberately bad `~/.runelite/launcher/settings.json` in place (e.g. `clientArguments` containing `--insecure-write-credentials`): the launch must be refused. Restore it afterwards | |
| 8a | Update from 0.5.0 with an account that had its own folder in `Games/Jagex-Profiles` | RuneLite starts with the settings of `~/.runelite`, and nothing in the old folder has changed. | |
| 8b | Start two characters right after each other when `~/.runelite` isn't there yet | both start while RuneLite still downloads its files | |
| 8c | Two characters with their own default profile in RuneLite | each gets the right one at the login | |
| 9 | RuneLite JVM guard | launch is refused if an unknown JVM arg is added to the RuneLite config; without `-XX:+DisableAttachMechanism` in it (a RuneLite that was never started) it launches; the message names the offending argument | |
| 10 | RuneLite update adding a JVM option | launch is blocked until the allow-list is updated. To spot it: the refusal message names the new option; compare against `vmarg_allowed` in `src/clients/runelite/options.rs` and add it only after reading what it does | |
| 11 | RS3: two different characters at once | both run. If it fails, record the symptom; fallback is a per-account `HOME` (new task) | |
| 12 | Remove an account, and later the last one | the other accounts still start a game; after the last one `security find-generic-password -s local.lodestone.account` reports not found | |
| 12a | Update from 0.5.0 with two accounts and start a game for each | macOS asks for each account once more; then Keychain Access has one item of Lodestone, "all-accounts-1" or "all-accounts-2" | |
| 13 | Renewal: after a session expires (or revoke it on another device), launch | renewal happens. Record whether the refresh-token path works or falls back to "Sign-in needed" | |
| 14 | Search `log.txt` in the settings folder, the games' logs and the terminal output of the whole run for any session or token value | none present | |
| 15 | Tampered copies: with every game closed, append one byte to a `RuneLite.jar` inside `~/Library/Application Support/Lodestone/characters/<id>/RuneLite.app` and launch that character. Then add `"-javaagent:/tmp/x.jar"` to `vmArgs` in its `Contents/Resources/config.json` and launch again | the first time the copy is made again and starts; the second time it is refused with a message that names the option, and the file stays as it is. Delete the copy afterwards | |
| 15a | Choose a RuneLite.app of your own in Settings with one byte appended to its `RuneLite.jar`, and launch | refused with "Refusing to launch: … failed code-signature verification"; no RuneLite window appears. "Use official" resets it | |
| 16 | Offline launch: turn Wi-Fi off, launch RuneLite for a signed-in account | error "Jagex can’t be reached — check your connection, any VPN and your computer’s clock, and try again"; the account is not marked "needs sign-in" and launches again once Wi-Fi is back | |
| 17 | RS3 offline fallback with RS3 already installed: block only the CDN (add `127.0.0.1 jagex.akamaized.net` to `/etc/hosts`), launch RS3, then remove the line | info "Couldn't update RuneScape (network problem); using the installed version", and RS3 launches. With no RS3 installed (move `~/Library/Application Support/Lodestone/RuneScape.app` aside), the same launch is an error "Couldn't download RuneScape — check your connection" | |
| D1 | Two logged-in characters of the same account, with RuneLite and then with the official Old School client; `killall Dock` | each keeps its own icon, and each icon opens its own window | |
| D2 | The same on a Mac where Lodestone never had RuneLite | it downloads RuneLite once, and macOS doesn't say that anything is damaged or ask to change other apps | |
| D3 | Search for RuneLite in Spotlight and in the Apps view | the copies aren't there | |
| D4 | With one client open, make the copies outdated (change `CFBundleShortVersionString` in the `Info.plist` of both to `1.0`), and start the other character | the closed one is made again and starts; the open one goes on | |
| D5 | Remove an account with its games closed | the folders of its characters under `characters` are gone; `~/.runelite` is still there | |
| D6 | RuneScape for two logged-in characters; `killall Dock` | each keeps its own icon | |
| D7 | In RuneScape change the size of the window, tick "don't ask me again" when closing, and start it again | the size is the same, and it closes without asking | |
| D8 | Close RuneScape; after ten seconds `pgrep -lf 'rs2client\|RuneScape\|rs3-game'` | nothing | |
| D9 | Close Lodestone while RuneScape is open | the game goes on, and closes as in D8 | |
| D10 | Update Lodestone while RuneScape is open | the game goes on | |
| D11 | Close RuneScape and start the same character again at once | it starts within some seconds, with its own icon after `killall Dock` | |
| D12 | P62 to P67 on a Mac | the same. After Stop, RuneScape is gone as in D8, and other RuneLites go on | |
| D13 | Right-click Lodestone in the Dock with its window open, minimised and closed to another space; start a character and a group; rename a group and look again | the menu has your groups and characters above the lines of macOS itself, the games start, and the new name is there | |
| D14 | P75 and P76 on a Mac | the same. macOS may ask once whether Lodestone may use the desktop folder; the shortcut opens without a warning | |
| 18 | First RS3 install: with no installed RS3, launch RS3 | status "Downloading RuneScape (first time, ~15 MB)…" with a progress bar; later launches say "Checking for RuneScape updates…" | |
