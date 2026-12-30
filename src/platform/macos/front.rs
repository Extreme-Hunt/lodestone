//! Brings a running game to the front, like a click on its icon in the Dock.

use std::ffi::{c_int, c_void};

use objc2::rc::Retained;
use objc2::{ClassType, MainThreadMarker, msg_send};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationOptions, NSApplicationActivationPolicy,
    NSRunningApplication,
};
use objc2_foundation::{NSAppleEventDescriptor, NSAppleEventSendOptions};

use super::Family;

/// Whether the game has an app with a window by now. Only macOS's main thread
/// may ask this.
pub fn show(family: &Family) -> bool {
    let Some(main) = MainThreadMarker::new() else {
        return false;
    };
    let apps = family.group().map(members).unwrap_or_default();
    // A launcher that stays, such as RuneScape's, was started before its game.
    let app = apps.into_iter().find_map(|pid| {
        let app = NSRunningApplication::runningApplicationWithProcessIdentifier(pid)?;
        // Those with an icon in the Dock.
        let is_regular = app.activationPolicy() == NSApplicationActivationPolicy::Regular;
        is_regular.then_some((pid, app))
    });
    let Some((pid, app)) = app else {
        return false;
    };
    // The active app hands over, else macOS may ignore it.
    NSApplication::sharedApplication(main).yieldActivationToApplication(&app);
    let ours = NSRunningApplication::currentApplication();
    app.activateFromApplication_options(&ours, NSApplicationActivationOptions::ActivateAllWindows);
    reopen(pid);
    true
}

/// What the Dock sends too: it brings back a minimised window.
fn reopen(pid: i32) {
    const CORE_EVENT: u32 = u32::from_be_bytes(*b"aevt");
    const REOPEN: u32 = u32::from_be_bytes(*b"rapp");
    let target = NSAppleEventDescriptor::descriptorWithProcessIdentifier(pid);
    // SAFETY: the types are those of the method in Apple's header.
    let event: Retained<NSAppleEventDescriptor> = unsafe {
        msg_send![
            NSAppleEventDescriptor::class(),
            appleEventWithEventClass: CORE_EVENT,
            eventID: REOPEN,
            targetDescriptor: &*target,
            returnID: -1i16,
            transactionID: 0i32,
        ]
    };
    let options = NSAppleEventSendOptions::NoReply | NSAppleEventSendOptions::NeverInteract;
    if let Err(e) = event.sendEventWithOptions_timeout_error(options, 1.0) {
        crate::log::note("reopening a game", &e);
    }
}

/// `proc_bsdinfo` in <sys/proc_info.h>.
#[repr(C)]
#[derive(Default)]
struct Info {
    flags: u32,
    status: u32,
    others: [u32; 28],
    started_seconds: u64,
    started_micros: u64,
}

const PROC_PIDTBSDINFO: c_int = 3;

unsafe extern "C" {
    fn proc_listpgrppids(group: c_int, buffer: *mut c_void, size: c_int) -> c_int;
    fn proc_pidinfo(pid: c_int, flavor: c_int, arg: u64, buffer: *mut c_void, size: c_int)
    -> c_int;
}

/// The programs of a process group, the last started one first.
fn members(group: i32) -> Vec<i32> {
    // A game has a handful.
    let mut pids: [c_int; 256] = [0; 256];
    // SAFETY: the buffer is as large as the size says.
    let count =
        unsafe { proc_listpgrppids(group, pids.as_mut_ptr().cast(), size_of_val(&pids) as c_int) };
    let count = usize::try_from(count).unwrap_or(0).min(pids.len());
    let mut found: Vec<_> = pids[..count]
        .iter()
        .filter_map(|pid| Some((started(*pid)?, *pid)))
        .collect();
    found.sort_unstable_by(|a, b| b.cmp(a));
    found.into_iter().map(|(_, pid)| pid).collect()
}

/// When it started. Together with its number this is one program for sure:
/// macOS uses the numbers again.
pub fn started(pid: c_int) -> Option<(u64, u64)> {
    info(pid).map(|info| (info.started_seconds, info.started_micros))
}

/// Whether it is held, by `SIGSTOP`.
pub fn is_stopped(pid: c_int) -> bool {
    const SSTOP: u32 = 4;
    info(pid).is_some_and(|info| info.status == SSTOP)
}

fn info(pid: c_int) -> Option<Info> {
    let mut info = Info::default();
    let size = size_of::<Info>() as c_int;
    // SAFETY: the buffer is as large as the size says.
    let filled = unsafe { proc_pidinfo(pid, PROC_PIDTBSDINFO, 0, (&raw mut info).cast(), size) };
    (filled == size).then_some(info)
}

#[cfg(test)]
mod tests {
    use std::os::unix::process::CommandExt;
    use std::process::Command;

    use super::*;

    #[test]
    fn the_last_started_program_of_a_game_comes_first() {
        let mut first = Command::new("/bin/sleep")
            .arg("30")
            .process_group(0)
            .spawn()
            .unwrap();
        let group = first.id() as i32;
        std::thread::sleep(std::time::Duration::from_millis(20));
        let mut second = Command::new("/bin/sleep")
            .arg("30")
            .process_group(group)
            .spawn()
            .unwrap();
        let found = members(group);
        for child in [&mut first, &mut second] {
            child.kill().unwrap();
            child.wait().unwrap();
        }
        assert_eq!(found, [second.id() as i32, group]);
        assert!(members(group).is_empty());
    }

    #[test]
    fn a_game_without_a_window_is_not_shown() {
        let mut child = Command::new("/bin/sleep")
            .arg("30")
            .process_group(0)
            .spawn()
            .unwrap();
        let shown = show(&Family::of(&child));
        child.kill().unwrap();
        child.wait().unwrap();
        assert!(!shown);
    }
}
