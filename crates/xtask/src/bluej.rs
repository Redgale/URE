//! BlueJ for URE: the release that BlueJ's project publishes for any system (its generic installer), unpacked as its installer
//! unpacks it. It is Java bytecode on JavaFX, so URE's Java and JavaFX run it unchanged; it runs the user's classes in a second Java
//! that it debugs over JDWP (ADR 0028), and shows their documentation in a `WebView` (ADR 0029).
use crate::{Res, root, packages::{Files, Source, add, download}};
use pkg::Manifest;
use std::{fs, process::Command};

/// The generic installer: a jar holding `bluej-dist.jar`, which is what it installs.
const BLUEJ: Source = Source { url: "https://github.com/k-pet-group/BlueJ-Greenfoot/releases/download/BLUEJ-RELEASE-6.0.1/BlueJ-generic-6.0.1.jar", sha256: "43727fe3ce0db23f67d35f450a9f95801ff557ef935698be86b8a236622c45c6" };
const HOME: &str = "/usr/share/bluej";
/// What the installer writes as `bluej` for Linux (its `installer.props`), with URE's Java and JavaFX: BlueJ's boot class finds
/// JavaFX's jars by `-javafxpath`, and starts the rest of BlueJ, and the user's programs, with them.
const SCRIPT: &str = "#!/bin/sh\n# Runs BlueJ, as the script that BlueJ's installer writes for Linux does.\nJAVAFXPATH=/usr/share/openjfx\nJAVAFX_CP=$JAVAFXPATH/lib/javafx.base.jar:$JAVAFXPATH/lib/javafx.controls.jar:$JAVAFXPATH/lib/javafx.fxml.jar:$JAVAFXPATH/lib/javafx.graphics.jar:$JAVAFXPATH/lib/javafx.media.jar:$JAVAFXPATH/lib/javafx.properties.jar:$JAVAFXPATH/lib/javafx.swing.jar:$JAVAFXPATH/lib/javafx.web.jar\nexec java -Dhttps.protocols=TLSv1,TLSv1.1,TLSv1.2 -Dawt.useSystemAAFontSettings=on -cp /usr/share/bluej/lib/boot.jar:$JAVAFX_CP bluej.Boot -javafxpath=$JAVAFXPATH \"$@\"\n";
/// The shortcut of BlueJ's Debian package, with an icon that URE's menu has.
const SHORTCUT: &str = "[Desktop Entry]
Type=Application
Name=BlueJ
Comment=A simple powerful Java IDE
Exec=bluej
Icon=code
Categories=Development;
Terminal=false
";

pub fn bluej() -> Res<(Manifest, Files)> {
    let dir = root().join("target/bluej");
    fs::remove_dir_all(&dir).ok();
    let dist = dir.join("dist");
    fs::create_dir_all(&dist)?;
    // A jar is a zip: the installer's, then the one inside it.
    crate::run(Command::new("unzip").arg("-q").arg(download(BLUEJ.url, BLUEJ.sha256)?).arg("bluej-dist.jar").arg("-d").arg(&dir))?;
    crate::run(Command::new("unzip").arg("-q").arg(dir.join("bluej-dist.jar")).arg("-d").arg(&dist))?;
    let mut f = vec![];
    add(&mut f, &dist, HOME, &|p| !p.starts_with("META-INF/"))?;
    f.push(("/usr/bin/bluej".into(), SCRIPT.into()));
    f.push(("/usr/share/applications/bluej.desktop".into(), SHORTCUT.into()));
    for n in ["LICENSE.txt", "THIRDPARTYLICENSE.txt", "README.TXT"] { f.push((format!("/usr/share/licenses/bluej/{n}"), fs::read(dist.join(n))?)); }
    fs::remove_dir_all(&dir)?;
    Ok((Manifest {
        name: "bluej".into(), version: "6.0.1".into(), title: "BlueJ 6.0.1".into(),
        description: "BlueJ, the Java environment for learning to program, as its project releases it: classes drawn and compiled, objects made and called on the bench, its editor with the classes' documentation, a debugger and a terminal. Needs the java and javafx packages. Its research data and its updates are not sent: programs in URE have no network.".into(),
        // BlueJ, with the Classpath exception; the libraries it bundles are listed in THIRDPARTYLICENSE.txt.
        license: "GPL-2.0-only WITH Classpath-exception-2.0".into(),
        homepage: "https://www.bluej.org/".into(), ..Manifest::default()
    }, f))
}
