//! What Windows has to know about the program before it starts.

use embed_manifest::{embed_manifest, new_manifest};

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var_os("CARGO_CFG_WINDOWS").is_some() {
        // Never as administrator, or nobody could drop a file on it from their desktop. Sharp on every screen, with the
        // system's present buttons, and with paths as long as they come: that's what it sets if nobody says otherwise.
        embed_manifest(new_manifest("Zenith.Installer")).expect("the manifest can't be written");
    }
}
