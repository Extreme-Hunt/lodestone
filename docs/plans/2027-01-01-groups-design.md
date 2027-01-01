# Groups: start several characters with one click

Asked for on 1 January 2027. Part of the third of five groups of ideas; shortcuts and menus, and updates ahead of time, each
get their own design. The pictures of it were approved on the same day.

## Why

Who plays with several characters clicks one button for each of them, every time again.

## What you get

- In Quick launch, **Make a group** at the bottom. It opens a window with a name, and all characters to tick. Each one that is
  ticked has the clients to choose from. They start one after the other, in the order of the list.
- Every group has a line at the top of Quick launch: its name, who is in it, **Change**, and one button.
- That button says what it does now: **Start all 3**, **Start 1 more** when the others play already, **Starting 2 of 3…**, and
  **Stop all 3** when all of them play. Stopping asks first, as everywhere.
- Who already plays with that client is skipped. So is an account that has to sign in again: the line then says so.
- **Delete group** asks once more. The characters themselves stay as they are.

There are no groups until the user makes one.

## How

- A group is a name with characters, each with a client, in the window's own file (`window.json`).
- Starting a group is nothing new: it puts the starts in the line that the buttons already use. So a start that fails doesn't
  hold up the next one.
- A character that leaves with its account also leaves its groups. A group without characters goes too, but only once the
  account is really removed, not when it just isn't known yet.
- Characters that are hidden in the settings can be in a group: they were chosen for it.
- Home has no groups: it is for one character at a time.

## Order

1. The group itself: who starts, who is skipped
2. The line in Quick launch
3. The window to make and change one
4. README, CHANGELOG, smoke test, review
