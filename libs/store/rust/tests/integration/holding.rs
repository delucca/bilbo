use std::fs;

use bilbo_store::segments::{Holding, Hook, Options, Step, Store};

use crate::scratch::{Scratch, catalog, keep, open, open_seg, sealing, snapshot_of};
use crate::seal::stopping_at;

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
    let mut store = reader(&layout);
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
        let mut store = reader(&layout);
        assert_eq!(store.holding(), Holding::Unknown, "{case}");
        assert_eq!(snapshot_of(&layout), before, "{case}");
    }
}

const HEADER: &[u8; 12] = b"BILBOSEG\x02\0\0\0";
const SEALED: &str = "01JC5Q3V7XKM4P8R2T6W9YB0DE.seg";

#[test]
fn a_store_is_asked_whether_it_holds_an_entry() {
    use std::os::unix::fs::PermissionsExt;
    for with_byte in [false, true] {
        let want = if with_byte {
            Holding::Entry
        } else {
            Holding::Nothing
        };
        let bytes: Vec<u8> = if with_byte {
            [HEADER.as_slice(), b"x"].concat()
        } else {
            HEADER.to_vec()
        };
        let asked = |name: &str, put: &dyn Fn(&bilbo_store::layout::Layout)| {
            let scratch = Scratch::new(name);
            let layout = scratch.layout();
            fs::create_dir_all(&layout.root).expect("a root");
            let mut store = reader(&layout);
            put(&layout);
            let before = snapshot_of(&layout);
            let answer = store.holding();
            assert_eq!(snapshot_of(&layout), before, "{name}: nothing was made");
            answer
        };
        assert_eq!(
            asked("no_state", &|_| {}),
            Holding::Nothing,
            "no state folder"
        );
        assert_eq!(
            asked("no_open_seg", &|layout| fs::create_dir_all(&layout.state)
                .expect("state")),
            Holding::Nothing,
            "no open.seg"
        );
        assert_eq!(
            asked("open_seg", &|layout| {
                fs::create_dir_all(&layout.state).expect("state");
                fs::write(layout.state.join("open.seg"), &bytes).expect("open.seg");
            }),
            want,
            "open.seg alone, byte {with_byte}"
        );
        assert_eq!(
            asked("sealed", &|layout| {
                fs::write(layout.root.join(SEALED), &bytes).expect("a sealed segment");
            }),
            want,
            "a sealed segment alone, byte {with_byte}"
        );
    }
    let scratch = Scratch::new("holding_listing_fails");
    let layout = scratch.layout();
    fs::create_dir_all(&layout.root).expect("a root");
    let mut store = reader(&layout);
    let before = snapshot_of(&layout);
    fs::set_permissions(&layout.root, fs::Permissions::from_mode(0o000)).expect("a mode");
    let refused = fs::read_dir(&layout.root).is_err();
    let answer = store.holding();
    fs::set_permissions(&layout.root, fs::Permissions::from_mode(0o700)).expect("a mode");
    assert_eq!(snapshot_of(&layout), before, "nothing was made or removed");
    if refused {
        assert_eq!(answer, Holding::Unknown, "a root whose listing fails");
    }
}

#[test]
fn a_writers_seal_between_the_readers_two_looks_hides_no_entry() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};

    for stop in [None, Some(Step::SealRenamed), Some(Step::SealCut)] {
        let scratch = Scratch::new("holding_seal");
        let layout = scratch.layout();
        let mut writer = open(&layout);
        keep(&mut writer, "a.md", b"one\n");
        drop(writer);
        let sealing_layout = layout.clone();
        let looks = Arc::new(AtomicUsize::new(0));
        let reached: Arc<Mutex<Vec<Step>>> = Arc::default();
        let (counted, seen) = (Arc::clone(&looks), Arc::clone(&reached));
        let hook: Hook = Box::new(move |step| {
            if step == Step::Looked {
                counted.fetch_add(1, Ordering::SeqCst);
                let trail = Arc::clone(&seen);
                let writer = Store::open(
                    &sealing_layout,
                    Options {
                        hook: Some(Box::new(move |step| {
                            trail.lock().expect("held").push(step);
                            if Some(step) == stop {
                                Err(std::io::Error::other("stop"))
                            } else {
                                Ok(())
                            }
                        })),
                        ..sealing()
                    },
                    &mut |_| {},
                )
                .expect("a writer");
                let closed = writer.close();
                assert_eq!(closed.is_err(), stop.is_some());
            }
            Ok(())
        });
        let lock = layout.state.join("store.lock");
        fs::remove_file(lock).expect("delete the lock file");
        let mut store = Store::open_read_only(
            &layout,
            Options {
                hook: Some(hook),
                ..sealing()
            },
            &mut |_| {},
        )
        .expect("a reader that holds no lock");
        assert_eq!(store.holding(), Holding::Entry, "{stop:?}");
        assert_eq!(
            looks.load(Ordering::SeqCst),
            1,
            "{stop:?}: the hook ran once"
        );
        let trail = reached.lock().expect("held").clone();
        let at = |wanted: Step| trail.iter().position(|step| *step == wanted);
        match stop {
            None => assert!(
                at(Step::SealCut).is_some() && trail.last() != Some(&Step::SealRenamed),
                "a whole seal: {trail:?}"
            ),
            Some(Step::SealRenamed) => {
                assert_eq!(trail.last(), Some(&Step::SealRenamed), "{trail:?}");
                assert!(at(Step::SealCut).is_none(), "{trail:?}");
            }
            Some(stop) => {
                assert_eq!(trail.last(), Some(&stop), "{trail:?}");
                assert!(at(Step::SealRenamed).is_some(), "{trail:?}");
            }
        }
    }
}

#[test]
fn an_error_of_the_hook_between_the_two_looks_is_no_answer_of_none() {
    for kept in [false, true] {
        let scratch = Scratch::new("holding_hook_error");
        let layout = scratch.layout();
        if kept {
            let mut writer = open(&layout);
            keep(&mut writer, "a.md", b"one\n");
            drop(writer);
            fs::remove_file(layout.state.join("store.lock")).expect("delete the lock file");
        } else {
            drop(open(&layout));
        }
        let mut store = Store::open_read_only(
            &layout,
            Options {
                hook: Some(stopping_at(Step::Looked)),
                ..sealing()
            },
            &mut |_| {},
        )
        .expect("a reader");
        let before = snapshot_of(&layout);
        assert_eq!(store.holding(), Holding::Unknown, "kept {kept}");
        assert_eq!(snapshot_of(&layout), before);
    }
}
