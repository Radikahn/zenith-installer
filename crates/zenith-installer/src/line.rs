//! The program without a window: one piece of work, and one line of JSON about it.
//!
//! "Zenith with friends" calls it like this, and so do tests. What's done now goes to the errors' output, line by line,
//! so that whoever started it can show it. The answer is the only thing on the other one.

use std::ffi::OsString;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use serde_json::{Value as Json, json};
use zenith_install::{Done, Error, Installer, Listed, Now, Place, State};

use crate::{Dropped, Program};

pub const HELP: &str = "\
zenith-installer --into FOLDER --no-window FILE...   puts these mods in
zenith-installer --into FOLDER --list                says which are in
zenith-installer --into FOLDER --take-out SUM        takes one out
zenith-installer --into FOLDER --make-way            takes all out, and remembers them
zenith-installer --into FOLDER --put-back            puts them in again

FOLDER is the one that \"Zenith with friends\" made, with \"Base\" and \"Game\" in it.";

/// What somebody asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Asked {
    Install(Vec<PathBuf>),
    List,
    TakeOut(String),
    MakeWay,
    PutBack,
}

/// The folder and what to do there. The error is what's wrong with the line.
pub fn read(given: Vec<OsString>) -> Result<(PathBuf, Asked), String> {
    let (mut into, mut asked, mut files) = (None, None, Vec::new());
    let mut given = given.into_iter();
    while let Some(word) = given.next() {
        let mut next = |what: &str| given.next().ok_or_else(|| format!("{what} is missing"));
        let new = match word.to_str() {
            Some("--into") => {
                into = Some(PathBuf::from(next("the folder")?));
                continue;
            }
            Some("--no-window") => Asked::Install(Vec::new()),
            Some("--list") => Asked::List,
            Some("--take-out") => Asked::TakeOut(next("the sum")?.to_string_lossy().into_owned()),
            Some("--make-way") => Asked::MakeWay,
            Some("--put-back") => Asked::PutBack,
            Some(other) if other.starts_with("--") => return Err(format!("nothing here is called {other}")),
            _ => {
                files.push(PathBuf::from(word));
                continue;
            }
        };
        if asked.replace(new).is_some() {
            return Err("that's more than one thing at once".to_owned());
        }
    }
    let into = into.ok_or("the folder is missing: --into FOLDER")?;
    match asked {
        Some(Asked::Install(_)) if files.is_empty() => Err("no file is named".to_owned()),
        Some(Asked::Install(_)) => Ok((into, Asked::Install(files))),
        Some(asked) if files.is_empty() => Ok((into, asked)),
        Some(_) => Err("files only go with --no-window".to_owned()),
        None => Err("it doesn't say what to do".to_owned()),
    }
}

/// Reads the line, does it and says what came of it.
pub fn run(program: &Program, given: Vec<OsString>) -> ExitCode {
    let (answer, code) = match read(given) {
        Ok((into, asked)) => match answer(program, &into, asked, &mut |line| eprintln!("{line}")) {
            Ok(answer) => (answer, ExitCode::SUCCESS),
            Err(error) => (problem(&error), ExitCode::FAILURE),
        },
        Err(why) => {
            eprintln!("{HELP}");
            (json!({ "problem": why }), ExitCode::FAILURE)
        }
    };
    // Whoever started it may be gone.
    let _ = writeln!(std::io::stdout(), "{answer}");
    code
}

fn problem(error: &Error) -> Json {
    let mut answer = json!({ "problem": error.to_string() });
    if error.is_changed() {
        answer["changed"] = true.into();
    }
    answer
}

pub fn answer(program: &Program, into: &Path, asked: Asked, tell: &mut dyn FnMut(&str)) -> Result<Json, Error> {
    // The same line again only says that it goes on.
    let mut last = String::new();
    let mut tell = |now: Now| {
        if now.what != last {
            tell(now.what);
            now.what.clone_into(&mut last);
        }
        true
    };
    // Before the first time there's nothing to make way for.
    if asked == Asked::MakeWay && !into.join("Own/added-mods").is_dir() {
        return Ok(json!({ "out": 0 }));
    }
    let mut copy = Installer::open(Place::of(into)?)?;
    match asked {
        Asked::List => Ok(listed(&copy)),
        Asked::MakeWay => Ok(json!({ "out": copy.make_way(&mut tell)? })),
        Asked::PutBack => {
            let done = copy.put_back(&mut tell)?;
            Ok(with(listed(&copy), &done, Vec::new()))
        }
        Asked::TakeOut(sum) => {
            let done = copy.take_out(&sum, &mut tell)?;
            Ok(with(listed(&copy), &done, Vec::new()))
        }
        Asked::Install(files) => {
            let (mut packs, mut below, mut unread) = (Vec::new(), None, Vec::new());
            for file in files {
                match program.dropped(&file) {
                    Ok(Dropped::More(more)) => below = Some(more),
                    Ok(Dropped::Mods(found)) => {
                        for one in found {
                            match one.pack {
                                Ok(pack) => packs.push(pack),
                                Err(error) => unread.push(json!({ "file": one.name, "why": error.to_string() })),
                            }
                        }
                    }
                    Err(error) => unread.push(json!({ "file": file.display().to_string(), "why": error.to_string() })),
                }
            }
            let mut done = below.map_or_else(|| Ok(Done::default()), |more| more.install(&mut copy, &mut tell))?;
            if !packs.is_empty() {
                let more = copy.install(&packs, &mut tell)?;
                done.refused.extend(more.refused);
                done.notes.extend(more.notes);
            }
            Ok(with(listed(&copy), &done, unread))
        }
    }
}

fn listed(copy: &Installer) -> Json {
    let all = |state: State| -> Vec<Json> {
        let one = |pack: &Listed| {
            let Listed { sum, title, author, version, why, .. } = pack;
            let mut said = json!({ "title": title, "version": version, "author": author, "sum": sum });
            if let Some(why) = why {
                said["why"] = why.clone().into();
            }
            said
        };
        copy.lowest().into_iter().chain(copy.packs()).filter(|pack| pack.state == state).map(one).collect()
    };
    json!({ "in": all(State::In), "waiting": all(State::Waiting) })
}

fn with(mut answer: Json, done: &Done, mut refused: Vec<Json>) -> Json {
    let one = |one: &zenith_install::Refused| json!({ "title": one.title, "version": one.version, "why": one.why });
    refused.extend(done.refused.iter().map(one));
    for (name, list) in [("refused", refused), ("notes", done.notes.iter().map(|note| json!(note)).collect())] {
        if !list.is_empty() {
            answer[name] = list.into();
        }
    }
    answer
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::PROGRAM;

    fn line(words: &[&str]) -> Result<(PathBuf, Asked), String> {
        read(words.iter().map(OsString::from).collect())
    }

    #[test]
    fn what_a_line_asks_for() {
        let there = |asked| Ok((PathBuf::from("C:\\Zenith"), asked));
        assert_eq!(line(&["--into", "C:\\Zenith", "--make-way"]), there(Asked::MakeWay));
        assert_eq!(line(&["--put-back", "--into", "C:\\Zenith"]), there(Asked::PutBack));
        assert_eq!(line(&["--into", "C:\\Zenith", "--take-out", "ab"]), there(Asked::TakeOut("ab".into())));
        let files = vec!["a.zmod".into(), "b.zip".into()];
        assert_eq!(line(&["--into", "C:\\Zenith", "--no-window", "a.zmod", "b.zip"]), there(Asked::Install(files)));
        for wrong in [
            &["--make-way"][..],
            &["--into"],
            &["--into", "a"],
            &["--into", "a", "--list", "--make-way"],
            &["--into", "a", "--list", "b.zmod"],
            &["--into", "a", "--no-window"],
            &["--into", "a", "--other"],
        ] {
            assert!(line(wrong).is_err(), "{wrong:?}");
        }
    }

    #[test]
    fn without_a_copy() {
        let folder = tempfile::tempdir().unwrap();
        let mut tell = |_: &str| {};
        assert_eq!(answer(&PROGRAM, folder.path(), Asked::MakeWay, &mut tell).unwrap(), json!({ "out": 0 }));
        for asked in [Asked::PutBack, Asked::List] {
            let error = answer(&PROGRAM, folder.path(), asked, &mut tell).unwrap_err();
            assert!(problem(&error)["problem"].as_str().unwrap().contains("Zenith with friends"));
            assert_eq!(problem(&error).get("changed"), None);
        }
    }
}
