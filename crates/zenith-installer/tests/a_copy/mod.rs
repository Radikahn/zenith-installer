//! A made-up copy of the game and packs for it.

// Each test program has its own copy of this, and none needs all of it.
#![allow(dead_code)]

use std::fs;
use std::path::{Path, PathBuf};

use tempfile::TempDir;
use zenith_install::{Pack, Place};
use zenith_pack::{Made, TextStep};

use super::made_up::*;

/// What "Zenith with friends" makes, with nothing of its own in it, and a folder with something to drop.
pub struct Folder {
    folder: TempDir,
}

pub fn a_copy() -> Folder {
    let (folder, made) = (tempfile::tempdir().unwrap(), player());
    for name in files_in(&made.root()) {
        for part in ["Base", "Game"] {
            let to = folder.path().join(part).join(&name);
            fs::create_dir_all(to.parent().unwrap()).unwrap();
            fs::copy(made.root().join(&name), to).unwrap();
        }
    }
    Folder { folder }
}

impl Folder {
    pub fn root(&self) -> &Path {
        self.folder.path()
    }
    pub fn place(&self) -> Place {
        Place::of(self.root()).unwrap()
    }
    pub fn drops(&self, name: &str, pack: &Pack) -> PathBuf {
        let path = self.root().join(name);
        fs::write(&path, pack.file()).unwrap();
        path
    }
}

pub fn words(title: &str, number: u32, about: &str) -> Pack {
    let player = player();
    let steps = vec![TextStep::Ours { number, text: title.into() }];
    let mut list = one(&player, TEXTS, ENGLISH, vec![player.original(TEXTS, ENGLISH)], Made::Texts { of: 0, steps });
    (list.about.title, list.about.about) = (title.into(), about.into());
    read(list, &[])
}
