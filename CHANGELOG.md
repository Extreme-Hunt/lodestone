# What is new in Lodestone

Older versions: [Releases](https://github.com/Extreme-Hunt/lodestone/releases). The part of a version becomes the
text of its release.

## Next version

- **Dock icons:** on a Mac every character's game now keeps its own icon in the Dock, also when the Dock restarts. RuneLite no longer has to be installed: Lodestone downloads the official one, once for all characters.
- **Back to your game:** click a running game to bring its window to the front, also when it is minimised. In the full view that is a line under **Running now**, in the simple view the small text below the character. Not on Linux, where a program can’t do this everywhere.
- **Hide the dots:** once your accounts and characters are in the right order, you can hide the dots for moving them, in Settings under **General**. Your order stays.
- **Your own simple view:** Settings has a page for it. Choose which buttons your characters get (RuneLite, the Old School official client, RuneScape) and drag them into the order you want. You can also leave out Dragonwilds, and choose which games show their maintenance notices there.
- **Settings:** in a narrow window, long texts are no longer cut off.

## 0.5.0

- **Move your characters:** drag them by their dots into the order you want, within their account. It works in the character menu and in the simple view, also with the up and down keys after a click on the dots.
- **A look of its own:** the top bar now has Lodestone's stone between two compass needles.
- **Fedora:** there is an `.rpm`, which installs the libraries it needs. If you use the `.tar.gz`, that keeps updating itself. To switch, first run its `./install.sh --uninstall`; your accounts stay.
- **Windows without installing:** a `.zip` that you only unpack. It updates itself too.
- **Arrow keys:** in the Accounts menu they could move an account by accident. They now skip the dots.
- **Play:** moving accounts no longer changes who Play starts.
