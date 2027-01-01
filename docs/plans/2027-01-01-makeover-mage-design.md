# Makeover Mage: one place for how Lodestone looks

Date: 1 January 2027. Status: approved, from three clickable ideas.

## Why

The theme and the Play button were under General, and the god's banner and the background each had a page. They change
the same picture, and two of them depend on each other, so you went back and forth to see what a choice did.

## What

- **One page, Makeover Mage**, the first in Settings. General keeps what isn't about looks.
- **A small Lodestone at the top**, in the theme, god, background and wear of now. The words in
  it are examples. Click a part of it to change that part: the top bar for the
  **Theme**, the Play panel for the **God banner**, the wall for the **Background**, and Play for the **Play button**.
- **Four buttons below it** do the same, for the keyboard and screen readers, and to see what there is.
- Below those are the choices of that one part. Only they scroll; the small Lodestone stays in view.
  A whole banner with its name always fits below it. So in a lower window the small Lodestone ends just below Play, then
  it gets smaller, and when it would be too small, such as in a window that is zoomed in far, it is left out. The
  buttons do its work then, and the Play button has an example of its own.
- **No setting for the wall.** With a god, its three walls (smooth, stone, rough) are the first backgrounds. Without one,
  "Plain" is there instead. So one click says what is behind everything, and nothing needs to explain what goes first.
  Each says whose wall it is; those of Kreath Takla have a sentence of their own instead.
- The part that was open last opens again, like the page itself, until Lodestone is closed.
- Nothing moves when you go from one part to another, also in the smallest window.

What is saved stays the same, so nobody loses a choice.

## Approaches not taken

- **Ready-made looks** with the details behind a button: quick, but it hides what most people come for.
- **One long page** with everything below each other: simple, but the example scrolls away from what you choose.

## How

`src/ui/makeover.rs` has the page. The small Lodestone is painted with the same functions as the real one (the wall, the
cloth, the stone, Play), so it can't look different from it.

## Tests

- A click on each part of the small Lodestone opens its choices, in both themes.
- Every part has the same width and place, in both themes and in the smallest window.
- A whole banner or background fits in every window, from the lowest one, and the page itself never scrolls.
- Nothing is cut off. Pictures of every part: `pictures_of_the_makeover`.
