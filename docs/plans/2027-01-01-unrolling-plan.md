# Unrolling the banner

Part 3 of the [design](2027-01-01-god-banners-design.md): the cloth comes down with a download, and when you choose
another god.

**Kept in mind everywhere**: nothing in the Play panel moves, starting a game never waits for the cloth, the text stays
easy to read, and nothing is painted again while nothing moves.

1. **The movement** (`src/ui/banner.rs`): `Unrolling { shown, speed }`, from 0 (rolled up) to 1 (hangs). A spring without
   bounce follows the download, or 1 when there is none. Time and percentage in, position out.
   - Tests: never ahead of the download or back, the same place at 30 and 144 frames a second, down in about a second
2. **The roll**, in the same file: it lies in front of the cloth, gets thinner, and shows the part of the cloth that is
   about to be laid down. So its front turns down by itself, exactly as far as it comes down.
3. **The download** (`src/ui/app.rs`): `progress` becomes `Download { part, began, latest }`.
   - It first rolls up, in about half a second, and then comes down with the download. Also when that is done by then:
     on a fast connection RuneLite takes a second, and otherwise nobody there would ever see it.
   - 5 seconds without data: Play says "Waiting for data…", with and without a banner. Not when everything is there and
     only has to be unpacked.
   - It follows every download that a start needs and that Lodestone does itself, also Java for HDOS. Not an update
     that is asked for in Settings.
   - It goes on when another game's tab is opened: one banner, one download.
4. **Painting** (`src/ui/gods.rs`, `play_panel.rs`): cloth and symbol end at the roll; below it is the panel itself.
   - Tests in the window: a long download, a short one, one that fails, choosing another god, less
     movement, Quick launch, and rest when it stands still
5. Pictures to look at, changelog, smoke test.
