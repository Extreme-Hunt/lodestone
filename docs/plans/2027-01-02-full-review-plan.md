# Full review of 0.6.0

Everything was read again after 0.6.0, by seven reviewers and by hand, and compared with [quality.md](../quality.md).
This is what was found, and what happens with it. Each fix has a test that failed first, where a test can show it.

## Found

| Where | What | Fix |
|---|---|---|
| Window | A second click could land on what had just come in its place, or on a row that had moved | `src/ui/stray.rs`, for the whole window |
| Window | The rest of a long notice only showed with a mouse | A click or Enter shows all of it |
| Choices | One wrong item in a list lost the whole list | Only the wrong item goes |
| Logs | Deleting a damaged settings file, as advised, removed all logs. A log could grow without end while a game ran | Kept without accounts; kept small every second |
| Login | Closing right after Jagex's answer could lose the new login | The worker is waited for until it is saved |
| Errors | Some didn't say what to do, and some causes weren't in `log.txt` | Texts and causes |
| Java | A replaced one went after an hour, also when a game used it | Two weeks |
| Mac | A disk image could stay open after an end halfway, and the next one opened on top of it | Closed first, and at the next start; quitting waits for an install |
| Mac | HDOS was refused for a character whose HDOS was open, after its icon or Java had changed | The copy is compared with what it was made as |
| Windows | A login that a virus scanner held for a moment was an error | Tried again for a second |
| Windows | An update was refused while another user had Lodestone open | The updater tells that its own has closed |
| Windows | A hanging minimised game could make the window hang | Not waited for |
| Linux | No updates when the home folder is a link | Compared without links |
| Linux | An AppImage that unpacks itself lost its files when it was opened twice | Moved to a folder of its own |
| HDOS | The file with the login could go before HDOS read it, after a launch command that returns at once | It stays while HDOS's launcher runs |
| Releases | Downloads of Windows and Linux clients weren't tried, a slow server could hang a test, one comparison never ran on Fedora | In `ci.yml`, `container.sh` |
| Releases | Rust's version could change in between, and no check for known security problems | `rust-toolchain.toml`, `cargo deny` |
| Licences | Those of Rust's library, MinGW and WiX were missing | On the page |
| Documents | Nothing about undoing a release; small mistakes | [developing.md](../developing.md#when-a-release-is-bad) |

## After that

The same review again, by others who don't know the first one, until a round finds no more real fault. The rounds are in
[todo.md](../todo.md).
