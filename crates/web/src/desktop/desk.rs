//! The desktop itself: the folder /home/user/Desktop, shown as icons that stay where they are put.
use super::{Desktop, filemenu, files::DESKTOP, info, launch, menu::{item, line}, settings, view::{Layout, Owner, Shown, View}};
use crate::dom::{self, el};
use std::{cell::Cell, rc::{Rc, Weak}};
use wasm_bindgen_futures::spawn_local;
use web_sys::{Event, KeyboardEvent};

/// Shortcuts that a new desktop starts with, by their names in the menu.
const FIRST: [&str; 5] = ["files", "terminal", "editor", "settings", "trash"];
pub struct Desk { desk: Weak<Desktop>, pub view: Rc<View>, loading: Cell<bool>, again: Cell<bool> }

impl Desk {
    pub fn new(d: &Rc<Desktop>) -> Rc<Desk> {
        use dom::Build;
        let view = View::new(d, el("div", "").attr("aria-label", "Desktop").attr("data-drop", DESKTOP), Layout::Desktop);
        *view.saved.borrow_mut() = d.config.borrow().icons.clone();
        let k = Rc::new(Desk { desk: Rc::downgrade(d), view, loading: Cell::default(), again: Cell::default() });
        let o: Rc<dyn Owner> = k.clone();
        k.view.own(Rc::downgrade(&o));
        { let v = k.view.clone(); d.scope.on(&dom::window(), "resize", move |_: Event| if !v.busy() { v.draw() }); }
        k
    }
    pub async fn start(self: &Rc<Self>) {
        let Some(d) = self.desk.upgrade() else { return };
        super::ops::mkdirs(&d, DESKTOP).await.ok();
        if !d.config.borrow().seeded {
            let apps = launch::apps(&d).await;
            for id in FIRST { if let Some(a) = apps.iter().find(|a| a.id == id) && !super::ops::exists(&d, &format!("{DESKTOP}/{}.desktop", a.name)).await { let mut e = a.entry.clone(); e.set("NoDisplay", None); launch::save_entry(&d, &e, DESKTOP, &a.name).await; } }
            d.config.borrow_mut().seeded = true;
            d.save_config();
        }
        self.reload();
    }
    pub fn reload(self: &Rc<Self>) {
        // A change while reading may have been missed, so read once more afterwards.
        if self.loading.replace(true) { self.again.set(true); return; }
        let Some(d) = self.desk.upgrade() else { return };
        let k = self.clone();
        spawn_local(async move {
            if let Ok(mut l) = info::read(&d, DESKTOP).await {
                l.retain(|s| !s.item.name.starts_with('.'));
                l.sort_by(|a, b| shelf::names::compare(&a.item, &b.item, shelf::names::SortKey::Name, false));
                info::complete(&d, &mut l, true).await;
                k.view.show(l.clone());
                if info::complete(&d, &mut l, false).await { k.view.show(l); }
            }
            k.loading.set(false);
            if k.again.take() { k.reload(); }
        });
    }
}
impl Owner for Desk {
    fn activate(&self, items: Vec<Shown>) { if let Some(d) = self.desk.upgrade() { spawn_local(async move { for i in items { launch::open_path(&d, &i.path).await; } }); } }
    fn menu(&self, at: (f64, f64)) {
        let Some(d) = self.desk.upgrade() else { return };
        let more = vec![item("icons", "Arrange icons", "", { let v = self.view.clone(); move || v.arrange() }), item("settings", "Settings", "", { let d = d.clone(); move || settings::open(&d) }), line()];
        filemenu::show(&d, &self.view, DESKTOP, at, more);
    }
    fn renamed(&self, s: Shown, name: String) {
        let (Some(d), v) = (self.desk.upgrade(), self.view.clone()) else { return };
        spawn_local(async move { if !s.known.shortcut { v.forget_places_of(&s.item.name, &name); v.select_new(vec![name.clone()]); } filemenu::renamed(&d, &s, name).await; });
    }
    fn key(&self, e: &KeyboardEvent) -> bool {
        let Some(d) = self.desk.upgrade() else { return false };
        if e.key() == "F5" { d.files_changed(); return true; }
        filemenu::key(&d, &self.view, DESKTOP, e)
    }
    fn moved(&self) { if let Some(d) = self.desk.upgrade() { d.config.borrow_mut().icons = self.view.saved.borrow().clone(); d.save_config(); } }
}
