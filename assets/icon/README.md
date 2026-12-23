# App icon

- `AppIcon.svg` is the master artwork for the Lodestone app icon: concept **G1 "Ore on rock"**, laid out on the macOS 1024 px icon grid (an 824 px tile with a 100 px margin and a soft shadow).
- `AppIcon.icns` is generated from it, and `packaging/macos/bundle.sh` copies it into `Lodestone.app/Contents/Resources/`. After changing the SVG, regenerate it with `scripts/make-icon.sh`, which needs [`resvg`](https://github.com/linebender/resvg) on `PATH` or `RESVG=/path/to/resvg`.
- `AppIcon.ico` is the same icon without its margin, built into the Windows program by `build.rs`.
- `AppIcon.png` is the window icon on every system, and the menu icon on Linux.
- `references/` holds the runner-up concepts kept for later: A4 faceted ore, E3 gold ore (detailed), G3 ore cluster and G5 inverted ore.

The concepts were designed for this project, with no third-party or game artwork.
