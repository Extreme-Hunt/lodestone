# Settings for RuneLite and launch commands

In **Settings**, under **Old School** and **RuneScape**:

- **Game client** chooses between RuneLite, HDOS and Jagex's official client for Old School (Windows and Mac). The same
  buttons are below Play.
- **Configure RuneLite** opens RuneLite's own launch options for all accounts, such as memory, scale and safe mode.
- **Your own RuneLite jar**, under **Advanced**, starts a RuneLite that you built yourself (Windows and Linux). Lodestone can't check
  that file, and it gets your login, so only use one that you trust.
- **Launch command** starts a game through another program, as in Steam. `%command%` stands for the game:
  `gamemoderun mangohud %command%`, or `NAME=value %command%` to set a variable. Put a path with spaces in double
  quotes. No shell reads the text, so things like `&&` don't work. That program can use your login too.
  In the Flatpak, commands such as `gamemoderun` don't work.
