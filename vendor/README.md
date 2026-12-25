# AccessKit on zbus 6

Screen readers on Linux reach Lodestone's window through AccessKit. The version on
crates.io still uses zbus 5, and with it three crates that nobody maintains any more
(`zvariant`, `zvariant_derive` and `zbus_names`: RUSTSEC-2026-0370, 0371 and 0372).
Until AccessKit moves on ([#881](https://github.com/AccessKit/accesskit/issues/881)),
these copies stand in for it. Only Linux uses them.

| Folder | What it is |
|---|---|
| `accesskit_unix` | 0.24.2. zbus 6 runs its own connections, so `executor.rs` and the Tokio variant are gone |
| `accesskit_atspi_common` | 0.21.2, with the types of zbus 6 |
| `atspi` | the types and connections of atspi 0.29 that the other two use |

To remove them: once `accesskit_unix` needs zbus 6 itself, delete this folder and
`[workspace]` and `[patch.crates-io]` at the end of `Cargo.toml`. Until then, compare a
new version of AccessKit with these copies before updating to it: cargo doesn't use
the copies for a version that they don't match, and says so in a warning.

Licence: MIT or Apache-2.0, as in each folder.
