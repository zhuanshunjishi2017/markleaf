// The desktop can query a menu at any time, without opening a local popover.
use super::{AppWindow, menu_model};
use adw::prelude::*;
use gtk::{gio, glib};
use std::{cell::Cell, rc::Rc};

#[derive(Default)]
pub(super) struct MenuSync {
    pending: Cell<bool>,
    rebuild: Cell<bool>,
    marks: Cell<[bool; 3]>,
}

impl AppWindow {
    pub(super) fn install_application_menu(self: &Rc<Self>, app: &adw::Application) {
        // Keep a stable exported object path and model across window switches.
        if app.menubar().is_none() {
            app.set_menubar(Some(&gio::Menu::new()));
        }
        let weak = Rc::downgrade(self);
        let focus = app.connect_active_window_notify(move |_| {
            if let Some(owner) = weak.upgrade() {
                owner.queue_application_menu(true);
            }
        });
        let weak = Rc::downgrade(self);
        let removed = app.connect_window_removed(move |_, _| {
            if let Some(owner) = weak.upgrade() {
                owner.queue_application_menu(true);
            }
        });
        let weak = Rc::downgrade(self);
        let settings = self.window.settings();
        let shell = settings.connect_gtk_shell_shows_menubar_notify(move |_| {
            if let Some(owner) = weak.upgrade() {
                owner.apply_menu_bar_form();
            }
        });
        let clipboard = self.window.clipboard();
        let weak = Rc::downgrade(self);
        let changed = clipboard.connect_changed(move |_| {
            if let Some(owner) = weak.upgrade() {
                owner.queue_application_menu(false);
            }
        });
        let application = app.downgrade();
        let connections = Cell::new(Some((focus, removed, changed, shell)));
        self.window.connect_destroy(move |_| {
            let Some((focus, removed, changed, shell)) = connections.take() else {
                return;
            };
            if let Some(app) = application.upgrade() {
                app.disconnect(focus);
                app.disconnect(removed);
            }
            clipboard.disconnect(changed);
            settings.disconnect(shell);
        });
        let weak = Rc::downgrade(self);
        self.window.connect_map(move |_| {
            if let Some(owner) = weak.upgrade() {
                owner.queue_application_menu(true);
            }
        });
    }

    pub(super) fn queue_application_menu(self: &Rc<Self>, rebuild: bool) {
        let sync = &self.application_menu;
        if rebuild {
            sync.rebuild.set(true);
        }
        if sync.pending.replace(true) {
            return;
        }
        // Let tab changes and action callbacks release their RefCell borrows.
        let weak = Rc::downgrade(self);
        glib::idle_add_local_once(move || {
            let Some(owner) = weak.upgrade() else { return };
            let sync = &owner.application_menu;
            sync.pending.set(false);
            let Some(app) = owner.window.application() else {
                return;
            };
            if app.active_window().as_ref() != Some(owner.window.upcast_ref::<gtk::Window>()) {
                return;
            }
            // Local popovers share these actions. Preserve their pre-focus
            // selection snapshot until GTK closes the menu.
            if owner.hamburger.popover().is_some_and(|p| p.is_visible())
                || owner.menu_bar_guard.borrow().is_some()
                || owner.menu_bar_hover_guard.borrow().is_some()
            {
                return;
            }
            let marks = owner.active_tab().map_or([false; 3], |tab| {
                let kernel = tab.command_state.borrow();
                ["paragraphStyleParent", "headingParent", "listParent"]
                    .map(|id| menu_model::parent_checked(id, Some(&kernel)))
            });
            if marks == sync.marks.replace(marks) && !sync.rebuild.replace(false) {
                owner.refresh_menu_actions();
                return;
            }
            sync.rebuild.set(false);
            let Some(root) = app.menubar().and_downcast::<gio::Menu>() else {
                return;
            };
            let fresh = owner.fresh_main_menu();
            root.remove_all();
            for index in 0..fresh.n_items() {
                root.append_item(&gio::MenuItem::from_model(&fresh, index));
            }
        });
    }
}
