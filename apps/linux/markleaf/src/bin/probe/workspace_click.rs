use super::{
    widgets::find_all_of_type,
    x11::{root_point, Pointer},
    Scratch, Session,
};
use gtk::{glib, prelude::*};
use markleaf::ui::sidebar::Sidebar;
use std::{cell::RefCell, rc::Rc, time::Duration};

async fn pause(ms: u64) {
    glib::timeout_future(Duration::from_millis(ms)).await;
}

fn tree(sidebar: &Sidebar) -> gtk::TreeView {
    find_all_of_type(&sidebar.root, gtk::TreeView::static_type())
        .into_iter()
        .find(|w| w.is_mapped())
        .expect("visible workspace tree")
        .downcast()
        .unwrap()
}

async fn click(pointer: &Pointer, view: &gtk::TreeView, path: &str) {
    let path = gtk::TreePath::from_string(path).unwrap();
    let rect = view.background_area(Some(&path), None);
    let (x, y) = view.convert_bin_window_to_widget_coords(130, rect.y() + rect.height() / 2);
    let (x, y) = root_point(pointer, view.upcast_ref(), x.into(), y.into()).unwrap();
    pointer.move_to(x, y);
    pause(60).await;
    pointer.main_button(true);
    pause(70).await;
    pointer.main_button(false);
    pause(300).await;
}

pub fn run(session: &Rc<Session>) {
    adw::init().unwrap();
    let session = session.clone();
    glib::spawn_future_local(async move {
        let root = Scratch::new("workspace-click");
        let first = root.path().join("first");
        let other = root.path().join("other");
        let name = "A & B.markdown";
        std::fs::create_dir_all(first.join("child")).unwrap();
        std::fs::create_dir_all(&other).unwrap();
        std::fs::write(first.join("child").join(name), "one").unwrap();
        std::fs::write(other.join(name), "two").unwrap();
        let sidebar = Sidebar::new("zh-Hans");
        let opened = Rc::new(RefCell::new(Vec::new()));
        let log = opened.clone();
        sidebar.set_open_handler(move |path| log.borrow_mut().push(path.clone()));
        sidebar.set_workspace_root(Some(first.clone()));
        let window = gtk::Window::builder()
            .default_width(400)
            .default_height(520)
            .child(&sidebar.root)
            .build();
        window.present();
        let pointer = Pointer::open(&gtk::gdk::Display::default().unwrap()).unwrap();
        pause(500).await;
        let view = tree(&sidebar);
        click(&pointer, &view, "0").await;
        if !view.row_expanded(&gtk::TreePath::from_string("0").unwrap()) || !opened.borrow().is_empty() {
            return session.fail("single click should expand the folder only");
        }
        click(&pointer, &view, "0:0").await;
        sidebar.set_workspace_root(Some(other.clone()));
        pause(400).await;
        click(&pointer, &view, "0").await;
        let search = find_all_of_type(&sidebar.root, gtk::SearchEntry::static_type())
            .into_iter()
            .find(|w| w.is_mapped())
            .unwrap()
            .downcast::<gtk::SearchEntry>()
            .unwrap();
        search.set_text("A & B");
        pause(900).await;
        click(&pointer, &tree(&sidebar), "0").await;
        if *opened.borrow()
            != vec![
                first.join("child").join(name),
                other.join(name),
                other.join(name),
            ]
        {
            return session.fail(format!("unexpected opens: {:?}", opened.borrow()));
        }
        window.close();
        session.finish(Ok(()));
    });
}
