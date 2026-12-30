# A click on a running game brings it to the front

Asked for on 30 December 2026, in the full view ("Running now") and in the simple view.

- **macOS:** the last started program with a Dock icon in the game's process group is activated, and gets the "reopen"
  message that a click in the Dock sends, which brings back a minimised window. Tried on macOS 27 with small test
  programs: in an app, loose and minimised. There was no permission to give.
- **Windows:** the topmost visible window of the game's job, restored when it is minimised.
- **Linux:** the list stays as it is. Wayland doesn't let a program bring another one to the front.
- It works for games started since Lodestone was opened, the same ones the list shows.
- When there is no window yet, Lodestone says so.

`Running` hands out a `Front`, which goes with `Event::GameStarted`, so a click never waits for a download.
RuneScape 3 in its own app (Task 6 of the Dock icons) must stay in the process group of the game that Lodestone started.
