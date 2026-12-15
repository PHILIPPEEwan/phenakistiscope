//! Questions asked over the current screen: quitting, resuming a video, the
//! next episode. One dialog shows at a time, centred over a dimmed screen.
//!
//! While a dialog is open, the screens behind it can't take the focus, so the
//! arrows only move between its buttons and the focus can't get lost behind
//! it. Back gives the dialog's cancel answer.

use gtk::accessible::Relation;
use gtk::glib;
use gtk::prelude::*;
use std::cell::RefCell;
use std::rc::{Rc, Weak};

/// What a dialog asks, and the answer each of its buttons gives.
pub struct Prompt<A> {
    pub heading: String,
    /// Shown under the heading; left out when empty.
    pub message: String,
    /// The buttons, from left to right.
    pub choices: Vec<(String, A)>,
    /// The index of the button focused when the dialog opens.
    pub focus: usize,
    /// The answer Back gives.
    pub cancel: A,
}

/// The layer that dialogs open in, over the screens.
pub struct DialogLayer {
    inner: Rc<LayerInner>,
}

struct LayerInner {
    scrim: gtk::Box,
    /// What the dialog covers: it can't take the focus while a dialog is open.
    covered: gtk::Widget,
    current: RefCell<Option<Rc<dyn OpenDialog>>>,
    /// Where the focus was before the dialog opened.
    previous_focus: RefCell<Option<glib::WeakRef<gtk::Widget>>>,
    /// Called once a dialog has closed, to put the focus back if it was not.
    on_closed: Box<dyn Fn()>,
}

/// What the layer needs from a dialog, whatever its answer type.
trait OpenDialog {
    fn cancel(&self);
    fn focus(&self) -> bool;
}

impl DialogLayer {
    pub fn new(covered: &impl IsA<gtk::Widget>, on_closed: impl Fn() + 'static) -> Self {
        let scrim = gtk::Box::builder()
            .css_classes(["dialog-scrim"])
            .halign(gtk::Align::Fill)
            .valign(gtk::Align::Fill)
            .visible(false)
            .build();
        Self {
            inner: Rc::new(LayerInner {
                scrim,
                covered: covered.clone().upcast(),
                current: RefCell::default(),
                previous_focus: RefCell::default(),
                on_closed: Box::new(on_closed),
            }),
        }
    }

    /// The widget to overlay on the screens.
    pub fn widget(&self) -> &gtk::Widget {
        self.inner.scrim.upcast_ref()
    }

    pub fn is_open(&self) -> bool {
        self.inner.current.borrow().is_some()
    }

    /// Answers the open dialog as Back does.
    pub fn cancel(&self) {
        let current = self.inner.current.borrow().clone();
        if let Some(dialog) = current {
            dialog.cancel();
        }
    }

    /// Puts the focus back on the open dialog. Returns false without one.
    pub fn focus(&self) -> bool {
        let current = self.inner.current.borrow().clone();
        current.is_some_and(|dialog| dialog.focus())
    }

    /// Shows `prompt`, and calls `on_answer` once with the answer. A dialog
    /// already open is closed first, without an answer.
    pub fn open<A: Clone + 'static>(
        &self,
        prompt: Prompt<A>,
        on_answer: impl FnOnce(A) + 'static,
    ) -> DialogHandle<A> {
        let layer = &self.inner;
        if layer.current.borrow().is_some() {
            // Puts the focus back where it was before that dialog.
            layer.close();
        }
        let focus = layer.scrim.root().and_then(|root| root.focus());
        *layer.previous_focus.borrow_mut() = focus.map(|widget| widget.downgrade());

        let dialog = Dialog::build(prompt, Box::new(on_answer), Rc::downgrade(layer));
        layer.scrim.append(&dialog.panel);
        layer.covered.set_can_focus(false);
        layer.covered.set_can_target(false);
        layer.scrim.set_visible(true);
        *layer.current.borrow_mut() = Some(dialog.clone());
        dialog.focus();
        DialogHandle {
            dialog: Rc::downgrade(&dialog),
        }
    }
}

impl LayerInner {
    fn close(&self) {
        self.current.take();
        while let Some(child) = self.scrim.first_child() {
            self.scrim.remove(&child);
        }
        self.scrim.set_visible(false);
        self.covered.set_can_focus(true);
        self.covered.set_can_target(true);
        let previous = self
            .previous_focus
            .take()
            .and_then(|widget| widget.upgrade());
        if let Some(widget) = previous
            && widget.is_ancestor(&self.covered)
        {
            widget.grab_focus();
        }
        (self.on_closed)();
    }
}

/// Changes or answers an open dialog. It does nothing once the dialog has
/// closed.
pub struct DialogHandle<A> {
    dialog: Weak<Dialog<A>>,
}

impl<A: Clone + 'static> DialogHandle<A> {
    pub fn set_message(&self, message: &str) {
        if let Some(dialog) = self.dialog.upgrade() {
            dialog.message.set_label(message);
            dialog.message.set_visible(!message.is_empty());
        }
    }

    /// Answers for the user, as when a countdown ends.
    pub fn answer(&self, answer: A) {
        if let Some(dialog) = self.dialog.upgrade() {
            dialog.answer(answer);
        }
    }

    /// Whether the dialog is still waiting for an answer.
    pub fn is_open(&self) -> bool {
        self.dialog
            .upgrade()
            .is_some_and(|dialog| dialog.on_answer.borrow().is_some())
    }
}

type AnswerHandler<A> = Box<dyn FnOnce(A)>;

struct Dialog<A> {
    panel: gtk::Box,
    message: gtk::Label,
    buttons: Vec<gtk::Button>,
    focus: usize,
    cancel: A,
    on_answer: RefCell<Option<AnswerHandler<A>>>,
    layer: Weak<LayerInner>,
}

impl<A: Clone + 'static> Dialog<A> {
    fn build(prompt: Prompt<A>, on_answer: AnswerHandler<A>, layer: Weak<LayerInner>) -> Rc<Self> {
        let heading = gtk::Label::builder()
            .label(&prompt.heading)
            .wrap(true)
            .max_width_chars(40)
            .justify(gtk::Justification::Center)
            .css_classes(["heading"])
            .accessible_role(gtk::AccessibleRole::Heading)
            .build();
        let message = gtk::Label::builder()
            .label(&prompt.message)
            .wrap(true)
            .max_width_chars(50)
            .justify(gtk::Justification::Center)
            .visible(!prompt.message.is_empty())
            .build();
        let button_row = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(24)
            .halign(gtk::Align::Center)
            .build();
        let panel = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(24)
            .halign(gtk::Align::Center)
            .valign(gtk::Align::Center)
            .hexpand(true)
            .vexpand(true)
            .css_classes(["dialog"])
            .accessible_role(gtk::AccessibleRole::AlertDialog)
            .build();
        panel.update_relation(&[
            Relation::LabelledBy(&[heading.upcast_ref()]),
            Relation::DescribedBy(&[message.upcast_ref()]),
        ]);
        panel.append(&heading);
        panel.append(&message);
        panel.append(&button_row);

        let buttons: Vec<_> = prompt
            .choices
            .iter()
            .map(|(label, _)| gtk::Button::with_label(label))
            .collect();
        for button in &buttons {
            button_row.append(button);
        }

        let dialog = Rc::new(Self {
            panel,
            message,
            buttons,
            focus: prompt.focus,
            cancel: prompt.cancel,
            on_answer: RefCell::new(Some(on_answer)),
            layer,
        });
        for (button, (_, answer)) in dialog.buttons.iter().zip(prompt.choices) {
            let dialog = Rc::downgrade(&dialog);
            button.connect_clicked(move |_| {
                if let Some(dialog) = dialog.upgrade() {
                    dialog.answer(answer.clone());
                }
            });
        }
        dialog
    }

    fn answer(&self, answer: A) {
        let Some(on_answer) = self.on_answer.take() else {
            return;
        };
        // Closed before answering, so that the answer can open another dialog
        // or move to another screen.
        if let Some(layer) = self.layer.upgrade() {
            layer.close();
        }
        on_answer(answer);
    }
}

impl<A: Clone + 'static> OpenDialog for Dialog<A> {
    fn cancel(&self) {
        self.answer(self.cancel.clone());
    }

    fn focus(&self) -> bool {
        self.buttons
            .get(self.focus)
            .or_else(|| self.buttons.first())
            .is_some_and(|button| button.grab_focus())
    }
}
