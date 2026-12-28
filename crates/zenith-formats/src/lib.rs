//! The files of Need for Speed: Most Wanted (2012, PC) as values, and back to the same bytes.
//!
//! This crate knows formats and nothing else: no folders and no windows. It's the Rust port of a Python library, which was
//! proved in the running game.
//!
//! | What | Where to start |
//! |---|---|
//! | A bundle (`.BNDL`), which is what nearly every file of the game is | [`Bundle`] |
//! | Only the list of what's in a bundle, without its data | [`Directory`] |
//! | One resource: its data, its graphics block, what it points at | [`Resource`] |
//! | A resource's ID, and the number from the game's database in it | [`ResourceId`], [`DatabaseId`] |
//! | What sort of thing a resource is | [`ResourceType`] |
//! | Objects of the game's database, to read and to change | [`genesys`] |
//! | Names of the database's fields | [`NameHash`], [`Names`] |
//! | The list of cars | [`vehicles`] |
//! | The game's texts, in fourteen languages | [`texts`] |
//! | The places in the world where something happens | [`triggers`] |
//! | Jack spots and races for a new car | [`gameplay`] |
//! | What burns, smokes and sparks, and in which colours | [`effects`] |
//! | The state machine: what the game does next | [`states`] |
//! | What's sold separately, and which changes that rules out | [`sold`] |
//!
//! ```
//! use zenith_formats::{Bundle, Import, Resource, ResourceId, ResourceType};
//!
//! # fn main() -> zenith_formats::Result<()> {
//! let mut bundle = Bundle::new();
//! bundle.add(
//!     Resource::new(ResourceId::of_name("example"), ResourceType::MODEL, vec![0; 32])
//!         .with_imports([Import::handle(ResourceId::of_name("other"), 0x10)]),
//! )?;
//!
//! let file = bundle.to_bytes()?;
//! let again = Bundle::from_bytes(file)?;
//! assert_eq!(again.only(ResourceType::MODEL)?.imports()?[0].offset, 0x10);
//! # Ok(())
//! # }
//! ```
//!
//! **What you don't change comes back byte for byte.** That holds for every file of the game, and
//! reading checks it: what couldn't be written back the same is an [`Error`]. Files that other
//! tools wrote are often valid without having the usual form. For those there is a tolerant way
//! to read, which gives the same values with a list of [`Warning`]s.
//!
//! **Nothing is guessed.** A layout that this crate doesn't know is an error that says so.

mod bundle;
mod error;
pub mod genesys;
mod id;
mod names;
mod read;
mod resource_type;
pub mod sold;
pub mod states;
pub mod texts;
pub mod vehicles;

pub use bundle::{Bundle, BundleFlags, BundleVersion, Directory, Entry, Import, Main, Resource};
/// Data that can be cut and passed on without copying it. From the crate `bytes`.
pub use bytes::Bytes;
pub use error::{Error, ErrorKind, Result, Warning};
pub use id::{DatabaseId, ELEMENT_NUMBERS, OUR_NUMBERS, PROJECT_NUMBERS, ResourceId};
pub use names::{NameHash, NameSource, Names};
pub use resource_type::ResourceType;
