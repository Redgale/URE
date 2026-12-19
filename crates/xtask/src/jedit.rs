//! jEdit for URE: the release that jEdit's project publishes, with the Console and ErrorList plugins, to build from
//! jEdit. It is Java bytecode, so URE's Java runs it unchanged (ADR 0021).
use crate::{Res, packages::{Files, Source, add, fetch}};
use pkg::Manifest;
use std::fs;

/// The release's archive for any system (`noarch`), from jEdit's own release folder. Its `jedit.jar` is that of the project's `.deb`.
const JEDIT: Source = Source { url: "https://downloads.sourceforge.net/project/jedit/jedit/5.7.0/jedit-5.7.0-noarch-1sao.tgz", sha256: "cee72bebf7c6e4ed63ad152e4038cdcc1cabfda5709fd61555952b758b4e92f9" };
const CONSOLE: Source = Source { url: "https://downloads.sourceforge.net/project/jedit-plugins/Console/5.1.4/Console-5.1.4-bin.tgz", sha256: "dddc53fdc6e436548f6020a41b28474dd646231ade6cdb1e7dc049b266a4a31e" };
const ERRORLIST: Source = Source { url: "https://downloads.sourceforge.net/project/jedit-plugins/ErrorList/2.4.0/ErrorList-2.4.0-bin.tgz", sha256: "7290841e92e797656aeb110e36c918e363d1a2f453350f1d3fa525970ae526a9" };
const HOME: &str = "/usr/share/jEdit";
/// jEdit's own `jedit` script, without its search for a JVM: URE's is `java`.
const SCRIPT: &str = "#!/bin/sh\n# Runs jEdit, as the script of jEdit's release does.\nexec java -Dawt.useSystemAAFontSettings=on -Dswing.aatext=true -jar /usr/share/jEdit/jedit.jar -reuseview \"$@\"\n";
/// The release's shortcut, with an icon that URE's menu has.
const SHORTCUT: &str = "[Desktop Entry]
Type=Application
Name=jEdit
GenericName=Programmer's Text Editor
Comment=Programmer's Text Editor
Exec=jedit %F
Icon=code
Categories=Development;TextEditor;
Keywords=Code;Editor;Programming;
";

pub fn jedit() -> Res<(Manifest, Files)> {
    let release = fetch(&JEDIT)?.join("usr/share/jedit-5.7.0");
    let mut f = vec![];
    // doc/api is jEdit's API for plugin writers, 25 MB that its help does not use.
    add(&mut f, &release, HOME, &|p| !p.starts_with("doc/api/"))?;
    for (s, jar) in [(&CONSOLE, "Console.jar"), (&ERRORLIST, "ErrorList.jar")] { f.push((format!("{HOME}/jars/{jar}"), fs::read(fetch(s)?.join(jar))?)); }
    f.push(("/usr/bin/jedit".into(), SCRIPT.into()));
    f.push(("/usr/share/applications/jedit.desktop".into(), SHORTCUT.into()));
    for n in ["COPYING.txt", "COPYING.DOC.txt", "COPYING.PLUGINS.txt", "Apache.LICENSE.txt", "README.txt"] { f.push((format!("/usr/share/licenses/jedit/{n}"), fs::read(release.join("doc").join(n))?)); }
    Ok((Manifest {
        name: "jedit".into(), version: "5.7.0".into(), title: "jEdit 5.7.0".into(),
        description: "jEdit, the programmer's text editor, as its project releases it, with the Console 5.1.4 and ErrorList 2.4.0 plugins to run commands and builds from jEdit. Needs the java package. Plugins cannot be downloaded: programs in URE have no network.".into(),
        // jEdit and its plugins; the user's guide; BeanShell and ASM, which jedit.jar contains.
        license: "GPL-2.0-or-later AND GFDL-1.1-or-later AND (SPL-1.0 OR LGPL-2.1-or-later) AND LGPL-2.1-or-later".into(),
        homepage: "https://www.jedit.org/".into(), ..Manifest::default()
    }, f))
}
