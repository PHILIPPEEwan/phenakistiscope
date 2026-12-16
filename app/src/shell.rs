//! The frame every screen lives in: one fullscreen window that shows one
//! screen at a time, moves between screens, and keeps the focus visible and
//! somewhere on screen.
//!
//! Screens don't know each other. They ask for another screen through a
//! [`Navigator`], with a [`Route`], and the shell keeps the history that Back
//! retraces. Keys reach the screens as remote [`Action`]s.

mod dialog;
mod history;

pub use dialog::{DialogHandle, Prompt};

use crate::media::Media;
use crate::remote::Action;
use dialog::DialogLayer;
use gtk::prelude::*;
use gtk::{gdk, glib};
use history::History;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::{Rc, Weak};

const APP_NAME: &str = "Phenakistiscope";

/// A place in the app: a screen, and what it shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Route {
    Home,
    Library,
    Settings,
    Player(Media),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ScreenId {
    Home,
    Library,
    Settings,
    Player,
}

impl Route {
    pub fn screen(&self) -> ScreenId {
        match self {
            Self::Home => ScreenId::Home,
            Self::Library => ScreenId::Library,
            Self::Settings => ScreenId::Settings,
            Self::Player(_) => ScreenId::Player,
        }
    }
}

impl ScreenId {
    /// The screen's page name in the stack.
    fn name(self) -> &'static str {
        match self {
            Self::Home => "home",
            Self::Library => "library",
            Self::Settings => "settings",
            Self::Player => "player",
        }
    }
}

/// How the user reached a screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Arrival {
    /// From a screen before it, or at startup.
    Forward,
    /// With Back, from a screen after it.
    Back,
}

/// One screen of the app.
pub trait Screen {
    fn widget(&self) -> gtk::Widget;

    /// The screen's name, read by screen readers and shown in the window title.
    fn title(&self) -> String;

    /// Called each time the screen is shown, before it gets the focus.
    fn enter(&self, route: &Route, arrival: Arrival);

    /// Called when the screen is hidden, or the window closes while it shows.
    fn leave(&self) {}

    /// Puts the focus on the screen's first item. Returns whether it could.
    fn focus_first(&self) -> bool;

    /// Sees every key before the focused widget does, except Back and the
    /// fullscreen key. Returning `Stop` keeps the key from the widget.
    fn key_pressed(&self, _action: Action) -> glib::Propagation {
        glib::Propagation::Proceed
    }

    /// Handles Back within the screen, as when it closes a menu. Returns false
    /// to leave the screen.
    fn back(&self) -> bool {
        false
    }
}

/// Cheap to clone: every clone is the same shell.
#[derive(Clone)]
pub struct Shell {
    inner: Rc<Inner>,
}

struct Inner {
    window: gtk::ApplicationWindow,
    stack: gtk::Stack,
    dialogs: DialogLayer,
    screens: RefCell<HashMap<ScreenId, Rc<dyn Screen>>>,
    history: RefCell<History<Route>>,
    /// The widget each screen last had the focus on, given back on return.
    focus_memory: RefCell<HashMap<ScreenId, glib::WeakRef<gtk::Widget>>>,
}

/// What screens use to move to another screen or ask a question. Holds no
/// reference to the shell, so screens can keep it.
#[derive(Clone)]
pub struct Navigator {
    inner: Weak<Inner>,
}

impl Shell {
    pub fn new(app: &gtk::Application) -> Self {
        let stack = gtk::Stack::builder()
            .transition_type(gtk::StackTransitionType::Crossfade)
            .transition_duration(150)
            .hexpand(true)
            .vexpand(true)
            .build();
        let overlay = gtk::Overlay::builder().child(&stack).build();
        let window = gtk::ApplicationWindow::builder()
            .application(app)
            .title(APP_NAME)
            .default_width(1280)
            .default_height(720)
            .child(&overlay)
            .build();

        let inner = Rc::new_cyclic(|weak: &Weak<Inner>| {
            let weak = weak.clone();
            let dialogs = DialogLayer::new(&stack, move || {
                if let Some(inner) = weak.upgrade() {
                    inner.keep_focus();
                }
            });
            overlay.add_overlay(dialogs.widget());
            Inner {
                window,
                stack,
                dialogs,
                screens: RefCell::default(),
                history: RefCell::new(History::new(Route::Home)),
                focus_memory: RefCell::default(),
            }
        });
        inner.connect_window();
        Self { inner }
    }

    pub fn navigator(&self) -> Navigator {
        Navigator {
            inner: Rc::downgrade(&self.inner),
        }
    }

    pub fn add_screen(&self, id: ScreenId, screen: Rc<dyn Screen>) {
        self.inner
            .stack
            .add_named(&screen.widget(), Some(id.name()));
        self.inner.screens.borrow_mut().insert(id, screen);
    }

    /// Opens the window fullscreen on `root`, the screen Back can't leave.
    pub fn start(&self, root: Route) {
        *self.inner.history.borrow_mut() = History::new(root.clone());
        self.inner.window.fullscreen();
        self.inner.window.present();
        self.inner.show(&root, Arrival::Forward);
    }
}

impl Navigator {
    /// Moves forward to `route`; Back returns to the current screen.
    pub fn go(&self, route: Route) {
        if let Some(inner) = self.inner.upgrade() {
            inner.go(route);
        }
    }

    /// Moves to `route` in place of the current screen: Back then skips the
    /// screen replaced, as when one episode follows another.
    pub fn replace(&self, route: Route) {
        if let Some(inner) = self.inner.upgrade() {
            inner.replace(route);
        }
    }

    /// Leaves the current screen for the one before, as Back does, but
    /// without letting the screen handle Back first. Does nothing on the
    /// first screen.
    pub fn close(&self) {
        if let Some(inner) = self.inner.upgrade() {
            inner.close_screen();
        }
    }

    /// Asks a question in a dialog over the current screen.
    pub fn ask<A: Clone + 'static>(
        &self,
        prompt: Prompt<A>,
        on_answer: impl FnOnce(A) + 'static,
    ) -> Option<DialogHandle<A>> {
        let inner = self.inner.upgrade()?;
        Some(inner.dialogs.open(prompt, on_answer))
    }
}

impl Inner {
    fn connect_window(self: &Rc<Self>) {
        // GTK only shows the focus once a key has been pressed, and hides it
        // again after a click. On a TV it must always show.
        self.window.set_focus_visible(true);
        self.window.connect_focus_visible_notify(|window| {
            if !window.gets_focus_visible() {
                window.set_focus_visible(true);
            }
        });

        let weak = Rc::downgrade(self);
        self.window.connect_focus_widget_notify(move |window| {
            if focused(window).is_none() {
                // Later, once whatever cleared the focus has finished, as when
                // a screen changes or a menu closes.
                let weak = weak.clone();
                glib::idle_add_local_once(move || {
                    if let Some(inner) = weak.upgrade() {
                        inner.keep_focus();
                    }
                });
            }
        });

        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let weak = Rc::downgrade(self);
        keys.connect_key_pressed(move |_, key, _, modifiers| {
            weak.upgrade().map_or(glib::Propagation::Proceed, |inner| {
                inner.key_pressed(key, modifiers)
            })
        });
        self.window.add_controller(keys);

        let weak = Rc::downgrade(self);
        self.window.connect_close_request(move |_| {
            if let Some(inner) = weak.upgrade()
                && let Some(screen) = inner.current_screen()
            {
                // The player must stop before its video surface goes away.
                screen.leave();
            }
            glib::Propagation::Proceed
        });
    }

    fn key_pressed(&self, key: gdk::Key, modifiers: gdk::ModifierType) -> glib::Propagation {
        // Shortcuts such as Alt+Left belong to the system, and Backspace
        // deletes text in a text field.
        let shortcut =
            modifiers.intersects(gdk::ModifierType::CONTROL_MASK | gdk::ModifierType::ALT_MASK);
        if shortcut || (key == gdk::Key::BackSpace && self.focus_in_text_field()) {
            return glib::Propagation::Proceed;
        }
        let Some(action) = Action::from_key(key) else {
            return glib::Propagation::Proceed;
        };
        match action {
            Action::ToggleFullscreen => {
                self.window.set_fullscreened(!self.window.is_fullscreen());
                glib::Propagation::Stop
            }
            Action::Back => {
                self.back();
                glib::Propagation::Stop
            }
            // GTK moves the focus between the dialog's buttons.
            _ if self.dialogs.is_open() => glib::Propagation::Proceed,
            _ => self
                .current_screen()
                .map_or(glib::Propagation::Proceed, |screen| {
                    screen.key_pressed(action)
                }),
        }
    }

    fn focus_in_text_field(&self) -> bool {
        focused(&self.window)
            .is_some_and(|widget| widget.is::<gtk::Text>() || widget.is::<gtk::TextView>())
    }

    fn current_screen(&self) -> Option<Rc<dyn Screen>> {
        let id = self.history.borrow().current().screen();
        self.screens.borrow().get(&id).cloned()
    }

    fn go(&self, route: Route) {
        if let Some(screen) = self.current_screen() {
            self.remember_focus(&*screen);
            screen.leave();
        }
        self.history.borrow_mut().push(route.clone());
        self.show(&route, Arrival::Forward);
    }

    fn replace(&self, route: Route) {
        if let Some(screen) = self.current_screen() {
            screen.leave();
        }
        self.history.borrow_mut().replace(route.clone());
        self.show(&route, Arrival::Forward);
    }

    fn back(&self) {
        if self.dialogs.is_open() {
            self.dialogs.cancel();
            return;
        }
        let Some(screen) = self.current_screen() else {
            return;
        };
        if screen.back() {
            return;
        }
        if self.history.borrow().is_at_root() {
            self.confirm_quit();
        } else {
            self.close_screen();
        }
    }

    fn close_screen(&self) {
        if self.history.borrow().is_at_root() {
            return;
        }
        if let Some(screen) = self.current_screen() {
            screen.leave();
        }
        self.history.borrow_mut().pop();
        let route = self.history.borrow().current().clone();
        self.show(&route, Arrival::Back);
    }

    fn show(&self, route: &Route, arrival: Arrival) {
        let id = route.screen();
        let Some(screen) = self.screens.borrow().get(&id).cloned() else {
            log::error!("no screen for {id:?}");
            return;
        };
        self.stack.set_visible_child_name(id.name());
        // During the crossfade, and whenever a transition can't finish, the
        // screen before is still on screen: it must not get the focus.
        for (other, other_screen) in self.screens.borrow().iter() {
            other_screen.widget().set_can_focus(*other == id);
        }
        screen.enter(route, arrival);
        let title = screen.title();
        self.window
            .set_title(Some(&format!("{title} – {APP_NAME}")));
        if self.dialogs.is_open() {
            // The screen asked something as it opened: the dialog keeps the
            // focus, and gives it back to the screen once answered.
            return;
        }
        let restored = arrival == Arrival::Back && self.restore_focus(id, &*screen);
        if !restored {
            screen.focus_first();
        }
    }

    fn remember_focus(&self, screen: &dyn Screen) {
        let id = self.history.borrow().current().screen();
        let focus = focused(&self.window);
        if let Some(widget) = focus.filter(|widget| widget.is_ancestor(&screen.widget())) {
            self.focus_memory
                .borrow_mut()
                .insert(id, widget.downgrade());
        }
    }

    fn restore_focus(&self, id: ScreenId, screen: &dyn Screen) -> bool {
        let remembered = self
            .focus_memory
            .borrow()
            .get(&id)
            .and_then(|widget| widget.upgrade());
        remembered.is_some_and(|widget| {
            widget.is_ancestor(&screen.widget())
                && widget.is_visible()
                && widget.is_sensitive()
                && widget.grab_focus()
        })
    }

    /// Puts the focus back on the dialog or the screen if it was lost.
    fn keep_focus(&self) {
        if focused(&self.window).is_some() || self.dialogs.focus() {
            return;
        }
        if let Some(screen) = self.current_screen() {
            screen.focus_first();
        }
    }

    fn confirm_quit(&self) {
        let window = self.window.downgrade();
        self.dialogs.open(
            Prompt {
                heading: format!("Quit {APP_NAME}?"),
                message: String::new(),
                choices: vec![("Cancel".to_owned(), false), ("Quit".to_owned(), true)],
                focus: 0,
                cancel: false,
            },
            move |quit| {
                if quit && let Some(window) = window.upgrade() {
                    window.close();
                }
            },
        );
    }
}

/// The widget with the focus in `window`. (Both `GtkWindowExt` and `RootExt`
/// name this method `focus`.)
fn focused(window: &impl IsA<gtk::Window>) -> Option<gtk::Widget> {
    GtkWindowExt::focus(window)
}
