//! Non-deprecated string-id select widget built on `gtk4::DropDown`.
//!
//! Provides the small subset of the old `Select` API used by HF-GUI:
//! id/label entries, active id access and change notifications.

use std::cell::RefCell;
use std::rc::Rc;


#[derive(Clone)]
pub struct Select {
    inner: Rc<Inner>,
}

struct Inner {
    widget: gtk4::DropDown,
    model: gtk4::StringList,
    ids: RefCell<Vec<String>>,
}

impl Select {
    pub fn new() -> Self {
        let model = gtk4::StringList::new(&[]);
        let widget = gtk4::DropDown::new(Some(model.clone()), None::<gtk4::Expression>);
        Self {
            inner: Rc::new(Inner {
                widget,
                model,
                ids: RefCell::new(Vec::new()),
            }),
        }
    }

    /// The underlying GTK widget for container insertion.
    pub fn widget(&self) -> &gtk4::DropDown {
        &self.inner.widget
    }

    /// Append an entry with an id and a visible label.
    pub fn append(&self, id: Option<&str>, label: &str) {
        self.inner.model.append(label);
        self.inner
            .ids
            .borrow_mut()
            .push(id.unwrap_or("").to_string());
    }

    /// Select the entry with the given id (invalid id clears the selection).
    pub fn set_active_id(&self, id: Option<&str>) {
        let wanted = id.unwrap_or("");
        let pos = self
            .inner
            .ids
            .borrow()
            .iter()
            .position(|s| s == wanted);
        match pos {
            Some(i) => self.inner.widget.set_selected(i as u32),
            None => self.inner.widget.set_selected(u32::MAX),
        }
    }

    /// Id of the currently selected entry.
    pub fn active_id(&self) -> Option<gtk4::glib::GString> {
        let idx = self.inner.widget.selected() as usize;
        let ids = self.inner.ids.borrow();
        ids.get(idx).map(|s| gtk4::glib::GString::from(s.as_str()))
    }

    /// Call `f` whenever the selected entry changes.
    pub fn connect_changed<F>(&self, f: F)
    where
        F: Fn(&Self) + 'static,
    {
        let weak = Rc::downgrade(&self.inner);
        self.inner
            .widget
            .connect_selected_notify(move |_| {
                if let Some(inner) = weak.upgrade() {
                    let select = Select { inner };
                    f(&select);
                }
            });
    }
}

impl Default for Select {
    fn default() -> Self {
        Self::new()
    }
}
