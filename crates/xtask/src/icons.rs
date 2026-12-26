//! `icon-theme.cache`: GTK's list of the icons in a theme. Without it, GTK reads every folder of the theme when a program starts.
//! The format is described in GTK's `docs/iconcache.txt`; all numbers are big-endian.
use std::collections::BTreeMap;

const SUFFIXES: [(&str, u16); 3] = [(".xpm", 1), (".svg", 2), (".png", 4)];
const BUCKETS: usize = 1031;
const NOTHING: u32 = u32::MAX;

fn hash(name: &str) -> usize {
    let mut letters = name.bytes().map(|b| b as i8 as u32);
    let first = letters.next().unwrap_or(0);
    letters.fold(first, |h, b| (h << 5).wrapping_sub(h).wrapping_add(b)) as usize
}
/// `paths` lie below the theme's folder, such as `16x16/actions/go-next.png`.
pub fn cache<'a>(paths: impl Iterator<Item = &'a str>) -> Vec<u8> {
    // Each name with its folders, and which kinds of picture are there.
    let (mut folders, mut icons) = (BTreeMap::<&str, u32>::new(), BTreeMap::<&str, BTreeMap<&str, u16>>::new());
    for p in paths {
        let Some((folder, file)) = p.rsplit_once('/') else { continue };
        let Some((name, flag)) = SUFFIXES.iter().find_map(|(s, f)| Some((file.strip_suffix(s)?, *f))) else { continue };
        folders.insert(folder, 0);
        *icons.entry(name).or_default().entry(folder).or_default() |= flag;
    }
    for (n, at) in folders.values_mut().enumerate() { *at = n as u32; }
    let mut out = vec![0, 1, 0, 0, 0, 0, 0, 12];
    out.extend([0; 4]);
    let put = |out: &mut Vec<u8>, at: usize, v: u32| out[at..at + 4].copy_from_slice(&v.to_be_bytes());
    let text = |out: &mut Vec<u8>, t: &str| { let at = out.len() as u32; out.extend(t.bytes()); out.push(0); while !out.len().is_multiple_of(4) { out.push(0); } at };
    out.extend((BUCKETS as u32).to_be_bytes());
    // Where the next icon of the same bucket is to be noted.
    let mut last: Vec<usize> = (0..BUCKETS).map(|n| 16 + 4 * n).collect();
    for _ in 0..BUCKETS { out.extend(NOTHING.to_be_bytes()); }
    for (name, found) in &icons {
        let (bucket, at) = (hash(name) % BUCKETS, out.len());
        put(&mut out, last[bucket], at as u32);
        last[bucket] = at;
        out.extend(NOTHING.to_be_bytes()); out.extend([0; 8]);
        let named = text(&mut out, name);
        put(&mut out, at + 4, named);
        let images = out.len() as u32;
        put(&mut out, at + 8, images);
        out.extend((found.len() as u32).to_be_bytes());
        for (folder, flags) in found { out.extend((folders[folder] as u16).to_be_bytes()); out.extend(flags.to_be_bytes()); out.extend([0; 4]); }
    }
    let list = out.len();
    put(&mut out, 8, list as u32);
    out.extend((folders.len() as u32).to_be_bytes());
    out.resize(out.len() + 4 * folders.len(), 0);
    for (n, f) in folders.keys().enumerate() { let at = text(&mut out, f); put(&mut out, list + 4 + 4 * n, at); }
    out
}

#[cfg(test)]
mod tests {
    /// Looks a name up as GTK does.
    fn find(c: &[u8], name: &str) -> Vec<(String, u16)> {
        let n = |at: usize| u32::from_be_bytes(c[at..at + 4].try_into().unwrap()) as usize;
        let short = |at: usize| u16::from_be_bytes(c[at..at + 2].try_into().unwrap());
        let text = |at: usize| String::from_utf8(c[at..].iter().copied().take_while(|b| *b != 0).collect()).unwrap();
        let (table, folders) = (n(4), n(8));
        let mut at = n(table + 4 + 4 * (super::hash(name) % n(table)));
        while at != u32::MAX as usize {
            if text(n(at + 4)) == name { let l = n(at + 8); return (0..n(l)).map(|i| l + 4 + 8 * i).map(|i| (text(n(folders + 4 + 4 * short(i) as usize)), short(i + 2))).collect(); }
            at = n(at);
        }
        vec![]
    }
    #[test]
    fn finds_every_icon_in_its_folders() {
        let c = super::cache(["16x16/a/go.png", "16x16/a/go.svg", "scalable/b/go.svg", "scalable/b/stop-symbolic.svg", "index.theme", "scalable/b/read.me"].into_iter());
        assert_eq!(c[..4], [0, 1, 0, 0]);
        assert_eq!(find(&c, "go"), [("16x16/a".into(), 6), ("scalable/b".into(), 2)]);
        assert_eq!(find(&c, "stop-symbolic"), [("scalable/b".into(), 2)]);
        assert!(find(&c, "read").is_empty() && find(&c, "index").is_empty());
    }
    #[test]
    fn icons_that_share_a_bucket_are_all_found() {
        let names: Vec<String> = (0..5000).map(|n| format!("f/icon{n}.svg")).collect();
        let c = super::cache(names.iter().map(String::as_str));
        for n in 0..5000 { assert_eq!(find(&c, &format!("icon{n}")).len(), 1, "icon{n}"); }
    }
    #[test]
    fn hashes_as_gtk_does() { assert_eq!((super::hash("ab"), super::hash("")), (97 * 31 + 98, 0)); }
}
