//! System monitor: the kernel's own process table, and what each process may do.
use super::Desktop;
use crate::dom::{self, Build, button, el};
use std::{cell::Cell, rc::Rc};
use usi::{Access, Pid, ProcInfo, Req, Signal};
use wasm_bindgen_futures::spawn_local;
use web_sys::{Event, HtmlElement};

struct Monitor { desk: Rc<Desktop>, body: HtmlElement, detail: HtmlElement, summary: HtmlElement, rows: dom::Scope, selected: Cell<Option<Pid>> }

pub fn open(desk: &Rc<Desktop>) {
    let win = desk.wm.open("monitor", "System Monitor", (720.0, 420.0));
    let (end, kill, readonly) = (button("", "End"), button("", "Force stop"), button("", "Make read-only"));
    end.set_title("Asks the program to stop"); kill.set_title("Stops the program at once; it cannot save anything"); readonly.set_title("Takes away permission to change files");
    let summary = el("span", "status").attr("role", "status");
    let head = el("tr", "").with(&["PID", "Program", "State", "Memory", "Running", "System calls", "Files"].map(|t| el("th", "").attr("scope", "col").text(t)).each_ref().map(|e| e as &HtmlElement));
    let body = el("tbody", "");
    let table = el("table", "processes").with(&[&el("thead", "").with(&[&head]), &body]);
    let detail = el("div", "detail");
    win.body.clone().with(&[&el("div", "toolbar").with(&[&end, &kill, &readonly, &el("span", "gap"), &summary]), &el("div", "scroll").with(&[&table]), &detail]);
    let m = Rc::new(Monitor { desk: desk.clone(), body, detail, summary, rows: dom::Scope::default(), selected: Cell::default() });
    let on = |e: &HtmlElement, f: fn(&Rc<Monitor>, Pid)| { let m = Rc::downgrade(&m); win.scope.click(e, move || if let Some(m) = m.upgrade() { match m.selected.get() { Some(p) => f(&m, p), None => m.desk.notify("Select a program first.", false) } }); };
    on(&end, |m, p| m.signal(p, Signal::Term));
    on(&kill, |m, p| m.signal(p, Signal::Kill));
    on(&readonly, |m, pid| {
        let Some(p) = m.desk.client.processes.borrow().iter().find(|p| p.pid == pid).cloned() else { return };
        let m = m.clone();
        spawn_local(async move { let g = p.grants.into_iter().map(|g| usi::Grant { access: Access::ReadOnly, ..g }).collect(); if let Err(e) = m.desk.client.set_grants(pid, g).await { m.desk.notify(&format!("Changing access failed: {e}"), true); } });
    });
    let w = Rc::downgrade(&m);
    win.keep(desk.client.subscribe(move || if let Some(m) = w.upgrade() { m.draw() }));
    let (w, v) = (Rc::downgrade(&m), win.clone());
    win.keep(desk.every(1000.0, move || if let Some(m) = w.upgrade() && v.visible() { m.refresh() }));
    m.draw(); m.refresh();
    win.keep(m);
}
fn duration(ms: f64) -> String { let s = (ms / 1000.0).max(0.0) as u64; if s < 60 { format!("{s} s") } else if s < 3600 { format!("{}:{:02}", s / 60, s % 60) } else { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } }
impl Monitor {
    fn refresh(self: &Rc<Self>) { let m = self.clone(); spawn_local(async move { if let Ok(p) = m.desk.client.call(Req::Ps).await.and_then(usi::Val::procs) { *m.desk.client.processes.borrow_mut() = p; m.draw(); } }); }
    fn signal(self: &Rc<Self>, pid: Pid, signal: Signal) { let m = self.clone(); spawn_local(async move { if let Err(e) = m.desk.client.call(Req::Kill { pid, signal }).await { m.desk.notify(&format!("Stopping process {pid} failed: {e}"), true); } m.refresh(); }); }
    fn draw(self: &Rc<Self>) {
        let procs = self.desk.client.processes.borrow().clone();
        let mut shown: Vec<&ProcInfo> = procs.iter().filter(|p| p.pid != 1).collect();
        // Running programs first, then the most recently ended.
        shown.sort_by_key(|p| (p.status.is_some(), if p.status.is_some() { -(p.pid as i64) } else { p.pid as i64 }));
        if !shown.iter().any(|p| Some(p.pid) == self.selected.get()) { self.selected.set(None); }
        self.rows.clear();
        dom::empty(&self.body);
        let now = js_sys::Date::now();
        for p in &shown {
            let state = match &p.status { None => "running".into(), Some(s) => s.signal.map_or(format!("ended ({})", s.code), |s| format!("stopped ({})", s.name())) };
            let cells = [p.pid.to_string(), p.argv.join(" "), state, if p.memory_bytes == 0 { "—".into() } else { dom::size_text(p.memory_bytes) }, duration(p.ended_ms.unwrap_or(now) - p.started_ms), p.syscalls.to_string(), p.open_fds.to_string()];
            let row = el("tr", "").attr("data-pid", &p.pid.to_string()).attr("tabindex", "0").attr("aria-selected", if self.selected.get() == Some(p.pid) { "true" } else { "false" }).with(&cells.map(|c| el("td", "").text(&c)).each_ref().map(|e| e as &HtmlElement));
            let (m, pid) = (Rc::downgrade(self), p.pid);
            let pick = move || if let Some(m) = m.upgrade() { m.selected.set(Some(pid)); m.draw() };
            self.rows.click(&row, pick.clone());
            self.rows.on(&row, "focus", { let s = self.selected.get(); move |_: Event| if s != Some(pid) { pick() } });
            self.body.append_child(&row).ok();
        }
        let running = shown.iter().filter(|p| p.status.is_none());
        self.summary.set_text_content(Some(&format!("{} running, {} of program memory", running.clone().count(), dom::size_text(running.map(|p| p.memory_bytes).sum()))));
        self.detail.set_text_content(Some(&match shown.iter().find(|p| Some(p.pid) == self.selected.get()) {
            Some(p) => format!("Started by process {} in {}. May change: {}. May read: {}.{}", p.ppid, p.cwd, list(p, Access::ReadWrite), list(p, Access::ReadOnly), if p.threads > 1 { format!(" {} threads.", p.threads) } else { String::new() }),
            None => "Memory is the size of each program's own WASM memory. Browsers do not report processor use.".into(),
        }));
    }
}
fn list(p: &ProcInfo, a: Access) -> String { let v: Vec<&str> = p.grants.iter().filter(|g| g.access == a).map(|g| g.path.as_str()).collect(); if v.is_empty() { if a == Access::ReadWrite { "nothing".into() } else { "nothing else".into() } } else { v.join(", ") } }
