//! Exact loaded-history reply graph, independent of rendering and network access.
use std::collections::{HashMap, HashSet};
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Key {
    pub chat: String,
    pub id: String,
}
pub fn index(
    rows: impl IntoIterator<Item = (Key, Option<Key>)>,
) -> (HashMap<Key, Vec<Key>>, HashMap<Key, Key>) {
    let rows: Vec<_> = rows.into_iter().collect();
    let known: HashSet<_> = rows.iter().map(|(key, _)| key.clone()).collect();
    let mut replies: HashMap<Key, Vec<Key>> = HashMap::new();
    let mut parents = HashMap::new();
    for (key, parent) in rows {
        if let Some(parent) = parent
            && parent != key
            && known.contains(&parent)
            && !parents.contains_key(&key)
        {
            replies.entry(parent.clone()).or_default().push(key.clone());
            parents.insert(key, parent);
        }
    }
    (replies, parents)
}
pub fn chain(root: &Key, parents: &HashMap<Key, Key>) -> HashSet<Key> {
    let mut out = HashSet::from([root.clone()]);
    loop {
        let before = out.len();
        for (child, parent) in parents {
            if out.contains(parent) {
                out.insert(child.clone());
            }
        }
        if before == out.len() {
            return out;
        }
    }
}
/// Every message joined to `from` by loaded replies, in either direction.
pub fn connected(
    from: &Key,
    replies: &HashMap<Key, Vec<Key>>,
    parents: &HashMap<Key, Key>,
) -> HashSet<Key> {
    let mut out = HashSet::new();
    let mut open = vec![from];
    while let Some(key) = open.pop() {
        if out.insert(key.clone()) {
            open.extend(parents.get(key));
            open.extend(replies.get(key).into_iter().flatten());
        }
    }
    out
}
/// Roots of every loaded thread (a message with replies and no parent),
/// oldest first by `rank`, ties broken by id so the order is stable.
pub fn thread_roots<R: Ord>(
    replies: &HashMap<Key, Vec<Key>>,
    parents: &HashMap<Key, Key>,
    rank: impl Fn(&Key) -> R,
) -> Vec<Key> {
    let mut roots: Vec<_> = replies
        .iter()
        .filter(|(key, children)| !children.is_empty() && !parents.contains_key(*key))
        .map(|(key, _)| key.clone())
        .collect();
    roots.sort_by(|a, b| {
        rank(a)
            .cmp(&rank(b))
            .then_with(|| a.chat.cmp(&b.chat))
            .then_with(|| a.id.cmp(&b.id))
    });
    roots
}
/// The root `delta` places from `current`, or `None` at either end (no
/// wrap-around) or when `current` is not a listed root.
pub fn neighbour(roots: &[Key], current: &Key, delta: isize) -> Option<Key> {
    let at = roots.iter().position(|r| r == current)?;
    roots.get(at.checked_add_signed(delta)?).cloned()
}
#[cfg(test)]
mod tests {
    use super::*;
    fn k(c: &str, i: &str) -> Key {
        Key {
            chat: c.into(),
            id: i.into(),
        }
    }
    #[test]
    fn exact_chat_not_id_alone() {
        let a = k("a", "1");
        let b = k("b", "1");
        let c = k("a", "2");
        let (r, p) = index([
            (a.clone(), None),
            (b.clone(), None),
            (c.clone(), Some(b.clone())),
            (c, Some(b.clone())),
        ]);
        assert!(!r.contains_key(&a));
        assert_eq!(r[&b].len(), 1);
        assert_eq!(p.len(), 1);
    }
    #[test]
    fn unloaded_and_self_parent_are_not_counted() {
        let a = k("a", "1");
        let (r, p) = index([(a.clone(), Some(a)), (k("a", "2"), Some(k("missing", "1")))]);
        assert!(r.is_empty());
        assert!(p.is_empty());
    }
    #[test]
    fn a_thread_is_found_whole_from_any_of_its_messages() {
        let key = |i: usize| k("a", &i.to_string());
        // 0 <- 1 <- 3 and 0 <- 2; 4 <- 5; 6 on its own.
        let (r, p) = index([
            (key(0), None),
            (key(1), Some(key(0))),
            (key(2), Some(key(0))),
            (key(3), Some(key(1))),
            (key(4), None),
            (key(5), Some(key(4))),
            (key(6), None),
        ]);
        for from in 0..4 {
            let thread = connected(&key(from), &r, &p);
            assert_eq!(thread, (0..4).map(key).collect(), "from {from}");
        }
        assert_eq!(connected(&key(5), &r, &p), (4..6).map(key).collect());
        assert_eq!(connected(&key(6), &r, &p), HashSet::from([key(6)]));
        // Two messages that quote each other end the walk too.
        let (r, p) = index([(key(0), Some(key(1))), (key(1), Some(key(0)))]);
        assert_eq!(connected(&key(0), &r, &p).len(), 2);
    }
    #[test]
    fn descendants_terminate_cycles_and_exclude_unrelated() {
        let a = k("a", "1");
        let b = k("a", "2");
        let c = k("a", "3");
        let d = k("a", "4");
        let (_, p) = index([
            (a.clone(), Some(b.clone())),
            (b.clone(), Some(a.clone())),
            (c, Some(b)),
            (d.clone(), None),
        ]);
        let set = chain(&a, &p);
        assert_eq!(set.len(), 3);
        assert!(!set.contains(&d));
    }
    #[test]
    fn roots_are_threads_with_replies_oldest_first() {
        let (a, b, c, d) = (k("a", "1"), k("a", "2"), k("a", "3"), k("a", "4"));
        let e = k("a", "5");
        let (r, p) = index([
            (a.clone(), None),
            (b.clone(), Some(a.clone())),
            (c.clone(), None),
            (d.clone(), Some(c.clone())),
            (e.clone(), Some(d.clone())),
            (k("a", "6"), None),
        ]);
        // Rank c before a: order follows the rank, not the id.
        let rank = |key: &Key| if key == &c { 0 } else { 1 };
        assert_eq!(thread_roots(&r, &p, rank), vec![c.clone(), a.clone()]);
        // Mid-thread replies and lone messages are never roots.
        assert!(!thread_roots(&r, &p, rank).contains(&d));
    }
    #[test]
    fn neighbour_stops_at_the_ends() {
        let roots = vec![k("a", "1"), k("a", "2"), k("a", "3")];
        assert_eq!(neighbour(&roots, &roots[1], 1), Some(roots[2].clone()));
        assert_eq!(neighbour(&roots, &roots[1], -1), Some(roots[0].clone()));
        assert_eq!(neighbour(&roots, &roots[0], -1), None);
        assert_eq!(neighbour(&roots, &roots[2], 1), None);
        assert_eq!(neighbour(&roots, &k("a", "9"), 1), None);
    }
}
