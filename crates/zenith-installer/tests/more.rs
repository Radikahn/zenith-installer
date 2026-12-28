//! A program that's built on this one and takes something besides mods.

mod a_copy;
#[path = "../../zenith-pack/tests/made_up/mod.rs"]
mod made_up;

use std::fs;
use std::path::Path;
use std::sync::atomic::AtomicBool;

use a_copy::{a_copy, words};
use serde_json::json;
use zenith_install::{Done, Error, Installer, Tell};
use zenith_installer::line::{Asked, answer};
use zenith_installer::screen::{Ask, Screen, work};
use zenith_installer::{More, PROGRAM, Program};

const OTHER: Program = Program { title: "Another one", reads: Some(reads) };

/// Its text is all that there is to it.
#[derive(Debug)]
struct Note(String);

fn reads(file: &Path) -> Result<Option<Box<dyn More>>, Error> {
    match fs::read_to_string(file).ok().and_then(|text| Some(text.strip_prefix("note: ")?.to_owned())) {
        Some(text) if text.is_empty() => Err(Error::new("this note is empty")),
        Some(text) => Ok(Some(Box::new(Note(text)))),
        None => Ok(None),
    }
}

impl More for Note {
    fn says(&self) -> String {
        format!("A note, {}", self.0)
    }
    fn install(&self, copy: &mut Installer, _: Tell) -> Result<Done, Error> {
        assert!(copy.packs().is_empty(), "it comes before the mods");
        Ok(Done { notes: vec![format!("Noted: {}", self.0)], ..Done::default() })
    }
}

fn does(program: &Program, screen: &mut Screen, ask: Option<Ask>) {
    work(program, ask.unwrap(), &AtomicBool::new(false), &mut |said| screen.hear(said));
}

#[test]
fn it_goes_in_before_the_mods() {
    let copy = a_copy();
    let note = |name: &str, text: &str| {
        let path = copy.root().join(name);
        fs::write(&path, text).unwrap();
        path
    };
    let files = vec![
        copy.drops("a.zmod", &words("One", 1, "")),
        note("b", "note: first"),
        note("c", "note: "),
        note("d", "note: second"),
    ];
    let mut screen = Screen::new(Some(copy.place()));
    let ask = screen.drop_files(files.clone());
    does(&OTHER, &mut screen, ask);
    let says = screen.details();
    assert!(says.contains("One, version") && says.contains("A note, second\nIt fits your game."), "{says}");
    assert!(says.contains("c\nIt can't go in: This note is empty") && !says.contains("first"), "{says}");
    let ask = screen.install();
    does(&OTHER, &mut screen, ask);
    let says = screen.details();
    assert!(says.contains("\"One\" is in") && says.contains("Noted: second"), "{says}");

    let answered = |program, asked| answer(program, copy.root(), asked, &mut |_| {}).unwrap();
    answered(&OTHER, Asked::MakeWay);
    let taken = Installer::open(copy.place()).unwrap().packs()[0].sum.clone();
    answered(&OTHER, Asked::TakeOut(taken));
    let said = answered(&OTHER, Asked::Install(files.clone()));
    assert_eq!((&said["in"][0]["title"], &said["notes"]), (&json!("One"), &json!(["Noted: second"])));
    assert_eq!(said["refused"][0]["why"], "this note is empty");

    // The installer itself knows nothing of notes.
    let mut screen = Screen::new(Some(copy.place()));
    let ask = screen.drop_files(files[1..].to_vec());
    does(&PROGRAM, &mut screen, ask);
    assert!(!screen.can_install() && screen.details().contains("isn't a mod for this installer"));
}
