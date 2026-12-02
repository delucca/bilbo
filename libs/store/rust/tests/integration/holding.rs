use std::fs;

use bilbo_store::segments::{Holding, Store};

use crate::scratch::{Scratch, catalog, keep, open, open_seg, sealing, snapshot_of};

fn reader(layout: &bilbo_store::layout::Layout) -> Store {
    Store::open_read_only(layout, sealing(), &mut |_| {}).expect("read-only open")
}

#[test]
fn a_store_a_writer_opened_and_kept_nothing_into_holds_none_and_one_it_kept_into_holds_an_entry() {
    let scratch = Scratch::new("holding_none_then_entry");
    let layout = scratch.layout();
    let store = open(&layout);
    drop(store);
    assert_eq!(fs::metadata(open_seg(&layout)).expect("open.seg").len(), 12);
    assert_eq!(reader(&layout).holding(), Holding::Nothing);

    let mut store = open(&layout);
    keep(&mut store, "a.md", b"one\n");
    drop(store);
    assert_eq!(
        reader(&layout).holding(),
        Holding::Entry,
        "all of it in open.seg"
    );
    let store = open(&layout);
    store.close().expect("close");
    assert_eq!(reader(&layout).holding(), Holding::Entry);
}

#[test]
fn a_reader_without_the_lock_still_sees_what_open_seg_holds_and_makes_nothing() {
    let scratch = Scratch::new("holding_unlocked");
    let layout = scratch.layout();
    let mut store = open(&layout);
    keep(&mut store, "a.md", b"one\n");
    drop(store);
    fs::remove_file(layout.state.join("store.lock")).expect("delete the lock file");
    fs::remove_file(catalog(&layout)).expect("delete the catalog");
    let before = snapshot_of(&layout);
    let store = reader(&layout);
    assert_eq!(store.holding(), Holding::Entry);
    drop(store);
    assert_eq!(snapshot_of(&layout), before);
}

#[test]
fn a_header_that_cannot_be_read_or_a_cut_file_is_not_none() {
    for (case, bytes) in [
        ("cut", b"BILBO".to_vec()),
        ("empty", Vec::new()),
        ("not a segment", b"not a bilbo segment at all".to_vec()),
    ] {
        let scratch = Scratch::new("holding_unknown");
        let layout = scratch.layout();
        drop(open(&layout));
        fs::remove_file(layout.state.join("store.lock")).expect("delete the lock file");
        fs::remove_file(catalog(&layout)).expect("delete the catalog");
        fs::write(open_seg(&layout), &bytes).expect("write");
        let before = snapshot_of(&layout);
        let store = reader(&layout);
        assert_eq!(store.holding(), Holding::Unknown, "{case}");
        assert_eq!(snapshot_of(&layout), before, "{case}");
    }
}
