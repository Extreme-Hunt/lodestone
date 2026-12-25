//! The icon next to the clock, and a signal with which a second Lodestone
//! brings the window of the first one back.

use std::ffi::OsStr;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::Path;
use std::ptr::null;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::thread::JoinHandle;

use sha2::{Digest, Sha256};
use tray_icon::menu::{Menu, MenuEvent, MenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use windows_sys::Win32::Foundation::WAIT_OBJECT_0;
use windows_sys::Win32::System::Threading::{
    CreateEventW, EVENT_MODIFY_STATE, INFINITE, OpenEventW, SetEvent, WaitForSingleObject,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow};

use super::wide;
use crate::tray::{Asked, Tray};

const QUIT: &str = "quit";

pub struct SystemTray {
    icon: Option<TrayIcon>,
    asked: Receiver<Asked>,
    /// Until it is dropped, `summon` finds this Lodestone.
    _listener: Option<Listener>,
}

impl SystemTray {
    /// `dir` is the settings folder: another one has its own Lodestone.
    pub fn new(dir: &Path, wake: impl Fn() + Clone + Send + Sync + 'static) -> Self {
        let (sender, asked) = channel();
        let ask = move |what| {
            if sender.send(what).is_ok() {
                wake();
            }
        };
        let from_icon = ask.clone();
        TrayIconEvent::set_event_handler(Some(move |event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                from_icon(Asked::Open);
            }
        }));
        let from_menu = ask.clone();
        MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| {
            from_menu(if event.id == QUIT {
                Asked::Quit
            } else {
                Asked::Open
            });
        })));
        Self {
            icon: None,
            asked,
            _listener: Listener::new(dir, move || ask(Asked::Open)),
        }
    }
}

impl Tray for SystemTray {
    fn show(&mut self) -> bool {
        if self.icon.is_none() {
            self.icon = make_icon();
        }
        self.icon.is_some()
    }

    fn hide(&mut self) {
        self.icon = None;
    }

    fn asked(&mut self) -> Option<Asked> {
        self.asked.try_recv().ok()
    }
}

fn make_icon() -> Option<TrayIcon> {
    let picture = crate::ui::app_icon()?;
    let picture = image::RgbaImage::from_raw(picture.width, picture.height, picture.rgba)?;
    // Windows makes it as small as the screen needs.
    let (size, filter) = (32, image::imageops::FilterType::Lanczos3);
    let small = image::imageops::resize(&picture, size, size, filter);
    let menu = Menu::new();
    menu.append(&MenuItem::new("Open Lodestone", true, None))
        .ok()?;
    menu.append(&MenuItem::with_id(QUIT, "Quit Lodestone", true, None))
        .ok()?;
    TrayIconBuilder::new()
        .with_icon(Icon::from_rgba(small.into_raw(), size, size).ok()?)
        .with_tooltip("Lodestone")
        .with_menu(Box::new(menu))
        .with_menu_on_left_click(false)
        .build()
        .ok()
}

fn signal_name(dir: &Path) -> Vec<u16> {
    let id = crate::hex(&Sha256::digest(dir.as_os_str().as_encoded_bytes())[..8]);
    wide(OsStr::new(&format!("Local\\Lodestone-open-{id}")))
}

struct Listener {
    event: Arc<OwnedHandle>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Listener {
    fn new(dir: &Path, called: impl Fn() + Send + 'static) -> Option<Self> {
        // SAFETY: the name ends with a zero and outlives the call.
        let event = unsafe { CreateEventW(null(), 0, 0, signal_name(dir).as_ptr()) };
        if event.is_null() {
            return None;
        }
        // SAFETY: a new handle that nothing else closes.
        let event = Arc::new(unsafe { OwnedHandle::from_raw_handle(event) });
        let stop = Arc::new(AtomicBool::new(false));
        let (heard, stopped) = (event.clone(), stop.clone());
        let thread = std::thread::spawn(move || {
            // SAFETY: the handle lives as long as this thread.
            while unsafe { WaitForSingleObject(heard.as_raw_handle(), INFINITE) } == WAIT_OBJECT_0
                && !stopped.load(Ordering::SeqCst)
            {
                called();
            }
        });
        Some(Self {
            event,
            stop,
            thread: Some(thread),
        })
    }
}

/// The signal is gone afterwards: a Lodestone that is closing can't open its
/// window any more.
impl Drop for Listener {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        // SAFETY: the handle is still open.
        unsafe { SetEvent(self.event.as_raw_handle()) };
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Asks the Lodestone that is already running to show its window.
pub fn summon(dir: &Path) -> bool {
    // SAFETY: the name ends with a zero, and the handle is closed by its owner.
    unsafe {
        let event = OpenEventW(EVENT_MODIFY_STATE, 0, signal_name(dir).as_ptr());
        if event.is_null() {
            return false;
        }
        let event = OwnedHandle::from_raw_handle(event);
        // The user started this one, so only this one may pass on the front.
        AllowSetForegroundWindow(ASFW_ANY);
        SetEvent(event.as_raw_handle()) != 0
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn a_second_lodestone_calls_the_first_of_its_own_folder() {
        let dir = tempfile::tempdir().unwrap();
        assert!(!summon(dir.path()), "nobody there");
        let (sender, called) = channel();
        let listener = Listener::new(dir.path(), move || sender.send(()).unwrap());
        assert!(!summon(&dir.path().join("other")));
        for _ in 0..2 {
            assert!(summon(dir.path()));
            called.recv_timeout(Duration::from_secs(10)).unwrap();
        }
        drop(listener);
        assert!(!summon(dir.path()), "it is closing");
    }
}
