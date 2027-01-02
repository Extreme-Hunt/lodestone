# What is new in Lodestone

Older versions: [Releases](https://github.com/Extreme-Hunt/lodestone/releases). The part of a version becomes the
text of its release.

## 0.6.1

- **RuneLite starts again** after you press Save in **Configure RuneLite**. With RuneLite's normal launch mode, Lodestone refused it for all your accounts. On Windows and Linux it now also starts with the launch mode FORK, which needs RuneLite's own program: Lodestone uses JVM instead.
- **Clicks that hit something else:** when something changed or moved just as you clicked, such as a bar that appeared above, the click could start another character or do something you didn't ask for. Lodestone now leaves such a click out.
- **Choices and logs:** a damaged part of your choices no longer takes the rest of them along. After you delete a damaged settings file and add your accounts again, your logs are still there. Logs of games that write a lot stay small.
- **Logins:** a new one can no longer get lost when Lodestone closes at the wrong moment. When you remove an account and Jagex can’t be reached, the warning that its login may still work for some time stays until you close it.
- **Clearer messages** when a game or its download doesn't work, and more of the causes are in `log.txt`.
- **Order of the buttons in Quick launch:** the down key moves a button one place, no longer all the way down.
- **Updates ahead of time:** when **Check now** for RuneLite failed or was paused, starting RuneLite no longer says that you have the newest version.
- **Several characters on RuneLite:** when RuneLite itself had an update, or was new, and you started a group or two characters right after each other, one of them could stop with an error about its files. Lodestone now waits until the first one has its files.
- **Updating Lodestone** waits while you make a group, choose a file or write a launch command, while a game is downloaded, and until you have read what went wrong in the meantime. A screen reader no longer reads every percent of it.
- **Long maintenance notices:** click one to read all of it.
- **Mac:** what you choose in **Configure RuneLite**, such as the scale or memory, now counts for your games. If you chose it there before, choose it once more. After you move to a Mac with another processor, RuneLite and the Java of HDOS are replaced by those for that Mac. HDOS can be started again for a character whose HDOS is still open, also after it got its icon. Quitting during an update no longer leaves a hidden disk behind. Shortcuts on your desktop no longer need Rosetta: make yours again if macOS asks for that.
- **Windows:** a virus scanner that holds your login for a moment no longer counts as an error. From this version on, an update also works while another user of the PC has Lodestone open. A game that hangs can't make Lodestone hang.
- **Linux:** updating also works when your home folder is a link, as on Fedora Silverblue. Where the AppImage can't mount itself and you open it with `--appimage-extract-and-run`, it opens again after an update, its menu entries and its place in Steam work, and opening it twice no longer breaks the first one. RuneScape then always unpacks in a private folder. Signing in also works when you unpacked the AppImage by hand. Shortcuts made from the AppImage have an icon.

## 0.6.0

**RuneLite now has the same plugins and settings for all your accounts.** Until now only your first account used your normal RuneLite folder, and every later one had its own. Now they all use the normal one, `.runelite` in your home folder.

- Your old folders are still there, in `Games/Jagex-Profiles` in your home folder or where you chose them. Lodestone doesn't change or delete them, but doesn't use them any more either. An account can no longer have a folder of its own.
- To take a profile along, click **Import Profile** in RuneLite and pick its file in `.runelite/profiles2` of the old folder.
- For other plugins per character, link a RuneLite profile to that character.

- **HDOS:** choose it as the client for Old School, below the Play button or in Settings under **Old School**, and you are logged in as your character. In Quick launch it can have its own button. The first start downloads the game, about 420 MB, in HDOS's own window. HDOS is made by others and is closed source: Lodestone checks its launcher, not the game that it downloads.
- **Dock icons:** on a Mac every character's game now keeps its own icon in the Dock, also when the Dock restarts. RuneLite no longer has to be installed: Lodestone downloads the official one, once for all characters.
- **Makeover Mage:** everything about how Lodestone looks is on this new page in Settings. Click what you want to change in the small Lodestone at its top: the theme, the banner of your god, the background or the Play button. You see every choice in it at once.
- **Two looks:** Lodestone looks new, after RuneScape's own windows. Under **Makeover Mage**, you can choose **Old School** instead, with the letters of that game.
- **A banner:** under **Makeover Mage**, you choose that of your god, or one of another power, an elven clan, a vampyre house or a goblin tribe: 88 in all. It hangs next to Play, with a wall in its colours behind everything. That wall is smooth, of stone or rough: they are the first backgrounds then. A background that you chose stays. With **Colours** on **Full**, bars, frames and Play follow it too. While a game downloads, the banner unrolls along with it. Without a choice nothing changes.
- **A Play button that wears:** every game you start wears it a little, with finer cracks than before, until it is new again on the first of the month. Under **Makeover Mage** you choose how fast that goes and when it is new again, or one look that stays: new, lightly used, worn or old.
- **Settings where you left them:** they open on the page that you last had open, or the first time on **Makeover Mage**, until you close Lodestone.
- **A download that stands still:** when nothing comes in for five seconds, Play says that it waits for data.
- **Flatpak:** Linux has one more download, a `.flatpak`, which runs Lodestone and its games in a sandbox. It is new: please [report](https://github.com/Extreme-Hunt/lodestone/issues) how it goes. Lodestone tells you about newer versions, but you install those yourself.
- **A plain background:** that is what you see until you choose one. If you chose Castle wall before, choose it once more under **Makeover Mage**, **Background**. To take a background away again, choose **Plain** or a wall of your god, or click it once more if it isn’t your own image.
- **One click for your client:** RuneLite, HDOS and the official client are buttons next to each other now, no longer a menu.
- **Back to your game:** click a running game to bring its window to the front, also when it is minimised. On Home that is a line under **Running now**, in Quick launch the small text below the character. Not on Linux, where a program can’t do this everywhere.
- **Stop a game:** every game under **Running now** has a cross, and in Quick launch there is **Stop** below the name of the character. Lodestone asks first. The game gets twenty seconds to close by itself. When you are logged in, RuneLite asks you too: choose **OK**, and it saves your settings. On Linux it can’t be asked to do that: there, what you changed in RuneLite in the last minutes can get lost.
- **Many games at once:** the list under **Running now** scrolls by itself now, so Play stays where it is. **Stop all** stops them together.
- **When a game stops by itself:** Lodestone says so, with the cause when it is known, and you can play again with one click. **See what happened** shows the log of the game. Your last 10 games are kept there, on your own computer and without your login. You also find them in Settings, under **Old School** and **RuneScape**.
- **Groups:** start several characters with one click. **Make a group** at the bottom of Quick launch lets you choose who, and with which client. They start one after the other, and who already plays is skipped. The same button stops them all, after a question.
- **Updates ahead of time:** Lodestone downloads new versions of the games that you have while it’s open, so Play starts at once. It waits while you play. Settings, **General** shows how it goes, can pause it, and switches it off.
- **Shortcuts:** Settings, **Characters** makes a shortcut that starts a character at once, with the client that you choose: on your desktop, or on Linux in your applications menu. It doesn’t hold your login.
- **A menu on the icon:** right-click Lodestone in the Dock (Mac), or next to the clock (Windows), to start a character or a group.
- **Graphics (Windows and Linux):** Settings has a new page that shows your graphics cards and on which one RuneLite ran. With a fast and an economical one, you choose which your games use. It is new: please [report](https://github.com/Extreme-Hunt/lodestone/issues) whether it works for you. On Linux there is also Jagex’s own fix for RuneScape with an NVIDIA card on Wayland, and in the Flatpak a warning when NVIDIA’s driver for it is missing.
- **RuneScape’s plugin test world:** on the tab **RuneScape**, choose **Plugin test** under **World** to try plugins that Jagex hasn’t finished. It has its own save, so your character in the live game doesn’t change. Everywhere else, and after you closed Lodestone, the live game starts.
- **Room on your disk:** Settings, **RuneScape** shows how much the game has downloaded and can clear it, for when the game looks broken. Lodestone asks first. Your settings, characters and screenshots stay.
- **Lodestone in Steam:** Settings, **Startup and closing** adds Lodestone to your Steam library, also on a Steam Deck. Close Steam first. Your other games there stay as they are.
- **With a controller:** the arrows or the stick move, **A** chooses, **B** goes back, **X** stops a game and **Y** opens Settings. Quick launch shows at the bottom what they do. It only listens while Lodestone is in front, and you can switch it off.
- **Your screenshots:** Settings, **Old School** opens the folder where RuneLite saves them, and the one with its own logs.
- **Your own list of characters:** Settings has a new page, **Characters**. Untick the characters you don’t want to see: they stay on your account, but no longer show on Home and in Quick launch. You also change the order of your accounts and characters there now. The dots for that are gone from the Accounts menu, the character menu and Quick launch; your order stays.
- **Home and Quick launch:** these are the new names of the full view and the simple view. The names now say what each is for; nothing else about them changes.
- **Running games stand out:** they are green now, on Home and in Quick launch. On Home you also see which characters are playing where you choose one.
- **Calmer scroll bars:** thin and quiet, and gold when you point at them.
- **Your own Quick launch:** Settings has a page for it. Choose which buttons your characters get (RuneLite, the Old School official client, RuneScape) and drag them into the order you want. You can also leave out Dragonwilds, and choose which games show their maintenance notices there.
- **The stone in the top bar** now also hangs in Quick launch, and the thin line below the bar is gone.
- **Long names:** in Quick launch the names of your characters are no longer cut off when you show many buttons.
- **One password after an update (Mac):** macOS asks for your password when a new Lodestone wants to use your saved logins. That is now one question, and no longer one for each account. After this update it still asks for each account one last time.
- **Without a mouse:** the keyboard stays on a button after you used it, and goes back to it when its menu closes. Before, you started at the top of the window again.
- **When something goes wrong:** `log.txt` now also says why Jagex refused a login and why an update of Lodestone or the news failed. A full disk is named as such, a game that stops right after its start is no longer silent, and without internet no empty sign-in window opens.
- **Removing an account:** Lodestone tells you when Jagex couldn’t be told. When you sign in again, your older login ends.
- **Your logins are safer:** before Lodestone renews one, it makes sure that the new one can be saved, also on a full disk. Only KDE Wallet can’t tell that in time. Quitting at that moment no longer loses it either.
- **Your choices are safer:** when the file with them can’t be read, it is kept as `window.json.bad` and no longer replaced, and Lodestone says so.
- **Slow connections:** a large download that keeps going may now take an hour, no longer 15 minutes.
- **Windows with UTF-8 for all programs:** RuneLite no longer refuses to start there.
- **Linux:** when your password store isn’t open yet, such as KeePassXC without its database, Lodestone says so. It no longer asks you to sign in again, and removing an account no longer leaves its login behind.
- **Settings:** in a narrow window, long texts are no longer cut off. The folders of RuneLite and HDOS are written the short way, such as `~/.runelite`, on macOS and Linux.

## 0.5.0

- **Move your characters:** drag them by their dots into the order you want, within their account. It works in the character menu and in the simple view, also with the up and down keys after a click on the dots.
- **A look of its own:** the top bar now has Lodestone's stone between two compass needles.
- **Fedora:** there is an `.rpm`, which installs the libraries it needs. If you use the `.tar.gz`, that keeps updating itself. To switch, first run its `./install.sh --uninstall`; your accounts stay.
- **Windows without installing:** a `.zip` that you only unpack. It updates itself too.
- **Arrow keys:** in the Accounts menu they could move an account by accident. They now skip the dots.
- **Play:** moving accounts no longer changes who Play starts.
