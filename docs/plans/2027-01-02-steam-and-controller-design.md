# Lodestone in Steam, and with a controller

Asked for on 1 January 2027. The last of five groups of ideas. The pictures of it were approved on the same day.

## Why

- On a Steam Deck everything starts from Steam, and there is no keyboard or mouse. Lodestone had to be added by hand, and
  then only worked with the trackpad.
- On other computers too, some people open all their games from Steam.

## What you get

- Settings, **Startup and closing**, **Steam and controllers**: **Add to Steam**, and after that **Remove from Steam**.
- With a controller, the arrows or the left stick move, **A** chooses, **B** goes back, **X** stops a game and **Y** opens
  Settings. Quick launch shows at the bottom what they do, as long as the controller was used last.
- **Use Lodestone with a controller** is on from the start. Nothing is added to Steam until somebody asks for it.

## Steam

- Steam keeps games from elsewhere in `userdata/<account>/config/shortcuts.vdf`, a small file of its own kind. It has no
  other way to add one without asking the user to look for the program.
- **Nothing of other games may get lost.** Lodestone only changes the file when writing down what it read gives exactly
  the same file again. With anything unknown in it, it stays as it is, with a message.
- Steam writes its own list over the file when it closes. So Lodestone refuses while Steam is open.
- The line has a number of its own, which never changes. That way Lodestone finds it again, and a Lodestone that was moved
  replaces the old line. What the user changed in Steam, such as the name, launch options or a collection, stays.
- It is for who used Steam last. When that isn't known and there are several, there is no button.
- There is no button in Lodestone's Flatpak, which can't reach Steam's files and shouldn't. The README says how to add it
  in Steam itself. Steam as a Flatpak can't start programs outside its own sandbox, so that one is left out too.

## The controller

- The crate `gilrs` reads controllers on all three systems. It knows the buttons of hundreds of them, and can be used
  without a window, so the rest of Lodestone doesn't change.
- A press does what a key does: the arrows move the focus, A is Enter, B is Escape. So everything that works with the
  keyboard works with it, and there is one set of rules for the focus.
- **Only while Lodestone has the focus.** Otherwise playing a game would press buttons in Lodestone. In a game, Steam or
  the game itself handles the controller.
- It looks for controllers from the first time that Lodestone has the focus, on a thread of its own. Who switches it off
  before never starts it.
- Steam can show a controller a second time, as one of its own. The same press on two within 40 milliseconds counts once,
  and each has a stick of its own, so the one that is a little behind doesn't press again.
- On its desktop Steam can also type a key for a press. Then whichever comes first counts, unless that is a key that does nothing there.
- On Windows `gilrs` asks for controllers again and again, which costs a little power. So there it stops completely while
  Lodestone doesn't have the focus. On macOS and Linux waiting costs nothing.
- A menu closes when the focus leaves it. In the log of a game, up and down scroll, and left and right leave it.
- X asks first, as the mouse does. It is about the character that has the focus, or about the only game that runs.
- On Linux this needs `libudev`, which comes with systemd. The Flatpak gets one more permission, for controllers only.
  Flatpaks older than version 1.15.6 don't know it: there it does nothing, and everything else works.

## Not

- Writing text with a controller. Names and launch commands still need a keyboard, or that of Steam (Steam and X).
- Dragging characters into another order.

## Order

1. Adding to Steam
2. The controller, and the bar in Quick launch
3. Packages, README, CHANGELOG, smoke test, review
