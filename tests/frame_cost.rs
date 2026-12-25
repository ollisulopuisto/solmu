//! The chat list asks for every chat whether it belongs to a linked person,
//! on every frame. The answer is a comparison and must not copy the names.

use solmu::{merged::Member, model::Chat};
use std::{
    alloc::{GlobalAlloc, Layout, System},
    cell::Cell,
};

struct Counting;

thread_local! {
    static ALLOCATIONS: Cell<usize> = const { Cell::new(0) };
}

// SAFETY: every call goes to `System` unchanged; this only counts.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let _ = ALLOCATIONS.try_with(|count| count.set(count.get() + 1));
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

fn chat(id: &str, account: Option<&str>, origin: Option<&str>) -> Chat {
    let mut chat = Chat::new(id.into(), "Synthetic chat".into());
    chat.backend_account = account.map(Into::into);
    chat.backend_origin = origin.map(Into::into);
    chat
}

#[test]
fn matching_a_linked_person_copies_nothing() {
    let same = chat("chat-1", Some("signal"), Some("http://synthetic.invalid"));
    let member = Member::of(&same).unwrap();
    let others = [
        chat("chat-2", Some("signal"), Some("http://synthetic.invalid")),
        chat("chat-1", Some("telegram"), Some("http://synthetic.invalid")),
        chat("chat-1", Some("signal"), Some("http://other.invalid")),
        chat("chat-1", None, Some("http://synthetic.invalid")),
        chat("chat-1", Some("signal"), None),
    ];
    let before = ALLOCATIONS.with(Cell::get);
    let matched = member.matches(&same);
    let mistaken = others.iter().filter(|other| member.matches(other)).count();
    let copies = ALLOCATIONS.with(Cell::get) - before;
    assert!(matched, "the same chat on the same account matches");
    assert_eq!(mistaken, 0, "another chat, account or server does not");
    assert_eq!(copies, 0, "comparing allocates nothing");
}
