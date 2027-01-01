//! Lodestone's menu in the Dock. macOS adds its own lines below it.

use std::ffi::c_void;
use std::path::Path;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicPtr, Ordering};
use std::sync::mpsc::{Receiver, channel};

use muda::{ContextMenu, Menu, MenuEvent};
use objc2::ffi::class_addMethod;
use objc2::runtime::{AnyObject, Imp, Sel};
use objc2::{MainThreadMarker, sel};
use objc2_app_kit::NSApplication;

use super::super::inbox::Inbox;
use super::super::menu;
use crate::tray::{Asked, Offer, Tray};

/// What macOS gets when it asks for the menu.
static MENU: AtomicPtr<c_void> = AtomicPtr::new(null_mut());

pub struct Dock {
    menu: Menu,
    asked: Receiver<Asked>,
    /// Shortcuts come in here.
    _inbox: Option<Inbox>,
}

impl Dock {
    pub fn new(dir: &Path, wake: impl Fn() + Clone + Send + Sync + 'static) -> Self {
        let (sender, asked) = channel();
        let ask = move |what| {
            if sender.send(what).is_ok() {
                wake();
            }
        };
        let from_menu = ask.clone();
        MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |event: MenuEvent| {
            if let Some(what) = menu::asked(&event.id.0) {
                from_menu(what);
            }
        })));
        let inbox = Inbox::new(dir, move |wish| ask(Asked::Start(vec![wish])));
        let this = Self {
            menu: Menu::new(),
            asked,
            _inbox: inbox
                .inspect_err(|e| crate::log::note("listening to shortcuts", e))
                .ok(),
        };
        if answer_the_dock() {
            MENU.store(this.menu.ns_menu(), Ordering::SeqCst);
        }
        this
    }
}

impl Drop for Dock {
    fn drop(&mut self) {
        MENU.store(null_mut(), Ordering::SeqCst);
    }
}

impl Tray for Dock {
    fn has_icon(&self) -> bool {
        false
    }

    /// The Dock couldn't bring a hidden window back.
    fn show(&mut self) -> bool {
        false
    }

    fn hide(&mut self) {}

    fn offer(&mut self, all: Vec<Offer>) {
        if let Err(e) = menu::fill(&self.menu, &all, false) {
            crate::log::note("filling the menu in the Dock", &e);
        }
    }

    fn asked(&mut self) -> Option<Asked> {
        self.asked.try_recv().ok()
    }
}

extern "C-unwind" fn dock_menu(_: *mut AnyObject, _: Sel, _: *mut AnyObject) -> *mut AnyObject {
    MENU.load(Ordering::SeqCst).cast()
}

/// macOS asks the app's delegate for the menu. winit made that one, without an
/// answer to this, so the answer is added to it.
fn answer_the_dock() -> bool {
    let Some(main) = MainThreadMarker::new() else {
        return false;
    };
    let app = NSApplication::sharedApplication(main);
    let Some(delegate) = app.delegate() else {
        return false;
    };
    let object: &AnyObject = (*delegate).as_ref();
    let method: extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject) -> *mut AnyObject =
        dock_menu;
    // SAFETY: the function has the arguments and the answer that the text says,
    // those of `applicationDockMenu:`, and exists for as long as the program.
    // The class is that of a living object.
    unsafe {
        let method = std::mem::transmute::<
            extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject) -> *mut AnyObject,
            Imp,
        >(method);
        let class = std::ptr::from_ref(object.class()).cast_mut();
        class_addMethod(class, sel!(applicationDockMenu:), method, c"@@:@".as_ptr());
    }
    // It looked at what the delegate can do when it got it.
    app.setDelegate(None);
    app.setDelegate(Some(&delegate));
    true
}
