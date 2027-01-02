//! Why a program was refused. The checks themselves are per system, in
//! `platform`, or next to the download they belong to, in `clients`.

use std::path::PathBuf;

#[derive(Debug, thiserror::Error)]
pub enum VerifyError {
    #[error("{app} failed code-signature verification: {detail}")]
    BadSignature { app: PathBuf, detail: String },
    #[error(
        "RuneLite's config.json has a Java option that Lodestone doesn't allow, {arg} — update Lodestone, or remove the option there"
    )]
    ForbiddenVmArg { arg: String },
    #[error(
        "RuneLite's launch options contain an unsafe entry, {key} — change it with Configure RuneLite, in Settings under Old School"
    )]
    UnsafeLauncherSetting { key: String },
    #[error(
        "this RuneLite.app has an unsafe launch option of its own, {key} — open that app’s folder with Show Package Contents, and remove settings.json in Contents/Resources"
    )]
    UnsafeAppSetting { key: String },
    #[error(
        "this RuneLite.app has launch options of its own, so those here don’t count — open that app’s folder with Show Package Contents, remove settings.json in Contents/Resources, and choose them here again"
    )]
    OwnSettings,
    #[error("RuneLite's config could not be read: {0}")]
    ConfigUnreadable(String),
}
