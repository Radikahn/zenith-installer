//! Whole files that lie below all packs, brought by a program that has some.

use zenith_install::{Layer, Shelf, Tell, Whole};

use super::*;

const SCREEN: &str = "UI/SCREENS2/1.BNDL";

/// A layer and its files.
struct Ready {
    layer: Layer,
    files: Vec<(&'static str, Vec<u8>)>,
}

fn ready(title: &str, version: &str, files: Vec<(&'static str, Vec<u8>)>) -> Ready {
    let whole = |bytes: &[u8]| Whole { size: bytes.len() as u64, sha256: sum(bytes) };
    let layer = Layer {
        sum: sum(version.as_bytes()),
        title: title.into(),
        version: version.into(),
        game: "1.0.0.0".into(),
        files: files.iter().map(|(name, bytes)| ((*name).to_owned(), whole(bytes))).collect(),
        there: BTreeMap::new(),
    };
    Ready { layer, files }
}

fn lay(copy: &mut Installer, ready: &Ready, tell: Tell) -> Result<Done, Error> {
    let mut bring = |shelf: &mut Shelf| {
        for (name, bytes) in &ready.files {
            assert!(shelf.put(name, &mut &bytes[..])?, "{name}");
        }
        Ok(())
    };
    copy.lay_lowest(&ready.layer, &mut bring, tell)
}

/// Texts of its own, a new file, and what isn't a bundle.
fn files(version: &str) -> Vec<(&'static str, Vec<u8>)> {
    let mut texts_of_it = player().bundle(TEXTS);
    texts_of_it.remove(0, ENGLISH);
    texts_of_it.add(texts(ENGLISH, 0, &[(1, version), (2, "and another one of them")])).unwrap();
    vec![
        (TEXTS, texts_of_it.to_bytes().unwrap()),
        (SCREEN, player().bundle(TWO).to_bytes().unwrap()),
        ("zenith/mods.json", format!("{{\"version\": {version:?}}}").into_bytes()),
        ("dinput8.dll", b"MZ and so on".to_vec()),
    ]
}

fn build(version: &str) -> Ready {
    ready("Everything", version, files(version))
}

fn is_there(friend: &Friend, version: &str) {
    for (name, bytes) in files(version) {
        assert!(name == TEXTS || fs::read(friend.game().join(name)).unwrap() == bytes, "{name}");
    }
}

#[test]
fn it_lies_below_the_packs() {
    let friend = friend();
    friend.install(&some());
    let whole = build("55");
    let done = lay(&mut friend.open(), &whole, &mut yes).unwrap();
    assert_eq!((done.went_in.len(), done.refused.len()), (1, 0), "{done:?}");
    is_there(&friend, "55");
    assert_eq!(friend.english(), [(1, "55".to_owned()), (2, "ours".to_owned())]);
    assert_eq!(friend.open().lowest().unwrap().title, "Everything");
    assert_eq!(friend.titles(), ["Words", "Title", "Font"]);
    // Copies that people have already know it by this name.
    let known = friend.record()["build"].clone();
    assert_eq!(known["about"]["title"], "Everything");
    assert!(known.as_object().unwrap().keys().eq(["about", "files", "there"]), "{known}");
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let names = |name: &str| fs::metadata(friend.game().join(name)).unwrap().nlink();
        assert_eq!((names(SCREEN), names("zenith/mods.json"), names("dinput8.dll")), (2, 1, 1));
    }
    // The same once more, then a newer one, and a pack that says whose text it was.
    let done = lay(&mut friend.open(), &whole, &mut yes).unwrap();
    assert_eq!(done.notes, ["\"Everything\" is in already."]);
    lay(&mut friend.open(), &build("56"), &mut yes).unwrap();
    is_there(&friend, "56");
    friend.open().take_out(&some()[0].sum(), &mut yes).unwrap();
    let done = friend.install(&[words("First", "1", 1, "first")]);
    assert_eq!(done.notes, ["\"First\" sets something that \"Everything\" had set too. Now \"First\" counts."]);
    assert_eq!(fs::read_dir(friend.ours().join("build")).unwrap().count(), 1, "only the newer one is kept");

    // It goes, and the packs stay.
    let sum = friend.open().lowest().unwrap().sum.clone();
    friend.open().take_out(&sum, &mut yes).unwrap();
    assert_eq!(friend.english()[0].1, "first");
    assert!(!friend.game().join("zenith").exists() && !friend.ours().join("build").exists());
    friend.open().make_way(&mut yes).unwrap();
    friend.is_as_left();
}

/// The clash can be with any of them, so the player hears of all, and of nobody who has nothing to do with it.
#[test]
fn who_changed_the_menus_below_is_named_too() {
    let two = |machine: Option<&StateMachine>| {
        let mut bundle = player().bundle(TWO);
        // Something else in the same file.
        bundle.remove(0, nameless()).unwrap();
        if let Some(machine) = machine {
            bundle.remove(0, STATES).unwrap();
            bundle.add(resource_of(machine)).unwrap();
        }
        bundle.to_bytes().unwrap()
    };
    let below = built(|machine| add_screen(machine, "BELOW"));
    let leads = |exit: &str| {
        of_states("Another", |machine| {
            machine.set_exit(states::MENU, states::ITEMS, states::name(exit), states::into(states::ITEMS)).unwrap();
        })
    };
    let says = |friend: &Friend, exit: &str, all: &str| {
        let why = format!("It and {all} both change where the same menu item or button leads.");
        assert_eq!(friend.open().look(&leads(exit)).unwrap_err(), why);
        let refused = friend.install(&[leads(exit)]).refused;
        assert_eq!(refused.iter().map(|one| one.why.as_str()).collect::<Vec<_>>(), [why]);
    };
    let [one, other] = ["ONE", "OTHER"].map(|called| [a_screen_called(called)]);

    let layer = |machine| ready("Everything", "55", vec![(TWO, two(machine))]);
    let friend = friend();
    lay(&mut friend.open(), &layer(Some(&below)), &mut yes).unwrap();
    says(&friend, "BELOW", "\"Everything\"");
    friend.install(&one);
    // Whether it's the pack or not, both are named.
    says(&friend, "BELOW", "\"ONE\" or \"Everything\"");
    says(&friend, "ONE", "\"ONE\" or \"Everything\"");
    friend.install(&other);
    says(&friend, "BELOW", "\"ONE\", \"OTHER\" or \"Everything\"");

    // The file is in the layer, and the menus in it are the game's.
    let friend = super::friend();
    lay(&mut friend.open(), &layer(None), &mut yes).unwrap();
    assert!(friend.install(&one).refused.is_empty());
    says(&friend, "ONE", "\"ONE\"");
    friend.install(&other);
    says(&friend, "ONE", "\"ONE\" or \"OTHER\"");

    // What "Zenith with friends" built has them.
    let friend = super::friend();
    let modded = two(Some(&below));
    let record = json!({ "files": { TEXTS: sum(&friend.left[TEXTS]), TWO: sum(&modded) } });
    for (name, bytes) in [(TWO, modded), (".mw12/record.json", record.to_string().into_bytes())] {
        fs::remove_file(friend.game().join(name)).unwrap();
        fs::write(friend.game().join(name), bytes).unwrap();
    }
    says(&friend, "BELOW", "a mod of \"Zenith with friends\"");
    friend.install(&one);
    says(&friend, "BELOW", "\"ONE\" or a mod of \"Zenith with friends\"");
    friend.install(&other);
    says(&friend, "ONE", "\"ONE\", \"OTHER\" or a mod of \"Zenith with friends\"");
}

/// Then nothing of the game was kept before it came.
#[test]
fn it_comes_first() {
    let friend = friend();
    lay(&mut friend.open(), &build("55"), &mut yes).unwrap();
    friend.install(&some());
    assert_eq!(friend.english(), [(1, "55".to_owned()), (2, "ours".to_owned())]);
    let sum = friend.open().lowest().unwrap().sum.clone();
    friend.open().take_out(&sum, &mut yes).unwrap();
    assert_eq!(friend.english(), [(1, THEIRS.to_owned()), (2, "ours".to_owned())]);
    friend.open().make_way(&mut yes).unwrap();
    friend.is_as_left();
}

/// The first one of theirs is what comes back, also if the mark got lost.
#[test]
fn their_library_comes_back() {
    let friend = friend();
    lay(&mut friend.open(), &build("55"), &mut yes).unwrap();
    lay(&mut friend.open(), &build("56"), &mut yes).unwrap();
    fs::remove_file(friend.game().join(MARK)).unwrap();
    friend.open().make_way(&mut yes).unwrap();
    friend.is_as_left();
}

/// "Zenith with friends" lays a newer library there and leaves the rest. That one is theirs then.
#[test]
fn a_newer_library_of_theirs_stays_theirs() {
    const NEWER: &str = "MZ, a newer one of theirs";
    let friend = friend();
    let library = friend.game().join("dinput8.dll");
    friend.install(&some());
    lay(&mut friend.open(), &build("55"), &mut yes).unwrap();
    for text in [NEWER, LIBRARY] {
        fs::remove_file(&library).unwrap();
        fs::write(&library, text).unwrap();
        assert!(friend.game().join(MARK).exists());
        assert_eq!(friend.open().lowest().unwrap().state, State::Waiting);
        assert_eq!(friend.open().put_back(&mut yes).unwrap().went_in.len(), 4);
        is_there(&friend, "55");
        friend.open().make_way(&mut yes).unwrap();
        assert_eq!(fs::read_to_string(&library).unwrap(), text);
        friend.open().put_back(&mut yes).unwrap();
        is_there(&friend, "55");
    }
    friend.open().make_way(&mut yes).unwrap();
    friend.is_as_left();
}

/// Another tool's, for example. It's neither lost nor forgotten.
#[test]
fn whichever_library_was_there_comes_back() {
    const ANOTHER: &str = "MZ, of another tool";
    let friend = friend();
    let library = friend.game().join("dinput8.dll");
    fs::write(&library, ANOTHER).unwrap();
    lay(&mut friend.open(), &build("55"), &mut yes).unwrap();
    is_there(&friend, "55");
    let sum = friend.open().lowest().unwrap().sum.clone();
    friend.open().take_out(&sum, &mut yes).unwrap();
    assert_eq!(fs::read_to_string(&library).unwrap(), ANOTHER);
}

/// Only this one file may be there without anybody knowing it.
#[test]
fn another_file_that_nobody_knows_is_a_change() {
    let friend = friend();
    fs::create_dir_all(friend.game().join("zenith")).unwrap();
    fs::write(friend.game().join("zenith/mods.json"), "somebody's own").unwrap();
    let mut said = Vec::new();
    let mut hears = |now: Now| {
        said.push(now.what.to_owned());
        true
    };
    let error = lay(&mut friend.open(), &build("55"), &mut hears).unwrap_err();
    assert!(error.is_changed() && error.to_string().contains("zenith/mods.json"), "{error}");
    said.dedup();
    assert_eq!(said, ["Looking at what's there"], "nothing is unpacked for that");
    assert_eq!(files_in(&friend.ours()), ["lock"]);
    assert_eq!(fs::read_to_string(friend.game().join("zenith/mods.json")).unwrap(), "somebody's own");
}

/// All was as it should be before the unpacking, which takes a while.
#[test]
fn what_changes_during_the_unpacking_counts() {
    let friend = friend();
    let texts = friend.game().join(TEXTS);
    let mut changes = |now: Now| {
        if now.what.starts_with("Unpacking") {
            fs::remove_file(&texts).unwrap();
            fs::write(&texts, "somebody's own").unwrap();
        }
        true
    };
    let error = lay(&mut friend.open(), &build("55"), &mut changes).unwrap_err();
    assert!(error.is_changed() && error.to_string().contains(TEXTS), "{error}");
    assert_eq!(fs::read_to_string(&texts).unwrap(), "somebody's own");
    assert_eq!(files_in(&friend.ours()), ["lock"]);
}

#[test]
fn it_comes_back_by_itself() {
    let friend = friend();
    friend.install(&some());
    let whole = build("55");
    lay(&mut friend.open(), &whole, &mut yes).unwrap();
    drop(whole);
    let with_it = all_in(&friend.game());
    assert_eq!(friend.open().make_way(&mut yes), Ok(4));
    friend.is_as_left();
    friend.open().put_back(&mut yes).unwrap();
    assert!(all_in(&friend.game()) == with_it);

    // The same if "Zenith with friends" didn't ask.
    friend.make_anew();
    assert_eq!(friend.open().lowest().unwrap().state, State::Waiting);
    friend.is_as_left();
    friend.open().put_back(&mut yes).unwrap();
    assert!(all_in(&friend.game()) == with_it);
    // The game writes into what isn't a bundle. Ours stays as it was.
    fs::write(friend.game().join("zenith/mods.json"), "changed by the game").unwrap();
    friend.make_anew();
    friend.open().put_back(&mut yes).unwrap();
    assert!(all_in(&friend.game()) == with_it);
    friend.has_its_base();
}

#[test]
fn stopped_anywhere_with_a_layer() {
    let (old, new) = (build("55"), build("56"));
    for links in [true, false] {
        let before = |friend: &Friend| {
            friend.install(&some());
            lay(&mut friend.open(), &old, &mut yes).unwrap();
        };
        let changes = stopped_anywhere(links, before, |copy| lay(copy, &new, &mut yes).map(drop));
        assert!(changes >= 30, "{changes}");
        stopped_anywhere(links, before, |copy| copy.make_way(&mut yes).map(drop));
    }
}

/// Whoever brings the files may only have a part of them, or others.
#[test]
fn files_that_are_not_those_of_the_layer() {
    let friend = friend();
    let whole = build("55");
    let lays = |bring: &mut dyn FnMut(&mut Shelf) -> Result<(), Error>| {
        let error = friend.open().lay_lowest(&whole.layer, bring, &mut yes).unwrap_err().to_string();
        assert_eq!(files_in(&friend.ours()), ["lock"], "nothing is left of it");
        friend.is_as_left();
        error
    };
    assert!(lays(&mut |_| Ok(())).contains("didn't come"));
    assert!(lays(&mut |shelf| shelf.put("UI/OTHER.BNDL", &mut &b""[..]).map(drop)).contains("doesn't belong to this"));
    lays(&mut |shelf| {
        let (name, bytes) = &whole.files[0];
        let other: Vec<_> = bytes.iter().map(|byte| !byte).collect();
        for wrong in [&bytes[1..], &[&bytes[..], b"1"].concat(), &other] {
            assert!(!shelf.put(name, &mut &wrong[..])?);
        }
        Err(Error::new("no"))
    });
}

/// Told before anything comes.
#[test]
fn how_much_room_it_takes() {
    for links in [true, false] {
        let friend = friend();
        let disk = if links { Disk::default() } else { Disk::default().without_links() };
        let whole = build("55");
        let mut room = 0;
        let mut bring = |shelf: &mut Shelf| {
            assert!(shelf.folder().starts_with(friend.ours()));
            room = shelf.room()?;
            Err(Error::new("there isn't as much"))
        };
        let mut copy = Installer::open_with(friend.place(), disk).unwrap();
        assert!(copy.lay_lowest(&whole.layer, &mut bring, &mut yes).is_err());
        let (all, bundles) = whole.files.iter().fold((0, 0), |(all, bundles), (name, bytes)| {
            let size = bytes.len() as u64;
            (all + size, if name.ends_with(".BNDL") { bundles + size } else { bundles })
        });
        let there: u64 = whole.files.iter().filter_map(|(name, _)| Some(friend.left.get(*name)?.len() as u64)).sum();
        // A bundle gets a second name, if the disk can do that. Everything else is copied.
        let more = if links { all - bundles } else { all + there };
        assert_eq!(room, 300_000_000 + all + more);
    }
}

#[test]
fn what_it_needs_has_to_be_there() {
    let friend = friend();
    let with = |sum: String| {
        let mut whole = build("55");
        whole.layer.there.insert(ONE.to_owned(), sum);
        whole
    };
    let error = lay(&mut friend.open(), &with(sum(b"another")), &mut yes).unwrap_err();
    assert!(error.to_string().starts_with("This belongs to version 55 of \"Zenith with friends\""), "{error}");
    friend.is_as_left();
    lay(&mut friend.open(), &with(sum(&friend.left[ONE])), &mut yes).unwrap();
}

#[test]
fn what_nobody_can_lay() {
    let friend = friend();
    let refused = |layer: &Layer| {
        let mut bring = |_: &mut Shelf| panic!("nobody has to bring anything for that");
        let error = friend.open().lay_lowest(layer, &mut bring, &mut yes).unwrap_err().to_string();
        friend.is_as_left();
        error
    };
    let of = |names: &[&'static str]| {
        ready("Files", "1", names.iter().map(|name| (*name, b"text".to_vec())).collect()).layer
    };
    let elsewhere =
        ["../a.json", "/a.json", "C:/a.json", "a\\b.json", "a//b.json", ".mw12/record.json", "a.json:b.txt"];
    for name in elsewhere {
        assert!(refused(&of(&[name])).contains("isn't a name that a file of the game can have"), "{name}");
    }
    assert!(refused(&of(&[])).contains("nothing in it"));
    assert!(refused(&of(&["a.json", "A.json"])).contains("in it twice"));
    assert!(refused(&of(&["a.json", "A.json/b.txt"])).contains("lies in a file"));
    assert!(refused(&of(&["ui/one.bndl"])).contains("in another way"));
    let good = of(&["a.json"]);
    let mut other = good.clone();
    other.files.get_mut("a.json").unwrap().sha256 = "../..".to_owned();
    assert!(refused(&other).contains("the sum of \"a.json\" isn't one"));
    // A folder of ours is called like it.
    assert!(refused(&Layer { sum: "../../..".to_owned(), ..good.clone() }).contains("isn't known by a sum"));
    let error = refused(&Layer { game: "1.5.0.0".to_owned(), ..good });
    assert_eq!(error, "\"Files\" is for version 1.5.0.0 of the game, and yours is 1.0.0.0. Nothing was changed.");
}
