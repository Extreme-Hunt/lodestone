# RuneScape: the plugin test world, and clearing the game's files

Asked for on 1 January 2027. The fourth of five groups of ideas. The pictures of it were approved on the same day.

## Why

- Jagex tests plugins that aren't finished on worlds of their own. Until now you needed a special link for those.
- RuneScape keeps what it downloads, which can grow to many GB. When the game looks broken, starting over with those
  files can help, but they are in a hidden place.

## What you get

- On Home, tab **RuneScape**, below the character: **World**, with **Live game** and **Plugin test**.
- In Settings, **RuneScape**: how much room the downloaded files take, and **Clear…**. It asks first.

## The plugin test world

- RuneScape's own program reads which worlds there are from an address that it gets when it starts (`--configURI`, on all
  three systems). The test worlds have such an address too: `jav_config_beta.ws`, next to that of the live game on
  Jagex's own website. So it is the same program, with the same checks and the same login.
- Jagex keeps the progress on those worlds apart from the live game. Lodestone says so next to the choice.
- **It is never on by surprise.** The choice is only for Play on Home, where you see it. Quick launch, groups, shortcuts and
  **Play again** start the live game, and so does Home after Lodestone was closed. Else somebody could play for hours
  on a world that doesn't count.

## Clearing the files

- Only files with these names go: `js5-<number>.jcache`, `ObjCache.jcache` and `ShaderManager.jcache`, in RuneScape's own
  folder. The settings of the game are files of the same kind next to them, and hold parts of the login, so Lodestone
  works with a list of what may go and not with one of what must stay. Plugins, and anything unknown, stay too.
- Not while RuneScape is open, also when something else started it. On Windows the files can't be opened then; on macOS
  and Linux Lodestone looks for the program `rs2client`. A Flatpak can't see every program, so on Linux it also asks the
  system whether anybody has one of the files open. Some file systems can't tell, such as those over a network.
- Without such files, there is nothing to see about this in Settings.
- Where the test worlds keep files of their own isn't known, so those aren't counted.

## Order

1. The world
2. Clearing the files
3. README, CHANGELOG, smoke test, review
