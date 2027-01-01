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
use std::time::{Duration, Instant};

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

/// In the settings folder: what another Lodestone asks of the one that is open.
const ASKED: &str = "asked";
/// To show the window. Anything else is a game to start.
const OPEN: &str = "open";
/// Before it is clear that the other one doesn't hear it.
const HEARD_WITHIN: Duration = Duration::from_secs(2);
/// Who asked and was ended can't take it back. Anybody else is done by then,
/// also with a slow disk.
const LEFT_AFTER: Duration = Duration::from_secs(20);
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
            _listener: Listener::new(dir, ask),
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
    fn new(dir: &Path, ask: impl Fn(Asked) + Send + 'static) -> Option<Self> {
        let folder = dir.join(ASKED);
        remove_old(&folder);
        // SAFETY: the name ends with a zero and outlives the call.
        let event = unsafe { CreateEventW(null(), 0, 0, signal_name(dir).as_ptr()) };
        if event.is_null() {
            return None;
        }
        // SAFETY: a new handle that nothing else closes.
        let event = Arc::new(unsafe { OwnedHandle::from_raw_handle(event) });
        let stop = Arc::new(AtomicBool::new(false));
        // For who asked the one that was just closing.
        // SAFETY: the handle is open.
        unsafe { SetEvent(event.as_raw_handle()) };
        let (heard, stopped) = (event.clone(), stop.clone());
        let thread = std::thread::spawn(move || {
            // SAFETY: the handle lives as long as this thread.
            while unsafe { WaitForSingleObject(heard.as_raw_handle(), INFINITE) } == WAIT_OBJECT_0
                && !stopped.load(Ordering::SeqCst)
            {
                take_asked(&folder).into_iter().for_each(&ask);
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

/// Nobody waits any more for what is left from before. A newer one is still
/// waited for, and who waits takes a file that is gone for an answer.
fn remove_old(folder: &Path) {
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let path = entry.path();
        let changed = entry.metadata().and_then(|about| about.modified());
        let age = changed.ok().and_then(|at| at.elapsed().ok());
        if age.is_some_and(|age| age < LEFT_AFTER) {
            continue;
        }
        if let Err(e) = files::remove(&path) {
            crate::log::note("removing an old shortcut", &e);
        }
    }
}

/// Takes it out of the folder. Two that come together can have one signal.
fn take_asked(folder: &Path) -> Vec<Asked> {
    let all = std::fs::read_dir(folder).into_iter().flatten().flatten();
    // Another one may not be finished yet. Its own signal comes after that.
    let all = all.map(|entry| entry.path());
    let mut all: Vec<_> = all
        .filter(|path| path.extension().is_some_and(|kind| kind == "txt"))
        .collect();
    all.sort();
    let take = |path: PathBuf| {
        // Who asked can take it back as long as it has its name.
        let taken = path.with_extension("taken");
        files::patiently(|| std::fs::rename(&path, &taken)).ok()?;
        let is_short = std::fs::metadata(&taken).is_ok_and(|about| about.len() < LONGEST);
        let text = is_short.then(|| std::fs::read_to_string(&taken).ok());
        let _ = files::remove(&taken);
        match text??.as_str() {
            OPEN => Some(Asked::Open),
            words => Some(Asked::Start(vec![Wish::from_words(words)?])),
        }
    };
    all.into_iter().filter_map(take).collect()
}

fn leave(folder: &Path, text: &str) -> std::io::Result<PathBuf> {
    super::create_private_dir(folder)?;
    let file = folder.join(format!("{}.txt", std::process::id()));
    files::replace(&file, text.as_bytes())?;
    Ok(file)
}

/// Asks the Lodestone that is already running to show its window, or to start
/// a game. `false` when it doesn't hear that, such as when it is closing.
pub fn summon(dir: &Path, wish: Option<&Wish>) -> bool {
    // SAFETY: the name ends with a zero, and the handle is closed by its owner.
    let event = unsafe {
        let event = OpenEventW(EVENT_MODIFY_STATE, 0, signal_name(dir).as_ptr());
        if event.is_null() {
            return false;
        }
        OwnedHandle::from_raw_handle(event)
    };
    let text = wish.map_or_else(|| OPEN.to_owned(), Wish::words);
    let file = match leave(&dir.join(ASKED), &text) {
        Ok(file) => file,
        Err(e) => {
            crate::log::note("asking the Lodestone that is open", &e);
            return false;
        }
    };
    // SAFETY: the handle is still open.
    unsafe {
        // The user started this one, so only this one may pass on the front.
        AllowSetForegroundWindow(ASFW_ANY);
        SetEvent(event.as_raw_handle());
    }
    let end = Instant::now() + HEARD_WITHIN;
    while file.exists() && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(10));
    }
    // Only one of the two can have it.
    let taken_back = files::patiently(|| std::fs::remove_file(&file));
    taken_back.is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn listen(dir: &Path) -> (Option<Listener>, Receiver<Asked>) {
        let (sender, asked) = channel();
        let listener = Listener::new(dir, move |what| sender.send(what).unwrap());
        (listener, asked)
    }

    fn next(asked: &Receiver<Asked>) -> Asked {
        asked.recv_timeout(Duration::from_secs(10)).unwrap()
    }

    #[test]
    fn a_second_lodestone_calls_the_first_of_its_own_folder() {
        let dir = tempfile::tempdir().unwrap();
        assert!(!summon(dir.path(), None), "nobody there");
        let (listener, asked) = listen(dir.path());
        assert!(!summon(&dir.path().join("other"), None));
        let wish = Wish::new(crate::clients::Client::Hdos, "1").unwrap();
        for _ in 0..2 {
            assert!(summon(dir.path(), None));
            assert_eq!(next(&asked), Asked::Open);
            assert!(summon(dir.path(), Some(&wish)));
            assert_eq!(next(&asked), Asked::Start(vec![wish.clone()]));
        }
        assert!(asked.try_recv().is_err(), "nothing was heard twice");
        drop(listener);
        assert!(!summon(dir.path(), None), "it is closing");
    }

    #[test]
    fn who_asked_just_before_is_heard() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join(ASKED);
        std::fs::create_dir(&folder).unwrap();
        for (name, words) in [
            ("1.txt", "hdos 1"),
            ("2.txt", "hdos 2"),
            ("3.taken", "hdos 3"),
        ] {
            std::fs::write(folder.join(name), words).unwrap();
        }
        let long_ago = std::time::SystemTime::now() - Duration::from_secs(60);
        for old in ["1.txt", "3.taken"] {
            let file = std::fs::File::options().write(true).open(folder.join(old));
            file.unwrap().set_modified(long_ago).unwrap();
        }
        let (_listener, asked) = listen(dir.path());
        let wish = Wish::new(crate::clients::Client::Hdos, "2").unwrap();
        assert_eq!(next(&asked), Asked::Start(vec![wish]));
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 0);
        assert!(asked.try_recv().is_err());
    }

    #[test]
    fn a_shortcut_that_nobody_hears_is_taken_back() {
        let dir = tempfile::tempdir().unwrap();
        // There is a signal, but nobody who listens any more.
        // SAFETY: the name ends with a zero and outlives the call.
        let event = unsafe { CreateEventW(null(), 0, 0, signal_name(dir.path()).as_ptr()) };
        // SAFETY: a new handle that nothing else closes.
        let _event = unsafe { OwnedHandle::from_raw_handle(event) };
        let wish = Wish::new(crate::clients::Client::Hdos, "1").unwrap();
        assert!(!summon(dir.path(), Some(&wish)));
        assert!(take_asked(&dir.path().join(ASKED)).is_empty());
    }

    #[test]
    fn anything_else_in_the_folder_goes() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("1.txt"), "something else").unwrap();
        std::fs::write(dir.path().join("2.txt"), "hdos 1".repeat(100)).unwrap();
        assert!(take_asked(dir.path()).is_empty());
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    }
}
