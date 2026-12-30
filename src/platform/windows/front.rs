//! Brings a running game to the front, like a click on it in the taskbar.

use std::os::windows::io::{AsRawHandle, OwnedHandle};
use std::ptr::null_mut;

use windows_sys::Win32::Foundation::{HWND, LPARAM};
use windows_sys::Win32::System::JobObjects::{
    JobObjectBasicProcessIdList, QueryInformationJobObject,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GW_OWNER, GetWindow, GetWindowTextLengthW, GetWindowThreadProcessId, IsIconic,
    IsWindowVisible, SW_RESTORE, SetForegroundWindow, ShowWindow,
};
use windows_sys::core::BOOL;

use super::Family;

/// Whether the game has a window by now.
pub fn show(family: &Family) -> bool {
    let mut search = Search {
        programs: family.0.as_ref().map(programs).unwrap_or_default(),
        found: null_mut(),
    };
    // SAFETY: `search` outlives the call, which only passes it to `look`.
    unsafe { EnumWindows(Some(look), (&raw mut search) as LPARAM) };
    if search.found.is_null() {
        return false;
    }
    // SAFETY: plain calls; a window that is gone by now makes them fail.
    unsafe {
        if IsIconic(search.found) != 0 {
            ShowWindow(search.found, SW_RESTORE);
        }
        SetForegroundWindow(search.found);
    }
    true
}

struct Search {
    programs: Vec<u32>,
    found: HWND,
}

/// Is called for every window, the topmost first, until it returns 0.
unsafe extern "system" fn look(window: HWND, search: LPARAM) -> BOOL {
    // SAFETY: `show` passes its own `Search`, and nothing else uses it now.
    let search = unsafe { &mut *(search as *mut Search) };
    let mut program = 0;
    // SAFETY: plain calls with the window that Windows gave.
    let is_main = unsafe {
        GetWindowThreadProcessId(window, &mut program);
        IsWindowVisible(window) != 0
            && GetWindow(window, GW_OWNER).is_null()
            && GetWindowTextLengthW(window) > 0
    };
    if !is_main || !search.programs.contains(&program) {
        return 1;
    }
    search.found = window;
    0
}

/// `JOBOBJECT_BASIC_PROCESS_ID_LIST`, with room for more than one.
#[repr(C)]
struct List {
    assigned: u32,
    count: u32,
    ids: [usize; 256],
}

fn programs(job: &OwnedHandle) -> Vec<u32> {
    let mut list = List {
        assigned: 0,
        count: 0,
        ids: [0; 256],
    };
    // SAFETY: `list` has the size that is passed and outlives the call.
    unsafe {
        QueryInformationJobObject(
            job.as_raw_handle(),
            JobObjectBasicProcessIdList,
            (&raw mut list).cast(),
            size_of::<List>() as u32,
            null_mut(),
        )
    };
    let count = (list.count as usize).min(list.ids.len());
    list.ids[..count].iter().map(|id| *id as u32).collect()
}

#[cfg(test)]
mod tests {
    use std::process::Command;

    use super::*;

    #[test]
    fn finds_the_programs_of_a_game_and_that_it_has_no_window() {
        let mut command = Command::new("ping");
        command.args(["-n", "30", "127.0.0.1"]);
        super::super::detach(&mut command);
        let mut child = command.spawn().unwrap();
        let family = Family::of(&child);
        let found = programs(family.0.as_ref().unwrap());
        let shown = show(&family);
        child.kill().unwrap();
        child.wait().unwrap();
        assert!(found.contains(&child.id()), "{found:?}");
        assert!(!shown);
    }
}
