# Graphics: a check, which card games use, and a fix for RuneScape

Asked for on 1 January 2027. Second of five groups of ideas. The pictures of it were approved on the same day.

## Why

On a laptop with two graphics cards a game can land on the slow one, and nothing says so. In the Flatpak, games have no
graphics card at all when one package is missing. And on Linux, RuneScape can be very slow with an NVIDIA card on Wayland.

## What you get

Settings has a new page, **Graphics**, on Windows and Linux. macOS has no way to choose a card for a program, and Macs with
Apple's own chips have only one. So there the page is not shown.

- **Graphics check**: the cards that were found; in the Flatpak whether NVIDIA's driver for it is there, with the command to
  get it; and on which card RuneLite ran the last time. **Check again** looks once more.
- **Graphics card for games**, only with a fast and an economical card: let the system choose (as it is now), or one of both.
- **Use the fix for NVIDIA on Wayland** for RuneScape, only there. Off by default.

Nothing changes until the user chooses something.

## How

- The cards come from `wgpu`, which already draws the window. It is asked in the background, when the page opens.
- What is saved is the kind, fast or economical, not the name: a name changes with a driver, and a card can be replaced.
- **Linux**: `switcheroo-control`, which GNOME and KDE also use, says which variables put a program on a card. Only the
  names that are known are taken over. Without that service there is no choice. What the user wrote in a launch command wins.
- **Windows**: its own list of programs and cards, which Settings, Display, Graphics also shows. Lodestone keeps in
  `graphics.json` what it wrote there, and only changes or removes that. A choice that the user made in Windows stays.
- **The fix** is Jagex's own advice: `MESA_LOADER_DRIVER_OVERRIDE=zink GALLIUM_DRIVER=zink`. The choice of a card doesn't
  count for RuneScape while it is on, because both set the driver.
- **On which card a game ran**: RuneLite's log says so when its GPU plugin is on. No other client tells, so the page says
  nothing about those.

## Sharp text in RuneLite on Windows: already there

Planned as a setting, on by default. It turns out that there is nothing to set. The blur belongs to `RuneLite.exe`, which
doesn't tell Windows that it can scale itself, so Windows enlarges its picture. Lodestone never starts that program: it runs
RuneLite's jar with its own Java, and RuneLite's launcher starts the game with that same Java. `java.exe` of Temurin 17 says
`PerMonitorV2` in its manifest (looked up in 17.0.21.1), so text is drawn at the real size. A setting could only make it
blurry. Who wants another size sets the scale in **Configure RuneLite**.

## Not sure yet, in the smoke test

- Whether Windows uses its list for these games: it is meant for DirectX, and they use OpenGL. Players of other Java games
  say that it works.
- The fix on a real computer with NVIDIA and Wayland.

## Order

1. The cards, from `wgpu` to a list with names
2. Linux and Windows: the choice, and the fix
3. The page
4. README, CHANGELOG, smoke test, review
