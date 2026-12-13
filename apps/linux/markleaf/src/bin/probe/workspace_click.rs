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

async fn drag_between(pointer: &Pointer, start: (i32, i32), end: (i32, i32)) {
    pointer.move_to(start.0, start.1);
    pause(100).await;
    pointer.main_button(true);
    for i in 1..=18 {
        pointer.move_to(
            start.0 + (end.0 - start.0) * i / 18,
            start.1 + (end.1 - start.1) * i / 18,
        );
        pause(35).await;
    }
    pause(200).await;
    pointer.main_button(false);
    pause(500).await;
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

async fn choose(pointer: &Pointer, sidebar: &Sidebar, label: &str) -> bool {
    let view = tree(sidebar);
    let (x, y) = root_point(pointer, view.upcast_ref(), 75.0, 215.0).unwrap();
    pointer.move_to(x, y);
    pause(80).await;
    pointer.secondary_button(true);
    pause(80).await;
    pointer.secondary_button(false);
    pause(350).await;
    let Some(item) = find_all_of_type(&sidebar.root, gtk::Label::static_type())
        .into_iter()
        .find(|w| w.is_mapped() && w.downcast_ref::<gtk::Label>().unwrap().text() == label)
    else {
        return false;
    };
    let (x, y) = super::x11::root_center(pointer, &item).unwrap();
    pointer.move_to(x, y);
    pause(120).await;
    pointer.main_button(true);
    pause(80).await;
    pointer.main_button(false);
    pause(400).await;
    true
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
        let settings = Rc::new(RefCell::new(
            markleaf::data::settings::AppSettings::default(),
        ));
        let sidebar = Sidebar::new("zh-Hans", settings.clone());
        let opened = Rc::new(RefCell::new(Vec::new()));
        let log = opened.clone();
        sidebar.set_open_handler(move |path, query| {
            assert!(query.is_none());
            log.borrow_mut().push(path.clone());
        });
        sidebar.set_workspace_root(Some(first.clone()));
        let source = gtk::Label::new(Some("Drag files"));
        source.set_height_request(70);
        let drag = gtk::DragSource::new();
        drag.set_actions(gtk::gdk::DragAction::COPY);
        let incoming = gtk::gio::File::for_path(other.join(name));
        drag.connect_prepare(move |_, _, _| {
            let files = gtk::gdk::FileList::from_array(std::slice::from_ref(&incoming));
            Some(gtk::gdk::ContentProvider::for_value(&files.to_value()))
        });
        source.add_controller(drag);
        let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
        content.append(&sidebar.root);
        content.append(&source);
        let window = gtk::Window::builder()
            .default_width(400)
            .default_height(520)
            .child(&content)
            .build();
        window.present();
        let pointer = Pointer::open(&gtk::gdk::Display::default().unwrap()).unwrap();
        pause(500).await;
        let view = tree(&sidebar);
        click(&pointer, &view, "0").await;
        if !view.row_expanded(&gtk::TreePath::from_string("0").unwrap())
            || !opened.borrow().is_empty()
        {
            return session.fail("single click should expand the folder only");
        }
        click(&pointer, &view, "0:0").await;
        let start = super::x11::root_center(&pointer, source.upcast_ref()).unwrap();
        let end = root_point(&pointer, view.upcast_ref(), 130.0, 12.0).unwrap();
        drag_between(&pointer, start, end).await;
        if std::fs::read_to_string(first.join("child/A & B 2.markdown"))
            .as_deref()
            .ok()
            != Some("two")
            || std::fs::read_to_string(first.join("child").join(name))
                .as_deref()
                .ok()
                != Some("one")
        {
            return session.fail(
                "external drop should import into the folder without overwriting the original",
            );
        }
        let move_root = first.clone();
        let weak = Rc::downgrade(&sidebar);
        sidebar.set_move_entry_handler(move |src, dest| {
            markleaf::workspace::mutation::move_entry(&move_root, src, dest).unwrap();
            weak.upgrade()
                .unwrap()
                .set_workspace_root(Some(move_root.clone()));
        });
        let empty = root_point(&pointer, view.upcast_ref(), 130.0, 230.0).unwrap();
        let row = |path: &str| {
            let rect = view.background_area(Some(&gtk::TreePath::from_string(path).unwrap()), None);
            root_point(
                &pointer,
                view.upcast_ref(),
                130.0,
                f64::from(rect.y() + rect.height() / 2),
            )
            .unwrap()
        };
        drag_between(&pointer, row("0:0"), empty).await;
        if !first.join("A & B 2.markdown").is_file() {
            return session.fail(format!(
                "failed to move to root: {:?}",
                std::fs::read_dir(&first).unwrap().collect::<Vec<_>>()
            ));
        }
        drag_between(&pointer, row("1"), row("0")).await;
        if !first.join("child/A & B 2.markdown").is_file() || opened.borrow().len() != 1 {
            return session.fail(format!(
                "drag into folder failed or opened file: {:?}",
                opened.borrow()
            ));
        }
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
        if !search.text().is_empty() || view.selection().selected().is_none() {
            return session.fail("opening a search result should reveal it and clear the search");
        }
        pause(500).await;
        std::fs::write(other.join("Z.md"), "newer").unwrap();
        std::fs::File::open(other.join(name))
            .unwrap()
            .set_modified(std::time::UNIX_EPOCH + Duration::from_secs(10))
            .unwrap();
        sidebar.set_workspace_root(Some(other.clone()));
        let first_path = || {
            let model = view.model().unwrap();
            model.get::<String>(&model.iter_first().unwrap(), 1)
        };
        if !choose(&pointer, &sidebar, "列表视图").await
            || !settings.borrow().workspace_list_mode
            || first_path() != "Z.md"
        {
            return session.fail("list view should start with the newest document");
        }
        if !choose(&pointer, &sidebar, "按修改时间升序").await || first_path() != name {
            return session.fail("oldest document should be first");
        }
        if !choose(&pointer, &sidebar, "树状视图").await || settings.borrow().workspace_list_mode
        {
            return session.fail("could not restore tree view");
        }
        // 多文件工作区的读取不能占用 GTK 当前回调；切回小工作区后不能覆盖新结果。
        let large = root.path().join("large");
        std::fs::create_dir(&large).unwrap();
        for i in 0..1500 {
            std::fs::hard_link(other.join(name), large.join(format!("test{i}.md"))).unwrap();
        }
        let started = std::time::Instant::now();
        sidebar.set_workspace_root(Some(large.clone()));
        println!(
            "[probe] workspace switch returned in {:?}",
            started.elapsed()
        );
        if view.model().unwrap().iter_n_children(None) != 0 {
            return session
                .fail("workspace scan must not populate rows synchronously or retain old rows");
        }
        let mut ticks = 0;
        while view.model().unwrap().iter_n_children(None) == 0 && ticks < 500 {
            pause(10).await;
            ticks += 1;
        }
        let count = view.model().unwrap().iter_n_children(None);
        println!(
            "[probe] {count} workspace rows visible after {:?}, {ticks} GTK ticks",
            started.elapsed()
        );
        if count != 1500 || ticks == 0 {
            return session.fail("large workspace did not publish the complete tree in one step");
        }
        sidebar.set_workspace_root(Some(first.clone()));
        sidebar.set_workspace_root(Some(large.clone()));
        pause(2).await;
        sidebar.set_workspace_root(Some(first.clone()));
        sidebar.reveal_workspace_path(&first.join("child").join(name));
        for _ in 0..100 {
            if view.selection().selected().is_some() {
                break;
            }
            pause(50).await;
        }
        let selected = view
            .selection()
            .selected()
            .map(|(m, iter)| m.get::<String>(&iter, 1));
        if selected != Some(format!("child/{name}")) {
            return session.fail(format!(
                "lost deferred reveal after changing roots: {selected:?}"
            ));
        }
        // 写入发生在一轮扫描中，必须再扫描并保留展开行和选中项。
        sidebar.set_workspace_root(Some(first.clone()));
        std::fs::write(first.join("late.md"), "late").unwrap();
        sidebar.set_workspace_root(Some(first.clone()));
        for _ in 0..100 {
            if view.model().unwrap().iter_n_children(None) == 2 {
                break;
            }
            pause(50).await;
        }
        if view.model().unwrap().iter_n_children(None) != 2
            || !view.row_expanded(&gtk::TreePath::from_string("0").unwrap())
            || view.selection().selected().is_none()
        {
            return session.fail("refresh lost a pending write, selection or expansion");
        }
        sidebar.set_workspace_root(Some(large));
        pause(2).await;
        sidebar.set_workspace_root(None);
        pause(400).await;
        if view.model().unwrap().iter_n_children(None) != 0 {
            return session.fail("a late scan repopulated a closed workspace");
        }
        window.close();
        session.finish(Ok(()));
    });
}
