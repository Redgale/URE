//! Asks the desktop for files (ADR 0024) and prints what the user chose, a line "chose PATH" each, or "nothing".
//! Arguments: open, many, save or folder, then `owned` to ask for a window of its own first.
use ure_sys::{ChooseKind, Choosing, window::Window};

fn main() -> Result<(), ure_sys::Error> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mode = args.first().map_or("open", |s| s.as_str());
    let window = if args.iter().any(|a| a == "owned") { Some(Window::open("Asking", 300, 120)?) } else { None };
    let kind = match mode { "many" => ChooseKind::OpenMany, "save" => ChooseKind::Save, "folder" => ChooseKind::Folder, _ => ChooseKind::Open };
    let filters = if matches!(kind, ChooseKind::Open | ChooseKind::OpenMany) { vec![("Java".into(), vec!["*.java".into()]), ("All files".into(), vec!["*".into()])] } else { vec![] };
    let paths = ure_sys::choose(Choosing { kind, title: format!("Choose ({mode})"), folder: "/home/user/pickme".into(), name: "new.txt".into(), filters, owner: window.as_ref().map(Window::fd) })?;
    if paths.is_empty() { println!("nothing"); }
    for p in paths { println!("chose {p}"); }
    Ok(())
}
