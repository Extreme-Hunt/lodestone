# To do

1. **Dock icons (macOS)**: [design](plans/2026-12-30-1-dock-icons-design.md), [plan](plans/2026-12-30-1-dock-icons-plan.md)
   - [x] Design approved
   - [x] Trial with real logins (Task 0)
   - [x] Plan approved: built in one session, one review at the end
   - [x] Tasks 1 to 7, tried with two logged-in characters in all three clients on 31 December 2026
   - Not tried: an Intel Mac, and bringing a game to the front on Windows
   - Known and left, all on a Mac: a RuneScape that crashes right after its start isn't replaced by the one that is held;
     removing an account while its RuneScape is still downloading removes the folder under it; who moved RuneScape's
     cache to another folder gets it in `~/Jagex` again
2. **One RuneLite folder**: [design](plans/2026-12-30-2-runelite-settings-design.md)
   - [x] Built
   - [x] Tried with two accounts on macOS. Not on Windows and Linux yet (smoke test 8 to 8c)
3. **HDOS**: [design](plans/2026-12-30-3-hdos-design.md), [plan](plans/2026-12-31-1-hdos-plan.md)
   - [x] Tasks 1 to 5
   - [x] Review
   - [x] Task 6: tried with two logged-in characters on macOS. Not on Windows and Linux yet (P40 to P45)
   - Known and left: Settings doesn't show the version of HDOS's launcher, which is always the same one
4. **Asked for in between**, 30 December 2026
   - [x] Click a running game to bring it to the front: [plan](plans/2026-12-30-4-running-games-to-the-front.md)
   - [x] A settings page for the simple view: which buttons in which order, Dragonwilds, and whose maintenance notices
   - [x] No cut-off text in the settings
5. **One saved login for all accounts (macOS)**
   - [x] Built, and tried with two accounts and a new build
6. **Characters in Settings**
   - [x] Hide characters, and move accounts and characters there instead of in the views
7. **Full review**: compared with [what is good enough](quality.md)
   - [x] Round 1: five reviewers, about 35 points, all fixed
   - [x] Round 2: three reviewers, 4 important and 14 smaller points, all fixed. One was a mistake in a fix of round 1
   - [x] Round 3: three reviewers, nothing critical, 1 important and 7 smaller points, all fixed
   - [x] Round 4: two reviewers, nothing critical or important, 2 small points about password stores on Linux, both fixed
   - [x] Round 5, after the themes: three reviewers, nothing critical or important, 13 small points, all fixed
   - [x] Round 6, after the Flatpak: seven reviewers. In the Flatpak 3 important points; in the rest 1 important point
     (removing an account while KeePassXC is closed) and about 20 small ones. All fixed, except the three below
   - [x] Round 7: three reviewers, nothing critical. 2 important points, both about the checks before a release: GitHub
     could refuse a download, and one test could fail by chance. 8 small ones. All fixed
   - [x] Round 8: one reviewer, nothing in the program. 1 small point in a test that could leave programs behind, fixed
   - Known and left: in a Flatpak, switching "start by itself" can hold the window for 3 seconds,
     and RuneScape's unpacked files stay in memory until Lodestone and all its games are closed, when Lodestone was
     closed and opened again while RuneScape ran
   - Known and left: a login in a second KeePassXC database that is locked counts as missing, because KeePassXC doesn't
     tell. So removing the account leaves it there, and after signing in again the older one may be used once both are
     open. Asking to unlock every keyring would get in the way with GNOME Keyring and KDE Wallet
8. **Two themes**: [design](plans/2026-12-31-2-two-themes-design.md)
   - [x] Design approved from pictures
   - [x] Backgrounds: plain by default
   - [x] Choices as buttons
   - [x] Themes, and the choice in Settings
   - [x] Pictures checked in both themes and in the smallest window
   - [x] Review: one reviewer, 1 important and 4 small points, all fixed
   - [x] Tried on a Mac. Not on Windows and Linux yet (smoke test P47 to P49)
9. **A Flatpak with every release**: [design](plans/2026-12-31-3-flatpak-design.md)
   - [x] Recipe, build and test
   - [x] Review: together with round 6
   - [ ] Tried by hand on Linux, with real accounts (smoke test P50 to P55)
   - Later, if wanted: Flathub, which needs an account there, builds from source, and then updates Lodestone too
10. **God banners, and a Play button that wears**: [design](plans/2027-01-01-god-banners-design.md)
   - [x] Tried out in two clickable mock-ups
   - [x] Design approved
   - [x] [Plan](plans/2027-01-01-play-button-plan.md) for the Play button
   - [x] Play button: four looks, and wear with its settings
   - [x] Play button: one reviewer, nothing important, 5 small points. Known and left: a click on Dragonwilds counts also
     when Steam then doesn't open
   - [x] Play button: second round, three reviewers, against the list of concerns. A start that fails no longer counts
   - [ ] Play button: tried by hand (smoke test P56 and P57)
   - [x] [Plan](plans/2027-01-01-gods-plan.md) for the gods
   - [x] Gods: pictures, page in Settings, colours Subtle and Full, three walls
   - [ ] Gods: tried by hand (smoke test P58 and P59)
   - [x] [Plan](plans/2027-01-01-unrolling-plan.md) for the unrolling
   - [x] Unrolling: with a download and when another god is chosen
   - [x] Unrolling: one reviewer, 2 medium and 3 small points, all fixed
   - [ ] Unrolling: tried by hand (smoke test P60 and P61)
   - [ ] Review, and tried on macOS, Windows and Linux
11. **Makeover Mage**: [design](plans/2027-01-01-makeover-mage-design.md)
   - [x] Chosen from three clickable ideas
   - [x] One page, with a small Lodestone to click on
   - [x] Review: one reviewer, 1 important and 4 small points, all fixed
   - [x] Second round, three reviewers, against the list of concerns: 9 small points, all fixed
   - [x] Third round: one reviewer, 2 small points, both fixed
   - [ ] Tried by hand (smoke test P56 and P58)
12. **Running games**: [design](plans/2027-01-01-running-games-design.md)
   - [x] Pictures looked at
   - [x] Design approved
   - [x] [Plan](plans/2027-01-01-running-games-plan.md)
   - [x] The log, Stop, the message, What happened and the folders
   - [x] README, CHANGELOG and smoke test
   - [x] Repeated window tests on Windows: exit code 2173 in 1 of 15 runs with the debug layer, 0 of 19 without
   - [x] Review: one reviewer, 4 important and 11 small points; all fixed but one (see the design)
   - [x] Second round, three reviewers, against the list of concerns: 5 important and 13 small points, all fixed
   - [x] Third round, two reviewers: 3 important and 7 small points, all fixed
   - [x] Fourth round, two reviewers: nothing important, 7 small points, all fixed
   - [x] Fifth round, one reviewer: nothing important, 4 small points, all fixed; the tests take 22 seconds instead of 106
   - [ ] Tried by hand
13. **Graphics**: [design](plans/2027-01-01-graphics-design.md)
   - [x] Pictures looked at, and approved
   - [x] The cards, the choice on Windows and Linux, the fix for RuneScape, and the page
   - [x] Sharp text in RuneLite on Windows: already there, so no setting (see the design)
   - [x] README, CHANGELOG and smoke test
   - [x] Review: one reviewer, 3 important and 11 small points, all fixed
   - [ ] Second round
   - [ ] Tried by hand (smoke test P69 to P73)
14. **Groups**: [design](plans/2027-01-01-groups-design.md)
   - [x] Pictures looked at, and approved
   - [x] The group, its line in Quick launch, and the window for it
   - [x] README, CHANGELOG and smoke test
   - [x] Review: one reviewer, 4 important and 9 small points, all fixed
   - [x] Second round: nothing important, 4 small points fixed
   - [ ] Tried by hand (smoke test P74)
15. **Shortcuts and menus**: [design](plans/2027-01-01-shortcuts-design.md)
   - [x] Pictures looked at, and approved
   - [x] Shortcuts on Windows, macOS and Linux, and the menus in the tray and the Dock
   - [x] README, CHANGELOG and smoke test
   - [x] Review: one reviewer, 2 important and 16 small points, all fixed but one that only the user's own programs could cause
   - [x] Second round: 1 important and 7 small points, all fixed
   - [x] Third check, one reviewer: nothing important, 6 small points fixed; an error stays until it is closed, on purpose
   - [ ] Tried by hand (smoke test P75 to P77, D13 and D14)
16. **Updates ahead of time**: [design](plans/2027-01-02-updates-ahead-design.md)
   - [x] Pictures looked at, and approved
   - [x] The worker, the switch, the list and the line below Play
   - [x] README, CHANGELOG and smoke test
   - [x] Review: one reviewer, 4 important and 9 small points, all fixed
   - [x] Second round: nothing important, 5 small points and 3 details, all fixed
   - [ ] Tried by hand (smoke test P78 to P80)
17. **RuneScape: the plugin test world and its files**: [design](plans/2027-01-02-runescape-extras-design.md)
   - [x] Pictures looked at, and approved
   - [x] The world, and clearing the files
   - [x] README, CHANGELOG and smoke test
   - [x] Review: one reviewer, 2 important and 6 small points, all fixed
   - [x] Second round: nothing important, 4 small points and 5 details, all but one fixed
   - [ ] Tried by hand (smoke test P81 and P82)
18. **50 more banners**: [design](plans/2027-01-02-more-banners-design.md)
   - [x] The pictures, their colours and the four groups in the list
   - [x] README and its picture, CHANGELOG and smoke test
   - [x] Review: one reviewer, nothing important, 2 minor points fixed
   - [ ] Tried by hand (smoke test P58)
19. **Steam and controllers**: [design](plans/2027-01-02-steam-and-controller-design.md)
   - [x] Pictures looked at, and approved
   - [x] Adding to Steam
   - [x] The controller, and the bar in Quick launch
   - [x] Packages, README, CHANGELOG and smoke test
   - [x] Review: one reviewer, 5 important and 7 small points, all fixed
   - [x] Second round: 3 important points about the controller, all fixed
   - [x] Third check of those fixes: 1 important and 5 small points; all but one fixed (a frame longer than a tenth of a second)
   - [ ] Tried by hand (smoke test P83 to P86)
20. **README: shorter, in a new order, with six pictures**
   - [x] Text, `docs/files.md`, `docs/settings.md` and the pictures
   - [x] Approved
21. **Full review of 0.6.0**: [what was found](plans/2027-01-02-full-review-plan.md)
   - [x] Round 1: seven reviewers, about 30 points, all fixed
   - [x] Round 2: seven reviewers, 4 important and about 9 small points, all fixed
   - [x] Round 3: seven reviewers, nothing critical, 1 important point (Configure RuneLite did nothing on a Mac) and
     2 small ones, all fixed
   - [x] Round 4: seven reviewers, nothing critical or important, 5 small points, 4 of them in or next to the newest
     fixes, all fixed
   - [x] Round 5: seven reviewers, nothing critical or important, 3 small points about the newest fixes, all fixed
   - [x] Round 6: seven reviewers, nothing critical or important, 4 small points, 3 of them about AppImages that unpack
     themselves, all fixed
   - [x] Round 7: seven reviewers, nothing critical or important, 3 small points (starting by itself from an AppImage
     that unpacks itself, the launch mode FORK, an error code when such an AppImage closes) and a detail, all fixed
   - [x] Round 8: seven reviewers, nothing critical or important, 3 small points (an own RuneLite client with FORK,
     signing in from an AppImage unpacked by hand, the down key on a button of Quick launch) and a detail, all fixed
   - [x] Round 9: seven reviewers, nothing critical or important, 4 small points (a link to an unpacked AppImage, icons of
     its shortcuts, "Newest version" after a look that failed, where RuneScape's data is on Windows), all fixed
   - [x] Round 10: seven reviewers, nothing critical, 2 important points (two RuneLites that get their files at once,
     shortcuts on a Mac without Rosetta) and 4 small ones, all fixed
   - [x] Round 11: seven reviewers. Four of them found the same important point, in the fix of round 10: after a download
     the second RuneLite didn't wait. And two small ones for the maker: a tool for pictures, and GitHub's machines with
     Ubuntu 22.04, which go in April 2027. All fixed; the release itself still has to move before 23 March 2027
   - [x] Round 12: seven reviewers, nothing critical or important, 2 small points (on a slow connection the second
     RuneLite still didn't wait long enough, and an update that closed Lodestone while a file was chosen), both fixed
   - [x] Round 13: seven reviewers, nothing critical or important, 5 small points: four things that an update didn't wait
     for (a shortcut that is being made, RuneScape's files that are being cleared, a launch command that is being
     written, and bad news that nobody has read yet) and a message that was gone when the window came back. And for the
     maker: two tests on a Mac failed by chance when many ran at once. As a precaution, not reproduced: on Windows a
     signature that counts as expired is checked once more online
   - [x] Round 14: seven reviewers, nothing critical or important, 5 small points: an update didn't wait for a game that
     is downloaded or a background that is loading, and wiped an error when it failed; a RuneLite from before Lodestone
     opened again wasn't waited for; and the warning that a removed login may still work went away by itself. All fixed
   - Known and left: a maintenance notice that gives two times, one before and one after midnight, counts from the
     first one, so its light can stop too early
   - Known and left, from the AppImage's own way of unpacking: two shortcuts that are clicked within a second or so on a
     system where the AppImage unpacks itself can get in each other's way, so that one doesn't start. Clicking again works
   - [ ] Further rounds, until one finds nothing real
