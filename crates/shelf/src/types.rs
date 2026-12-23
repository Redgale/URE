//! What kind of file something is, from its ending and the start of its contents.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FileType { pub mime: &'static str, pub label: &'static str, /** A name that `dom::icon` knows. */ pub icon: &'static str, /** Makes sense in a text editor. */ pub text: bool }
const fn t(mime: &'static str, label: &'static str, icon: &'static str, text: bool) -> FileType { FileType { mime, label, icon, text } }

pub const FOLDER: FileType = t("inode/directory", "Folder", "folder", false);
const PROGRAM: FileType = t("application/wasm", "Program (WebAssembly)", "program", false);
impl FileType {
    /// Whether it can be started: by itself, or as the source code of a language that runs without compiling.
    pub fn runs(&self) -> bool { matches!(self.icon, "program" | "script") || !self.interpreter().is_empty() }
    /// The program that runs such source code, or a jar, with what it needs to be told.
    pub fn interpreter(&self) -> &'static [&'static str] { match self.mime { "text/x-python" => &["/usr/bin/python3"], "text/javascript" | "text/x-typescript" => &["/usr/bin/js"], "application/java-archive" => &["/usr/bin/java", "-jar"], _ => &[] } }
    /// Whether URE can unpack it: jars are ZIP archives too.
    pub fn unpacks(&self) -> bool { matches!(self.mime, "application/zip" | "application/java-archive") }
}
const SCRIPT: FileType = t("text/x-shellscript", "Script", "script", true);
const PLAIN: FileType = t("text/plain", "Text", "text", true);
const UNKNOWN: FileType = t("application/octet-stream", "Unknown file", "file", false);
const PNG: FileType = t("image/png", "PNG picture", "image", false);
const JPEG: FileType = t("image/jpeg", "JPEG picture", "image", false);
const GIF: FileType = t("image/gif", "GIF picture", "image", false);
const ZIP: FileType = t("application/zip", "ZIP archive", "archive", false);

const ENDINGS: &[(&str, FileType)] = &[
    ("txt", PLAIN), ("text", PLAIN), ("log", t("text/x-log", "Log", "text", true)), ("md", t("text/markdown", "Markdown text", "text", true)), ("csv", t("text/csv", "Table (CSV)", "text", true)),
    ("desktop", t("application/x-desktop", "Shortcut", "shortcut", true)), ("urepkg", t("application/x-urepkg", "URE package", "package", false)),
    ("c", t("text/x-csrc", "C source", "code", true)), ("h", t("text/x-chdr", "C header", "code", true)), ("cc", t("text/x-c++src", "C++ source", "code", true)), ("cpp", t("text/x-c++src", "C++ source", "code", true)), ("cxx", t("text/x-c++src", "C++ source", "code", true)), ("hpp", t("text/x-c++hdr", "C++ header", "code", true)),
    ("js", t("text/javascript", "JavaScript", "code", true)), ("mjs", t("text/javascript", "JavaScript", "code", true)), ("cjs", t("text/javascript", "JavaScript", "code", true)), ("ts", t("text/x-typescript", "TypeScript", "code", true)), ("tsx", t("text/x-typescript", "TypeScript", "code", true)), ("jsx", t("text/javascript", "JavaScript", "code", true)),
    ("rs", t("text/x-rust", "Rust source", "code", true)), ("py", t("text/x-python", "Python source", "code", true)), ("java", t("text/x-java", "Java source", "code", true)), ("mk", t("text/x-makefile", "Makefile", "code", true)), ("sql", t("application/sql", "SQL", "code", true)),
    ("html", t("text/html", "Web page", "code", true)), ("htm", t("text/html", "Web page", "code", true)), ("css", t("text/css", "Style sheet", "code", true)), ("json", t("application/json", "JSON", "code", true)), ("xml", t("application/xml", "XML", "code", true)), ("toml", t("application/toml", "Settings (TOML)", "code", true)), ("yaml", t("application/yaml", "YAML", "code", true)), ("yml", t("application/yaml", "YAML", "code", true)), ("ini", t("text/x-ini", "Settings", "text", true)), ("conf", t("text/x-ini", "Settings", "text", true)),
    ("sh", SCRIPT), ("bash", SCRIPT), ("wasm", PROGRAM), ("o", t("application/x-object", "Object file", "file", false)), ("a", t("application/x-archive", "Library", "archive", false)),
    ("png", PNG), ("jpg", JPEG), ("jpeg", JPEG), ("gif", GIF), ("webp", t("image/webp", "WebP picture", "image", false)), ("avif", t("image/avif", "AVIF picture", "image", false)), ("bmp", t("image/bmp", "Bitmap picture", "image", false)), ("ico", t("image/x-icon", "Icon", "image", false)), ("svg", t("image/svg+xml", "SVG picture", "image", true)),
    ("zip", ZIP), ("jar", t("application/java-archive", "Java program (JAR)", "program", false)), ("tar", t("application/x-tar", "TAR archive", "archive", false)), ("gz", t("application/gzip", "GZIP archive", "archive", false)), ("tgz", t("application/gzip", "GZIP archive", "archive", false)), ("xz", t("application/x-xz", "XZ archive", "archive", false)), ("bz2", t("application/x-bzip2", "BZIP2 archive", "archive", false)), ("zst", t("application/zstd", "Zstandard archive", "archive", false)), ("7z", t("application/x-7z-compressed", "7-Zip archive", "archive", false)),
    ("db", t("application/vnd.sqlite3", "Database", "database", false)), ("sqlite", t("application/vnd.sqlite3", "Database", "database", false)), ("pdf", t("application/pdf", "PDF document", "file", false)), ("mp3", t("audio/mpeg", "MP3 audio", "audio", false)), ("ogg", t("audio/ogg", "Ogg audio", "audio", false)), ("wav", t("audio/wav", "WAV audio", "audio", false)), ("mp4", t("video/mp4", "MP4 video", "video", false)), ("webm", t("video/webm", "WebM video", "video", false)),
];

/// The part after the last dot. Hidden files such as `.bashrc` have none.
pub fn extension(name: &str) -> &str { match name.rfind('.') { Some(n) if n > 0 => &name[n + 1..], _ => "" } }
/// `head` is the start of the contents; it may be empty when that is not known.
pub fn of(name: &str, head: &[u8]) -> FileType {
    if head.starts_with(b"\0asm") { return PROGRAM; }
    if head.starts_with(b"#!") { return SCRIPT; }
    let e = extension(name).to_lowercase();
    if let Some((_, t)) = ENDINGS.iter().find(|(x, _)| *x == e) { return *t; }
    if matches!(name, "Makefile" | "makefile" | "GNUmakefile") { return t("text/x-makefile", "Makefile", "code", true); }
    match head { h if h.starts_with(b"\x89PNG") => PNG, h if h.starts_with(b"\xff\xd8\xff") => JPEG, h if h.starts_with(b"GIF8") => GIF, h if h.starts_with(b"PK\x03\x04") => ZIP, h if h.starts_with(b"SQLite format 3") => t("application/vnd.sqlite3", "Database", "database", false),
        h if h.contains(&0) || std::str::from_utf8(h).is_err_and(|e| e.error_len().is_some()) => UNKNOWN, [] => t("application/octet-stream", "File", "file", false), _ => PLAIN }
}
/// A type by its name, for lists of associations.
pub fn by_mime(mime: &str) -> Option<FileType> { ENDINGS.iter().map(|e| e.1).find(|t| t.mime == mime) }
