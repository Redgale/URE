//! What a desktop knows about files, without a browser or file access: `.desktop` shortcuts, file types, names for copies,
//! sorting, the places of icons, and the trash. Formats follow freedesktop.org, so files work on Linux desktops as well.
pub mod entry;
pub mod grid;
pub mod names;
pub mod trash;
pub mod types;
pub mod web;
