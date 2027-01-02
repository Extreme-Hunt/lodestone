# Starting a game without the window: shortcuts and menus

Asked for on 1 January 2027. Part of the third of five groups of ideas. The pictures of it were approved on the same day.

## Why

Who always plays the same character opens Lodestone, looks for it and clicks. That can be one click on the desktop, or in
the menu of an icon that is there already.

## What you get

- **Shortcuts**: in Settings, **Characters**, every character has **Shortcut**. It makes one on the desktop that starts the
  client that you choose. On Linux it is a line in the applications menu: not every desktop shows what is on it.
- **Menus**: a right click on Lodestone's icon next to the clock (Windows, with "Keep it in the system tray"), or in the Dock
  (Mac, while Lodestone is open). It has your groups, and every character with its clients.
- A game that runs already isn't started again: it comes to the front.

There are no shortcuts until the user makes one. The Flatpak has none: the desktop's menu isn't in its sandbox.

## How

- A shortcut starts Lodestone with `--start <client> <character>`. That is the number that Jagex gives a character, not a
  login. Any program of the user can start Lodestone this way, as it could start the game itself. Only known clients and
  plain numbers and letters are accepted, and only characters that are in Lodestone start.
- When Lodestone is open already, the new one passes it on and ends. On Linux and macOS by a socket in the settings folder,
  which only the user can open. On Windows by a small file there, with the signal that already brought the window back. The new one
  waits until it was heard; otherwise it tries again, as the open one may just be closing.
- What is asked while Lodestone is busy, or doesn't know its accounts yet, waits for its turn. When that
  isn't at once, the window opens and says so. It also opens for what goes wrong, instead of staying in the tray.
- What has the same name on the desktop stays; the new one gets a number.
- **Windows**: a `.lnk` file, made by Windows itself. **macOS**: a small app with a script that opens Lodestone; it isn't
  signed, which macOS only asks of downloads. **Linux**: a `.desktop` file.
- The Dock asks a program for its menu in a way that winit has no answer to, so Lodestone adds that answer.
- The menus are made again when the accounts, groups or settings change. What a line starts is in the line itself, so a
  click on an old menu can't start somebody else.

## Not sure yet, in the smoke test

- The menu in the Dock can't be tested without a person.
- macOS asks once whether Lodestone may use the desktop folder.

## Order

1. What a shortcut asks, and how it reaches an open Lodestone
2. Making shortcuts, per system
3. The menus
4. README, CHANGELOG, smoke test, review
