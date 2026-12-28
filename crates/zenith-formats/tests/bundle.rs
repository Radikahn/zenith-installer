//! The bundle format, with made-up bundles. Needs no game files.

use zenith_formats::{
    Bundle, BundleFlags, Directory, ErrorKind, Import, Resource, ResourceId, ResourceType as Type, Result,
};

const OBJECT: ResourceId = ResourceId(0x0100_0000_0000_0007);
const TYPE: ResourceId = ResourceId(3);
const TEXTURE: ResourceId = ResourceId(2);

fn pixels() -> Vec<u8> {
    (0..768).map(|n| n as u8).collect()
}

fn example(flags: BundleFlags) -> Bundle {
    let mut bundle = Bundle::new();
    bundle.flags = flags;
    bundle.streams[0] = "GRAPHICS".into();
    bundle.streams[1] = "SOUND".into();
    let imports = [Import::handle(ResourceId(3), 0), Import::pointer(ResourceId(9), 8)];
    bundle.add(Resource::new(TEXTURE, Type::TEXTURE, vec![b't'; 48]).with_graphics(pixels()).in_stream(1)).unwrap();
    bundle.add(Resource::new(OBJECT, Type::GENESYS_OBJECT, vec![b'b'; 32]).with_imports(imports)).unwrap();
    bundle.add(Resource::new(TYPE, Type::GENESYS_TYPE, vec![b'a'; 40])).unwrap();
    bundle
}

/// Packed, and as it lies in memory.
const BOTH: [BundleFlags; 2] = [BundleFlags::COMPRESSED, BundleFlags::empty()];

fn file(flags: BundleFlags) -> Vec<u8> {
    example(flags).to_bytes().unwrap()
}

fn put(file: &mut [u8], at: usize, value: u32) {
    file[at..at + 4].copy_from_slice(&value.to_le_bytes());
}

fn find(file: &[u8], what: &[u8]) -> usize {
    file.windows(what.len()).position(|each| each == what).unwrap()
}

#[test]
fn what_is_written_can_be_read() -> Result<()> {
    for flags in BOTH {
        let bundle = Bundle::from_bytes(file(flags))?;
        let order: Vec<_> = bundle.iter().map(|each| (each.stream(), each.id())).collect();
        assert_eq!(order, [(0, TYPE), (0, OBJECT), (1, TEXTURE)]);

        let object = bundle.require(OBJECT)?;
        assert_eq!(object.data()?.as_ref(), [b'b'; 32]);
        assert_eq!(object.imports()?, [Import::handle(ResourceId(3), 0), Import::pointer(ResourceId(9), 8)]);
        assert_eq!(bundle.require(TEXTURE)?.graphics_size(), pixels().len());
        assert_eq!(bundle.require(TEXTURE)?.graphics()?.as_ref(), pixels());
        assert_eq!(bundle.streams, ["GRAPHICS", "SOUND", "", ""]);
        assert_eq!(bundle.to_bytes()?, file(flags));
    }
    Ok(())
}

#[test]
fn a_list_of_what_is_inside_needs_no_data() -> Result<()> {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("example");
    for flags in BOTH {
        example(flags).write(&path)?;
        let directory = Directory::read(&path)?;
        let sizes: Vec<_> =
            directory.entries().iter().map(|each| (each.id, each.data_size(), each.graphics_size())).collect();
        assert_eq!(sizes, [(TYPE, 40, 0), (OBJECT, 32, 0), (TEXTURE, 48, 768)]);
        assert_eq!(directory.streams, example(flags).streams);

        // One resource alone, and all main blocks, are the same as in the whole bundle.
        let bundle = Bundle::read(&path)?;
        for ((entry, main), whole) in directory.read_mains(&path)?.zip(&bundle) {
            let main = main?;
            assert_eq!((entry.id, &main.data, main.imports.as_slice()), (whole.id(), whole.data()?, whole.imports()?));
            assert!(directory.read_resource(&path, entry)?.same_content(whole)?);
        }
    }
    Ok(())
}

#[test]
fn unpacked_data_is_aligned() {
    let file = file(BundleFlags::empty());
    assert_eq!(find(&file, &pixels()) % 128, 0);
    assert_eq!(find(&file, &[b'b'; 32]) % 16, 0);
}

#[test]
fn changes_are_written_and_the_rest_stays() -> Result<()> {
    let mut bundle = Bundle::from_bytes(file(BundleFlags::COMPRESSED))?;
    bundle.get_mut(TYPE).unwrap().set_data("changed!")?;
    bundle.get_mut(OBJECT).unwrap().set_imports(vec![Import::handle(ResourceId(5), 4)])?;
    let again = Bundle::from_bytes(bundle.to_bytes()?)?;
    assert_eq!(again.require(TYPE)?.data()?.as_ref(), b"changed!");
    assert_eq!(again.require(OBJECT)?.imports()?, [Import::handle(ResourceId(5), 4)]);
    assert_eq!(again.require(OBJECT)?.data()?.as_ref(), [b'b'; 32]);
    assert!(again.require(TEXTURE)?.same_content(example(BundleFlags::COMPRESSED).require(TEXTURE)?)?);

    // Other data keeps the imports.
    bundle.get_mut(OBJECT).unwrap().set_data(vec![b'c'; 48])?;
    let again = Bundle::from_bytes(bundle.to_bytes()?)?;
    assert_eq!(again.require(OBJECT)?.data()?.as_ref(), [b'c'; 48]);
    assert_eq!(again.require(OBJECT)?.imports()?.len(), 1);
    Ok(())
}

#[test]
fn a_bundle_can_be_unpacked_and_packed_again() -> Result<()> {
    let mut bundle = Bundle::from_bytes(file(BundleFlags::COMPRESSED))?;
    bundle.flags = BundleFlags::empty();
    let unpacked = bundle.to_bytes()?;
    assert_eq!(unpacked, file(BundleFlags::empty()));
    let mut bundle = Bundle::from_bytes(unpacked)?;
    bundle.flags = BundleFlags::COMPRESSED;
    assert_eq!(bundle.to_bytes()?, file(BundleFlags::COMPRESSED));
    Ok(())
}

#[test]
fn a_copy_is_independent() -> Result<()> {
    let mut bundle = Bundle::from_bytes(file(BundleFlags::COMPRESSED))?;
    let copy = bundle.require(TYPE)?.copy_as(ResourceId(4));
    bundle.add(copy)?.set_data("other")?;
    let again = Bundle::from_bytes(bundle.to_bytes()?)?;
    assert_eq!(again.require(TYPE)?.data()?.as_ref(), [b'a'; 40]);
    assert_eq!(again.require(ResourceId(4))?.data()?.as_ref(), b"other");
    Ok(())
}

#[test]
fn an_id_may_be_in_several_streams_but_once_in_each() -> Result<()> {
    let mut bundle = example(BundleFlags::COMPRESSED);
    let error = bundle.add(Resource::new(TYPE, Type::MODEL, "")).unwrap_err();
    assert_eq!(error.to_string(), "resource 0000000000000003: there is one already in stream 0");

    bundle.add(Resource::new(TYPE, Type::MODEL, "sound").in_stream(1))?;
    bundle.add(Resource::new(ResourceId(1), Type::MODEL, "physics").in_stream(3))?;
    let mut again = Bundle::from_bytes(bundle.to_bytes()?)?;
    assert_eq!(again.require(TYPE)?.stream(), 0);
    assert_eq!(again.get_in(1, TYPE).unwrap().data()?.as_ref(), b"sound");
    assert_eq!(again.require(ResourceId(1))?.data()?.as_ref(), b"physics");
    assert!(again.get(ResourceId(4)).is_none());

    assert!(again.remove(1, TYPE).is_some() && again.remove(1, TYPE).is_none());
    assert!(again.contains(TYPE));
    assert!(bundle.add(Resource::new(ResourceId(1), Type::MODEL, "").in_stream(4)).is_err());
    Ok(())
}

#[test]
fn a_swapped_resource_is_noticed_before_the_game_does() {
    let mut bundle = example(BundleFlags::COMPRESSED);
    *bundle.get_mut(TYPE).unwrap() = Resource::new(ResourceId(u64::MAX), Type::MODEL, "");
    assert_eq!(bundle.to_bytes().unwrap_err().kind(), ErrorKind::Invalid);
}

#[test]
fn the_only_one_of_a_type() -> Result<()> {
    let mut bundle = example(BundleFlags::COMPRESSED);
    assert_eq!(bundle.only(Type::TEXTURE)?.id(), TEXTURE);
    assert_eq!(bundle.only(Type::MODEL).unwrap_err().to_string(), "there is no Model in this bundle");
    bundle.add(Resource::new(ResourceId(77), Type::TEXTURE, ""))?;
    let error = bundle.only(Type::TEXTURE).unwrap_err();
    assert_eq!(error.to_string(), "expected one Texture in this bundle, found 2");
    Ok(())
}

#[test]
fn the_table_of_imports_is_aligned() -> Result<()> {
    let mut bundle = Bundle::new();
    bundle.add(Resource::new(TYPE, Type::MODEL, "123456789").with_imports([Import::handle(OBJECT, 0)]))?;
    let again = Bundle::from_bytes(bundle.to_bytes()?)?;
    assert_eq!(again.require(TYPE)?.data()?.as_ref(), b"123456789\0\0\0\0\0\0\0");
    assert_eq!(again.require(TYPE)?.imports()?, [Import::handle(OBJECT, 0)]);

    // A handle takes eight bytes and a pointer four, and both have to be within the data.
    for (import, fits) in [
        (Import::handle(OBJECT, 1), true),
        (Import::handle(OBJECT, 2), false),
        (Import::pointer(OBJECT, 5), true),
        (Import::pointer(OBJECT, 6), false),
    ] {
        bundle.get_mut(TYPE).unwrap().set_imports(vec![import])?;
        assert_eq!(bundle.to_bytes().is_ok(), fits, "{import:?}");
    }
    assert!(bundle.to_bytes().unwrap_err().to_string().contains("isn't within its data"));
    Ok(())
}

#[test]
fn a_damaged_file_is_refused() {
    let whole = file(BundleFlags::COMPRESSED);
    for length in [0, 3, 50, 200, 400] {
        for tolerant in [false, true] {
            let cut = whole[..length].to_vec();
            let result = if tolerant {
                Bundle::tolerant_from_bytes(cut).map(|_| ())
            } else {
                Bundle::from_bytes(cut).map(|_| ())
            };
            assert!(result.is_err(), "{length} bytes, tolerant: {tolerant}");
        }
    }
    let mut other_version = whole.clone();
    other_version[4] = 4;
    let error = Bundle::from_bytes(other_version).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::Unsupported);
    assert!(error.to_string().contains("version 4"));
}

#[test]
fn damaged_data_is_an_error_when_it_is_used() -> Result<()> {
    let mut damaged = file(BundleFlags::COMPRESSED);
    let start = 0x70 + 3 * 0x48;
    damaged[start..start + 4].fill(0xFF);
    let bundle = Bundle::from_bytes(damaged)?;
    let error = bundle.require(TYPE)?.data().unwrap_err();
    assert_eq!((error.kind(), error.resource()), (ErrorKind::Damaged, Some(TYPE)));
    assert!(bundle.require(OBJECT)?.data().is_ok());
    Ok(())
}

/// What other tools write: valid, but not the way the game's makers did.
mod by_other_tools {
    use super::*;

    /// Reads it both ways, and checks that it's refused in one and normal after the other.
    fn normalised(file: Vec<u8>, reason: &str) -> Result<Bundle> {
        let error = Bundle::from_bytes(file.clone()).unwrap_err();
        assert!(error.to_string().contains(reason), "{error}");
        let (bundle, warnings) = Bundle::tolerant_from_bytes(file)?;
        assert!(warnings.iter().any(|each| each.to_string().contains(reason)), "{warnings:?}");
        let again = Bundle::from_bytes(bundle.to_bytes()?)?;
        assert_eq!(again.len(), bundle.len());
        for (one, other) in again.iter().zip(&bundle) {
            assert_eq!(one.id(), other.id());
            assert!(one.same_content(other)?);
        }
        Ok(again)
    }

    #[test]
    fn resources_in_any_order() -> Result<()> {
        let mut file = file(BundleFlags::COMPRESSED);
        let (first, second) = file[0x70..0x70 + 2 * 0x48].split_at_mut(0x48);
        first.swap_with_slice(second);
        let bundle = normalised(file, "aren't sorted")?;
        assert_eq!(bundle.to_bytes()?, super::file(BundleFlags::COMPRESSED));
        Ok(())
    }

    #[test]
    fn a_list_that_starts_further_back() -> Result<()> {
        // As if there was something between the header and the list. Every place in the file moves.
        let mut file = file(BundleFlags::COMPRESSED);
        file.splice(0x70..0x70, [0; 0x60]);
        put(&mut file, 0x10, 0xD0);
        for at in [0x08, 0x14, 0x18, 0x1C, 0x20] {
            let value = u32::from_le_bytes(file[at..at + 4].try_into().unwrap());
            put(&mut file, at, value + 0x60);
        }
        let bundle = normalised(file, "laid out in another way")?;
        assert_eq!(bundle.to_bytes()?, super::file(BundleFlags::COMPRESSED));
        Ok(())
    }

    #[test]
    fn an_end_in_the_middle() -> Result<()> {
        let mut file = file(BundleFlags::COMPRESSED);
        put(&mut file, 0x08, 0x70 + 3 * 0x48 + 5);
        let bundle = normalised(file, "inside their data")?;
        assert!(bundle.trailer.is_empty());
        Ok(())
    }

    #[test]
    fn data_without_alignment() -> Result<()> {
        // The last block and the end move forward to where the one before it ends.
        let mut file = file(BundleFlags::empty());
        let (texture, graphics) = (find(&file, &[b't'; 48]), find(&file, &pixels()));
        assert!(graphics > texture + 48, "nothing to take out");
        file.drain(texture + 48..graphics);
        put(&mut file, 0x18, (texture + 48) as u32);
        let end = texture + 48 + pixels().len();
        file.truncate(end);
        [0x08, 0x1C, 0x20].iter().for_each(|at| put(&mut file, *at, end as u32));
        let bundle = normalised(file, "laid out in another way")?;
        assert_eq!(bundle.to_bytes()?, super::file(BundleFlags::empty()));
        Ok(())
    }

    #[test]
    fn something_in_a_gap() -> Result<()> {
        let mut file = file(BundleFlags::empty());
        let gap = find(&file, &pixels()) - 1;
        assert_eq!(file[gap], 0, "nothing to write in");
        file[gap] = 1;
        normalised(file, "laid out in another way")?;
        Ok(())
    }

    #[test]
    fn a_size_that_is_wrong() -> Result<()> {
        // As tools leave it that replace a texture. The game's own would have 768 there.
        for said in [700u32, 800] {
            let mut file = file(BundleFlags::COMPRESSED);
            put(&mut file, 0x70 + 2 * 0x48 + 0x0C, said | 4 << 28);
            let strict = Bundle::from_bytes(file.clone())?;
            assert!(strict.require(TEXTURE)?.graphics().is_err());

            let (bundle, warnings) = Bundle::tolerant_from_bytes(file)?;
            assert_eq!(warnings.len(), 1);
            assert_eq!(warnings[0].resource, Some(TEXTURE));
            assert!(warnings[0].message.contains(&format!("{said} bytes, but it has 768")));
            assert_eq!(bundle.to_bytes()?, super::file(BundleFlags::COMPRESSED));
        }
        Ok(())
    }

    #[test]
    fn data_that_cannot_be_read_does_not_hide_the_rest() -> Result<()> {
        let mut file = file(BundleFlags::COMPRESSED);
        let start = 0x70 + 3 * 0x48;
        file[start..start + 4].fill(0xFF);
        let (bundle, warnings) = Bundle::tolerant_from_bytes(file.clone())?;
        assert!(warnings[0].to_string().contains("can't be unpacked"), "{warnings:?}");
        assert!(bundle.require(OBJECT)?.data().is_ok());
        assert_eq!(bundle.to_bytes()?, file);
        Ok(())
    }

    #[test]
    fn one_resource_twice() -> Result<()> {
        let mut file = file(BundleFlags::COMPRESSED);
        file.copy_within(0x70..0x78, 0x70 + 0x48);
        let bundle = normalised(file, "more than once")?;
        assert_eq!(bundle.len(), 2);
        Ok(())
    }
}

#[test]
fn a_version_3_bundle_is_refused() {
    let mut header = vec![0u8; 0x30];
    header[..4].copy_from_slice(b"bnd2");
    put(&mut header, 4, 3);
    put(&mut header, 8, 1);
    let err = Bundle::from_bytes(header.clone()).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::Unsupported);
    assert!(err.to_string().contains("this build doesn't read"), "{err}");
    assert_eq!(Directory::from_bytes(&header).unwrap_err().kind(), ErrorKind::Unsupported);
}
