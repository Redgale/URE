//! Places of the desktop's icons, in columns from the left. A place is (column, row).
use std::collections::{BTreeMap, HashSet};

pub type Place = (i32, i32);
pub type Places = BTreeMap<String, Place>;

/// A place for every name: the saved one if it is on the screen and nobody else's, otherwise the next free one.
/// `size` is (rows, columns). What does not fit continues to the right.
pub fn arrange(names: &[String], saved: &Places, (rows, columns): (i32, i32)) -> Places {
    let rows = rows.max(1);
    let (mut out, mut used) = (Places::new(), HashSet::new());
    for n in names { if let Some(p) = saved.get(n) && (0..columns).contains(&p.0) && (0..rows).contains(&p.1) && used.insert(*p) { out.insert(n.clone(), *p); } }
    let mut free = (0..).map(|i| (i / rows, i % rows));
    for n in names { if !out.contains_key(n) { let p = free.find(|p| used.insert(*p)).expect("columns never end"); out.insert(n.clone(), p); } }
    out
}
/// Moves some icons by a distance. Each lands on the nearest place that is free.
pub fn drop_at(now: &Places, moved: &[String], by: Place, (rows, columns): (i32, i32)) -> Places {
    let mut out: Places = now.iter().filter(|(n, _)| !moved.contains(n)).map(|(n, p)| (n.clone(), *p)).collect();
    let mut used: HashSet<Place> = out.values().copied().collect();
    let (rows, columns) = (rows.max(1), columns.max(1).max(now.values().map(|p| p.0 + 1).max().unwrap_or(1)));
    for n in moved {
        let Some(p) = now.get(n) else { continue };
        let want = ((p.0 + by.0).clamp(0, columns - 1), (p.1 + by.1).clamp(0, rows - 1));
        let best = (0..columns).flat_map(|c| (0..rows).map(move |r| (c, r))).filter(|p| !used.contains(p)).min_by_key(|p| ((p.0 - want.0).pow(2) + (p.1 - want.1).pow(2), p.0, p.1)).unwrap_or((columns, 0));
        used.insert(best); out.insert(n.clone(), best);
    }
    out
}
