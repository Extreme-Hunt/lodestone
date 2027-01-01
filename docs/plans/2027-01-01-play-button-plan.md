# Building the Play button that wears

Part 1 of the [design](2027-01-01-god-banners-design.md). Each step starts with a test that fails.

**Kept in mind everywhere**: old after 300, 100 or 30 clicks; the looks are wear 0, 1/3, 2/3 and 1; Wears with use,
Normally and Every month are the defaults; nothing in the window moves; no picture files, only shapes.

1. **Rules** (`src/play_button.rs`): `PlayButton { look, speed, renewal, clicks, since }`, saved as one part of
   `Preferences`. `wear() -> f32`, `click(today)`, `renew(today) -> bool`. Days are counted from 1 January 1970 in the
   time zone of the computer, so a week and a month are plain arithmetic.
   - Tests: Monday, the first of the month, New Year, weeks without Lodestone, a clock that goes back or was far ahead,
     no count with a fixed look, unknown choices from a newer version
2. **The computer** (`src/platform`): `local_day() -> i64` and `wants_less_motion() -> bool` for each system. The second
   can take a while on Linux, so it is asked on a thread of its own.
3. **Shapes** (`src/ui/wear.rs`): cracks that grow, fine scratches, dull patches and a rubbed edge, from one wear. Soft
   edges of their own, because egui only smooths simple shapes.
   - Tests: nothing new has any shape; two, three and four cracks; no crack behind "Play"; a click changes little; the
     movement ends, never goes back, and is the same at 30 and 144 frames a second
4. **In the window**: `surface::play` uses them instead of the old cracks, and Play follows the wear calmly.
   Starting a game counts, on Home, in Quick launch, and Dragonwilds too.
   - Tests: a click counts once, a second click on a waiting game doesn't; a new week while the window is open
5. **Settings, General**: the choices. In the Old School theme one line says why there are none.
   - Tests: choices are saved and shown; nothing is cut off in the smallest window; the keyboard reaches them
6. **Checks**: pictures in both themes, all tests on the three systems, one reviewer, README and smoke test.
