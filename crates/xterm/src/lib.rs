//! What the options of `xterm` ask for. The rest of them changes how that terminal looks, which here is the desktop's affair.
#[derive(Debug, Default, PartialEq)]
pub struct Asked { /** Empty: the shell. */ pub argv: Vec<String>, pub title: Option<String>, pub hold: bool, pub version: bool }

/// These have a value that has no meaning here.
const VALUES: [&str; 36] = ["-ah", "-b", "-baudrate", "-bd", "-bg", "-background", "-bw", "-cc", "-class", "-cr", "-display", "-fa", "-fb", "-fd", "-fg", "-foreground", "-fi", "-fn", "-font", "-fs", "-fw", "-g", "-geometry", "-into", "-kt", "-lc", "-ms", "-name", "-sl", "-ti", "-tm", "-tn", "-w", "-xrm", "-nb", "-ie"];

pub fn asked(args: &[String]) -> Result<Asked, String> {
    let (mut a, mut all) = (Asked::default(), args.iter());
    while let Some(o) = all.next() {
        let mut value = || all.next().cloned().ok_or(format!("option {o} requires a value"));
        match o.as_str() {
            "-e" => {
                a.argv = all.cloned().collect();
                if a.argv.is_empty() { return Err("option -e requires a command".into()); }
                // One argument with spaces is a line for the shell.
                if let [line] = &a.argv[..] && line.contains(char::is_whitespace) { a.argv = ["/bin/sh", "-c", line].map(String::from).into(); }
                break;
            }
            "-T" | "-title" => a.title = Some(value()?),
            // The window's name serves as its title.
            "-n" => { let n = value()?; a.title.get_or_insert(n); }
            "-hold" => a.hold = true,
            "+hold" => a.hold = false,
            "-v" | "-version" => a.version = true,
            v if VALUES.contains(&v) => { value()?; }
            v if v.starts_with(['-', '+']) => {}
            v => return Err(format!("bad command line option \"{v}\"")),
        }
    }
    Ok(a)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn of(s: &[&str]) -> Result<Asked, String> { asked(&s.iter().map(|s| s.to_string()).collect::<Vec<_>>()) }
    fn argv(s: &[&str]) -> Vec<String> { of(s).unwrap().argv }

    #[test] fn commands() {
        assert_eq!(argv(&["-e", "vi", "-e", "a b"]), ["vi", "-e", "a b"], "all that follows is the command's");
        assert_eq!(argv(&["-geometry", "80x24+0+0", "-fg", "red", "-sb", "+ls", "-e", "/bin/sh /tmp/run.sh"]), ["/bin/sh", "-c", "/bin/sh /tmp/run.sh"], "as Geany does it");
        assert_eq!(argv(&["-e", "top"]), ["top"]); assert_eq!(of(&[]), Ok(Asked::default()));
    }
    #[test] fn titles_and_holding() {
        let a = of(&["-hold", "-title", "My run", "-n", "icon", "-e", "make"]).unwrap(); assert_eq!((a.title.as_deref(), a.hold), (Some("My run"), true)); assert_eq!(of(&["-n", "icon"]).unwrap().title.as_deref(), Some("icon"));
    }
    #[test] fn mistakes() { for bad in [&["-e"] as &[&str], &["-T"], &["-fg"], &["top"]] { assert!(of(bad).is_err(), "{bad:?}"); } }
}
