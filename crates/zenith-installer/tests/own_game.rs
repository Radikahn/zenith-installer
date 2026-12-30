//! The command line on somebody's own game, which has no copy beside it.

mod a_copy;
#[path = "../../zenith-pack/tests/made_up/mod.rs"]
mod made_up;

use std::fs;
use std::process::Command;

use a_copy::words;
use made_up::{TEXTS, files_in, player};
use serde_json::{Value as Json, json};

#[test]
fn mods_go_into_somebodys_own_game_and_the_original_comes_back() {
    let game = player();
    let root = game.root();
    let before: Vec<_> = files_in(&root).into_iter().map(|name| fs::read(root.join(name)).unwrap()).collect();
    let pack = game.path("One.zmod");
    fs::write(&pack, words("One", 1, "").file()).unwrap();
    let does = |words: &[&str]| -> (bool, Json) {
        let mut command = Command::new(env!("CARGO_BIN_EXE_zenith-installer"));
        let done = command.arg("--into").arg(&root).args(words).output().unwrap();
        (done.status.success(), serde_json::from_slice(&done.stdout).unwrap())
    };
    let nothing = json!({ "out": 0, "restored": [], "removed": [], "left": [] });
    for (asked, answer) in [
        ("--list", json!({ "in": [], "waiting": [] })),
        ("--restore", nothing.clone()),
        ("--make-way", json!({ "out": 0 })),
    ] {
        assert_eq!(does(&[asked]), (true, answer));
        assert!(fs::read_dir(&root).unwrap().count() == 4, "{asked} leaves nothing behind");
    }

    let install = ["--no-window", pack.to_str().unwrap()];
    let (is_fine, answer) = does(&install);
    assert!(is_fine && answer["in"][0]["title"] == "One", "{answer}");
    assert_eq!(does(&["--list"]), (true, answer));
    let restored = json!({ "out": 1, "restored": [TEXTS], "removed": [], "left": [] });
    assert_eq!(does(&["--restore"]), (true, restored));

    // `--make-way` isn't fooled by there being no `Own`.
    does(&install);
    assert_eq!(does(&["--make-way"]), (true, json!({ "out": 1 })));
    assert_eq!(does(&["--put-back"]).1["in"][0]["title"], "One");

    does(&install);
    fs::remove_file(root.join(TEXTS)).unwrap();
    fs::write(root.join(TEXTS), "by hand").unwrap();
    let (is_fine, answer) = does(&["--make-way"]);
    assert!(!is_fine && answer["changed"] == true, "{answer}");
    let (is_fine, answer) = does(&["--restore"]);
    assert!(is_fine && answer["left"][0]["file"] == TEXTS && answer["left"][0]["why"].is_string(), "{answer}");
    fs::write(root.join(TEXTS), &before[files_in(&game.root()).iter().position(|name| name == TEXTS).unwrap()])
        .unwrap();
    assert_eq!(does(&["--restore"]), (true, nothing));
    let now: Vec<_> = files_in(&root).into_iter().map(|name| fs::read(root.join(name)).unwrap()).collect();
    assert!(now == before);
}

#[cfg(unix)]
#[test]
fn it_says_that_it_needs_rights() {
    use std::os::unix::fs::PermissionsExt;
    let game = player();
    let pack = game.path("One.zmod");
    fs::write(&pack, words("One", 1, "").file()).unwrap();
    let may = |mode| fs::set_permissions(game.root(), fs::Permissions::from_mode(mode)).unwrap();
    may(0o555);
    let mut command = Command::new(env!("CARGO_BIN_EXE_zenith-installer"));
    let done = command.arg("--into").arg(game.root()).arg("--no-window").arg(&pack).output().unwrap();
    may(0o755);
    let answer: Json = serde_json::from_slice(&done.stdout).unwrap();
    assert!(!done.status.success() && answer["rights"] == true && answer.get("changed").is_none(), "{answer}");
}
