//! The icon next to the clock, and a signal with which a second Lodestone
//! brings the window of the first one back.

use std::ffi::OsStr;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::ptr::null;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::thread::JoinHandle;

use sha2::{Digest, Sha256};
use tray_icon::menu::{Menu, MenuEvent};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use windows_sys::Win32::Foundation::WAIT_OBJECT_0;
use windows_sys::Win32::System::Threading::{
    CreateEventW, EVENT_MODIFY_STATE, INFINITE, OpenEventW, SetEvent, WaitForSingleObject,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow};

use super::super::menu;
use super::wide;
use crate::files;
use crate::shortcut::Wish;
use crate::tray::{Asked, Offer, Tray};

/// In the settings folder: what shortcuts ask of the Lodestone that is open.
const ASKED: &str = "asked";
/// What belongs in there is far shorter.
const LONGEST: u64 = 200;

pub struct SystemTray {
    icon: Option<TrayIcon>,
    offers: Vec<Offer>,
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
            if let Some(what) = menu::asked(&event.id.0) {
                from_menu(what);
            }
        })));
        Self {
            icon: None,
            offers: vec![],
            asked,
            _listener: {
                let folder = dir.join(ASKED);
                // Nobody waits for what is left from before.
                if let Err(e) = files::remove(&folder) {
                    crate::log::note("removing old shortcuts", &e);
                }
                Listener::new(dir, move || {
                    let wishes = take_wishes(&folder);
                    if wishes.is_empty() {
                        return ask(Asked::Open);
                    }
                    for wish in wishes {
                        ask(Asked::Start(vec![wish]));
                    }
                })
            },
        }
    }
}

impl Tray for SystemTray {
    fn show(&mut self) -> bool {
        if self.icon.is_none() {
            self.icon = make_icon(&self.offers);
        }
        self.icon.is_some()
    }

    fn hide(&mut self) {
        self.icon = None;
    }

    fn offer(&mut self, all: Vec<Offer>) {
        self.offers = all;
        if let Some(icon) = &self.icon
            && let Some(menu) = make_menu(&self.offers)
        {
            icon.set_menu(Some(Box::new(menu)));
        }
    }

    fn asked(&mut self) -> Option<Asked> {
        self.asked.try_recv().ok()
    }
}

fn make_menu(offers: &[Offer]) -> Option<Menu> {
    let new = Menu::new();
    match menu::fill(&new, offers, true) {
        Ok(()) => Some(new),
        Err(e) => {
            crate::log::note("filling the menu in the system tray", &e);
            None
        }
    }
}

fn make_icon(offers: &[Offer]) -> Option<TrayIcon> {
    let picture = crate::ui::app_icon()?;
    let picture = image::RgbaImage::from_raw(picture.width, picture.height, picture.rgba)?;
    // Windows makes it as small as the screen needs.
    let (size, filter) = (32, image::imageops::FilterType::Lanczos3);
    let small = image::imageops::resize(&picture, size, size, filter);
    let menu = make_menu(offers)?;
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

/// Takes them out of the folder.
fn take_wishes(folder: &Path) -> Vec<Wish> {
    let all = std::fs::read_dir(folder).into_iter().flatten().flatten();
    // Another one may not be finished yet. Its own signal comes after that.
    let all = all.map(|entry| entry.path());
    let mut all: Vec<_> = all
        .filter(|path| path.extension().is_some_and(|kind| kind == "txt"))
        .collect();
    all.sort();
    let take = |path: PathBuf| {
        let is_short = std::fs::metadata(&path).is_ok_and(|about| about.len() < LONGEST);
        let text = is_short.then(|| std::fs::read_to_string(&path).ok());
        let _ = files::remove(&path);
        Wish::from_words(&text??)
    };
    all.into_iter().filter_map(take).collect()
}

fn leave_wish(folder: &Path, wish: &Wish) -> std::io::Result<()> {
    super::create_private_dir(folder)?;
    let file = folder.join(format!("{}.txt", std::process::id()));
    files::replace(&file, wish.words().as_bytes())
}

/// Asks the Lodestone that is already running to show its window, or to start
/// a game.
pub fn summon(dir: &Path, wish: Option<&Wish>) -> bool {
    // SAFETY: the name ends with a zero, and the handle is closed by its owner.
    unsafe {
        let event = OpenEventW(EVENT_MODIFY_STATE, 0, signal_name(dir).as_ptr());
        if event.is_null() {
            return false;
        }
        let event = OwnedHandle::from_raw_handle(event);
        if let Some(wish) = wish
            && let Err(e) = leave_wish(&dir.join(ASKED), wish)
        {
            crate::log::note("passing on a shortcut", &e);
            return false;
        }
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
        assert!(!summon(dir.path(), None), "nobody there");
        let (sender, called) = channel();
        let listener = Listener::new(dir.path(), move || sender.send(()).unwrap());
        assert!(!summon(&dir.path().join("other"), None));
        for _ in 0..2 {
            assert!(summon(dir.path(), None));
            called.recv_timeout(Duration::from_secs(10)).unwrap();
        }
        drop(listener);
        assert!(!summon(dir.path(), None), "it is closing");
    }

    #[test]
    fn a_shortcut_says_what_it_wants() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join(ASKED);
        let (sender, called) = channel();
        let of = folder.clone();
        let _listener = Listener::new(dir.path(), move || {
            let _ = sender.send(take_wishes(&of));
        });
        let wish = Wish::new(crate::clients::Client::Hdos, "1").unwrap();
        for _ in 0..2 {
            assert!(summon(dir.path(), Some(&wish)));
            let heard = called.recv_timeout(Duration::from_secs(10)).unwrap();
            assert_eq!(heard, std::slice::from_ref(&wish));
        }
        std::fs::write(folder.join("1.txt"), "something else").unwrap();
        std::fs::write(folder.join("2.txt"), "hdos 1".repeat(100)).unwrap();
        assert!(take_wishes(&folder).is_empty());
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 0);
    }
}
