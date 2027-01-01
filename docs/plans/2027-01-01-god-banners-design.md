# God banners, and a Play button that wears

Date: 1 January 2027. Status: approved. Tried out first in two clickable mock-ups.

## Why

Lodestone looks the same for everybody. Who follows a god can show it, like a skin that you put on yourself. Nobody who
doesn't choose one sees a difference, except for the new look of Play and a larger stone below the top bar.

The settings below are now together on one page, and Wall is gone as a setting of its own: see
[Makeover Mage](2027-01-01-makeover-mage-design.md).

## 1. God banners

**Settings gets a page "God banner"**, below General. A row of hanging banners: "None" first, then the 38 designs of the
[runescape-banners](https://github.com/Extreme-Hunt/runescape-banners) project. None is the default. Below it, **Colours**:

- **Subtle** (default): the Play panel becomes the god's cloth, with the symbol on it. The wall behind everything, the
  chosen client and the ornament under the top bar get the god's colours too. The rest stays as the theme has it.
- **Full**: bars, frames, titles and Play follow the god as well.

Next to it, **Wall**: what the wall behind everything is made of. **Smooth**, **Stone** (default) or **Rough**, the three
walls of runescape-banners.

Colours and Wall can't be clicked while the god is None.

Every banner has the name of its design, except two: Entity is **Kreath Takla** in Lodestone and Void is **Breach**. The
row is sorted by the names that it shows.

- It works in both themes. The cloth and the symbol are the same smooth pictures in Old School; letters and edges stay
  those of the theme.
- Quick launch has no Play panel, so it gets the wall, the ornament and the colours, but no cloth.
- A background that the user chose goes before the god's wall. Without one the god's wall is there: in the settings
  "Plain" is then called "None, your god's wall". While a background is chosen, Wall can't be clicked and says why.
- The running games are on top of the symbol, on a dark backdrop. So the symbol stays where it is when a game starts.
- Without room for the whole symbol, in a low window, it is left out rather than squeezed. Nothing in the panel moves:
  every button stays where it is today.
- Text on cloth has to stay readable for every god: at least 4.5 to 1.

Not included: a banner for each character, and a theme or god that follows the open game.

### Unrolling

- While RuneLite (or Java, for HDOS) downloads, the cloth comes down with it, from a roll that gets thinner. It follows
  the real percentage calmly: never ahead of it and never back.
- The roll lies in front of the cloth, so its front turns down while it comes down, exactly as far as the cloth it lays
  down: a thinner roll turns faster. Rolling up is the same the other way round.
- After 5 seconds without data, Play says "Waiting for data…". After 30 seconds Lodestone stops, as it does now, and
  the banner hangs again, with the message that exists today.
- Choosing another god drops its banner in about a second.
- Every download starts with a banner that rolls up. A short one is done by then, and the banner drops at once.
- Not for a normal start, or what clients download in their own window (HDOS,
  RuneScape). Starting a game never waits for the cloth.
- With less movement set on the computer, the banner only hangs.

## 2. The Play button

General gets **Play button**: New, Lightly used, Worn, Old, or **Wears with use** (default). An example of the
button is above the choices, because the settings cover the real one.

- New has no cracks at all. The other three get duller, with more rubbed edges and two, three and four thin cracks. Away
  from "Play" and only faint behind a longer text, and in a darker shade of the button's own colour. The cracks of today go.
- With "Wears with use" two more choices appear:
  - **How fast it wears**: Slowly, Normally (default) or Quickly: old after 300, 100 or 30 clicks.
  - **New again**: Every week (on Monday), Every month (default, on the first day), or Never. In the time zone of the
    computer.
- A click counts when it starts a game, on Home and in Quick launch. One count for all characters and games. Clicks
  don't count while a fixed look is chosen.
- It wears smoothly: a crack grows a little with each click, and every change (a click, another choice, a new week)
  takes one to two seconds. With less movement set, it changes at once.
- A new week or month counts when Lodestone starts and while it stays open.
- In the Old School theme Play is flat and never wears. One line then says so instead of the choices.

## How

- **Pictures** in `assets/gods`: one grey cloth, three grey walls and 38 symbols, together 1.3 MB. The grey ones are
  coloured while painting, so there is no picture per god. Only the symbol in use is unpacked, and the whole row only
  while its page is open.
- **`gods.rs`** (new): the list of gods with their three colours (symbol, cloth, wall) and their symbols.
  **`ui/gods.rs`** (new) paints them.
- **`ui/theme.rs`**: `now()` returns a palette that belongs to the theme, the god and the style together. Computed when
  one of them changes, not on every frame. Everything that already asks `theme::now()` follows by itself; the fixed
  colours in `surface.rs` for bars, buttons and Play move into the palette.
- **`ui/banner.rs`** (new): the roll and the movement of the cloth. The movement is a small piece without a window: time
  and percentage in, position out. So its tests need no clock and give the same answer at any frame rate.
- **`ui/wear.rs`** (new): from a wear between 0 and 1 to shapes, always the same ones. The four looks are 0, 1/3, 2/3
  and 1, so there is one drawing and not four.
- **`preferences.rs`**: `god`, `god_style`, `god_wall`, `play_button`, `wear_speed`, `renewal`, `clicks` and `worn_since`. A god or
  choice that this version doesn't know counts as the default and doesn't damage the rest of the file.
- **Less movement**: egui doesn't tell, so each system is asked once, when Lodestone starts: `NSWorkspace` on macOS,
  `SystemParametersInfo` on Windows and the desktop's settings portal on Linux. No answer means movement.
- **No data** for 5 seconds is seen in the window: no new `Event::Progress` during a download.

## When something goes wrong

- A symbol that can't be read: the cloth hangs without it, and the log says so.
- The clock goes back: the count stays. Only a later week or month makes the button new. Choosing another moment for
  that counts from today, so looking at the choices never wipes the count.
- The count can't be saved: as with every other choice, the log says so and the button keeps wearing until Lodestone
  closes.

## Checked by tests

- The cloth never runs ahead of the download or back, also when it jumps, hangs or fails, at 30 and at 144 frames a
  second.
- No crack touches the text, and a little more wear never changes the picture by more than a little.
- Renewal around Monday, the first of the month, New Year, a clock that goes back, and after weeks without Lodestone.
- Contrast for all 38 gods in both styles and both themes.
- With None, the window is the same as before, apart from Play and the larger stone below the top bar.
- By hand, on macOS, Windows and Linux: how the movement feels, and what it costs while nothing moves (nothing).

## Other ways

- **38 finished banners as pictures**: no colouring in the code, but at least ten times as large, and the cloth can't
  stretch with the window.
- **The banners as a download**: a smaller Lodestone, but another thing that can fail, for little more than a megabyte.
- **A theme for each god**: the banner is something on top of both themes. As themes it would be 76 of them.

## Credits

The README gets a line under "Made by others": the god symbols are Jagex's artwork, or drawn after it, and the licence of
Lodestone doesn't cover them. The sentence about artwork that is never shipped then only covers the news pictures and
the official backgrounds, as it says now. The cloth and the wall come from the runescape-banners project.

## Order of building

1. Play button: the four looks, then the wear and its settings.
2. Gods: pictures, the page in Settings, colours Subtle, then Full.
3. Unrolling.

Each part works on its own and can be tried before the next.
