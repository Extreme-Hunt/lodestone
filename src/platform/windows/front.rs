//! Brings a running game to the front, like a click on it in the taskbar.

use std::os::windows::io::{AsRawHandle, OwnedHandle};
use std::ptr::null_mut;

use windows_sys::Win32::Foundation::{HWND, LPARAM};
use windows_sys::Win32::System::JobObjects::{
    JobObjectBasicProcessIdList, QueryInformationJobObject,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GW_OWNER, GetWindow, GetWindowTextLengthW, GetWindowThreadProcessId, IsIconic,
    IsWindowVisible, PostMessageW, SW_RESTORE, SetForegroundWindow, ShowWindowAsync, WM_CLOSE,
};
use windows_sys::core::BOOL;

use super::Family;

/// Whether the game has a window by now.
pub fn show(family: &Family) -> bool {
    let programs = family.job.as_ref().map(programs).unwrap_or_default();
    let Some(topmost) = windows(programs).into_iter().next() else {
        return false;
    };
    // SAFETY: plain calls; a window that is gone by now makes them fail.
    unsafe {
        if IsIconic(topmost) != 0 {
            // Doesn't wait for a game that hangs.
            ShowWindowAsync(topmost, SW_RESTORE);
        }
        SetForegroundWindow(topmost);
    }
    true
}

/// Like a click on their crosses. Returns whether there were any.
pub fn close_windows(programs: &[u32]) -> bool {
    let all = windows(programs.to_vec());
    for window in &all {
        // SAFETY: doesn't wait for the other program.
        unsafe { PostMessageW(*window, WM_CLOSE, 0, 0) };
    }
    !all.is_empty()
}

struct Search {
    programs: Vec<u32>,
    found: Vec<HWND>,
}

/// The main windows of these programs, the topmost first.
fn windows(programs: Vec<u32>) -> Vec<HWND> {
    let found = vec![];
    let mut search = Search { programs, found };
    // SAFETY: `search` outlives the call, which only passes it to `look`.
    unsafe { EnumWindows(Some(look), (&raw mut search) as LPARAM) };
    search.found
}

/// Is called for every window, the topmost first.
unsafe extern "system" fn look(window: HWND, search: LPARAM) -> BOOL {
    // SAFETY: `windows` passes its own `Search`, and nothing else uses it now.
    let search = unsafe { &mut *(search as *mut Search) };
    let mut program = 0;
    // SAFETY: plain calls with the window that Windows gave.
    let is_main = unsafe {
        GetWindowThreadProcessId(window, &mut program);
        IsWindowVisible(window) != 0
            && GetWindow(window, GW_OWNER).is_null()
            && GetWindowTextLengthW(window) > 0
    };
    if is_main && search.programs.contains(&program) {
        search.found.push(window);
    }
    1
}

/// `JOBOBJECT_BASIC_PROCESS_ID_LIST`, with room for more than one.
#[repr(C)]
struct List {
    assigned: u32,
    count: u32,
    ids: [usize; 256],
}

pub fn programs(job: &OwnedHandle) -> Vec<u32> {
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
        let (mut child, family) = Family::start(&mut command).unwrap();
        let found = programs(family.job.as_ref().unwrap());
        let shown = show(&family);
        child.kill().unwrap();
        child.wait().unwrap();
        assert!(found.contains(&child.id()), "{found:?}");
        assert!(!shown);
    }

    /// Also when the launcher is done before Lodestone can look.
    #[test]
    fn what_a_quick_launcher_starts_belongs_to_the_game() {
        let missed = (0..20).filter(|_| {
            let mut command = Command::new("cmd");
            command.args(["/c", "start /b ping -n 20 127.0.0.1"]);
            let (mut child, family) = Family::start(&mut command).unwrap();
            child.wait().unwrap();
            let is_missed = !family.is_running();
            family.end_all();
            is_missed
        });
        assert_eq!(missed.count(), 0);
    }
}
