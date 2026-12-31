# Two themes, choices as buttons, and a plain background

Date: 31 December 2026. Status: approved from pictures of a working try-out.

## What changes

1. **Two themes: RuneScape and Old School.** RuneScape is the default and replaces the look Lodestone had. Settings,
   General has the choice, and it works at once. Nothing else differs between them: every part stays in its place.
   - RuneScape: Noto Sans and Cinzel, bronze frames, title bars like stone but without a pattern. The open tab is dark
     with a gold line on top, between thin lines. Play is gold with cracks, without other decoration.
   - Old School: the game's own small letters, dark brown, thin gold edges.
2. **Choices are buttons next to each other,** no longer a menu: the client for Old School (on Home and in Settings)
   and what closing Lodestone does. Each button gets the room its name needs, so nothing is cut off in the smallest window.
3. **A plain background is the default.** It is also the first of the backgrounds. Clicking the chosen background again
   goes back to it, except your own image: there a click asks for another one, as before.
4. **No title above a settings page.** The list on the left says it already. Only "Advanced" stays, in the middle of a
   line, because it divides a page.

## Choices saved by an older version

Until now the file always said `castle`, also when nobody chose it. So `castle` in a file without a theme counts as not
chosen, and becomes plain. Who did choose the castle wall has to do so once more. Other backgrounds stay.

## A background that doesn't load at the start

The plain one shows, and no longer the castle wall. The choice stays, and the next start tries again.

## How

- `Palette` in `ui/theme.rs` holds the colours, one for each theme. `theme::now()` gives the current one. It is kept
  per thread, because only the window draws, and the tests draw many windows at the same time.
- `ui/surface.rs` paints what differs in shape: bars, frames, tabs, buttons and fields.
- The letters of Old School are only sharp at 16 pixels and twice that, so that theme uses only those two sizes.

Approaches not taken: a theme as a file that users can change (nobody asked, and the shapes differ too, not only
colours), and keeping the old look as a third theme (the new one replaces it).

## Not a goal

Following each game's tab with its own theme, or a light theme.
