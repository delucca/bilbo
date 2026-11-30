use std::cell::RefCell;

use bilbo_setup::secret::{
    Held, Holder, Removal, Saved, Secret, Slot, Trouble, Unconfirmed, removal, save,
};

enum Back {
    Key(&'static str),
    Nothing,
    Unasked,
}

struct Double {
    calls: RefCell<Vec<&'static str>>,
    keeps: Result<(), Trouble>,
    backs: RefCell<Vec<Back>>,
    take: Result<(), Trouble>,
}

impl Double {
    fn new(keeps: Result<(), Trouble>, backs: Vec<Back>) -> Double {
        Double {
            calls: RefCell::new(Vec::new()),
            keeps,
            backs: RefCell::new(backs),
            take: Ok(()),
        }
    }
}

impl Holder for Double {
    fn give_back(&self, _: &Slot) -> Held {
        self.calls.borrow_mut().push("give back");
        match self.backs.borrow_mut().remove(0) {
            Back::Key(text) => Held::Key(Secret::new(text.as_bytes().to_vec())),
            Back::Nothing => Held::Nothing,
            Back::Unasked => Held::Unasked(Trouble::Words("could not be asked".to_owned())),
        }
    }

    fn keep(&self, _: &Slot, _: &Secret) -> Result<(), Trouble> {
        self.calls.borrow_mut().push("keep");
        self.keeps.clone()
    }

    fn take_out(&self, _: &Slot) -> Result<(), Trouble> {
        self.calls.borrow_mut().push("take out");
        self.take.clone()
    }

    fn command(&self, _: &Slot) -> Option<Vec<String>> {
        None
    }

    fn take_words(&self) -> &'static str {
        "the double's delete"
    }
}

fn slot() -> Slot {
    Slot {
        service: "bilbo".to_owned(),
        account: "anthropic".to_owned(),
    }
}

fn key() -> Secret {
    Secret::new(b"PLUM".to_vec())
}

#[test]
fn a_keep_has_two_ends() {
    let held = Double::new(Ok(()), vec![Back::Key("PLUM")]);
    assert_eq!(save(&held, &slot(), &key()), Saved::Kept);
    assert_eq!(*held.calls.borrow(), ["keep", "give back"]);

    for refused in [
        Trouble::Words("the keep failed".to_owned()),
        Trouble::Words("the key is too long".to_owned()),
    ] {
        let held = Double::new(Err(refused.clone()), vec![]);
        assert_eq!(save(&held, &slot(), &key()), Saved::Failed(refused));
        assert_eq!(*held.calls.borrow(), ["keep"]);
    }

    for back in [Back::Key("PEAR"), Back::Nothing] {
        let held = Double::new(Ok(()), vec![back]);
        assert_eq!(
            save(&held, &slot(), &key()),
            Saved::Unconfirmed(Unconfirmed::Another)
        );
        assert_eq!(*held.calls.borrow(), ["keep", "give back"]);
    }
    let held = Double::new(Ok(()), vec![Back::Unasked]);
    assert_eq!(
        save(&held, &slot(), &key()),
        Saved::Unconfirmed(Unconfirmed::Read(Trouble::Words(
            "could not be asked".to_owned()
        )))
    );
    assert_eq!(*held.calls.borrow(), ["keep", "give back"]);
}

#[test]
fn a_removal_has_three_rows() {
    let held = Double::new(Ok(()), vec![Back::Nothing]);
    assert_eq!(removal(&held, &slot()), Removal::Absent);
    assert_eq!(*held.calls.borrow(), ["give back"]);

    let held = Double::new(Ok(()), vec![Back::Unasked]);
    assert_eq!(
        removal(&held, &slot()),
        Removal::Failed(Trouble::Words("could not be asked".to_owned()))
    );
    assert_eq!(*held.calls.borrow(), ["give back"]);

    let held = Double::new(Ok(()), vec![Back::Key("PLUM"), Back::Nothing]);
    assert_eq!(removal(&held, &slot()), Removal::Removed);
    assert_eq!(*held.calls.borrow(), ["give back", "take out", "give back"]);

    let held = Double::new(Ok(()), vec![Back::Key("PLUM"), Back::Key("PLUM")]);
    assert_eq!(
        removal(&held, &slot()),
        Removal::Failed(Trouble::Words(
            "anthropic's key is still there after the double's delete".to_owned()
        ))
    );
}
