//! The compression inside bundles: zlib streams, packed as hard as zlib can.

use std::io::Read;

use crate::{Error, Result};

/// Unpacks a block that has to have this size.
pub(crate) fn unpack(packed: &[u8], size: usize) -> Result<Vec<u8>> {
    // One byte more than expected is enough to see that a block is too long, and keeps a
    // damaged one from filling the memory.
    let data = unpack_at_most(packed, size, size + 1)?;
    if data.len() != size {
        let what = if data.len() > size { "more" } else { "less" };
        return Err(Error::damaged(format!("its data has {what} than the {size} bytes that the bundle says")));
    }
    Ok(data)
}

/// Unpacks a block whose size nobody is sure of, but no more than `most` bytes of it.
pub(crate) fn unpack_at_most(packed: &[u8], likely: usize, most: usize) -> Result<Vec<u8>> {
    let mut data = Vec::with_capacity(likely);
    match flate2::read::ZlibDecoder::new(packed).take(most as u64).read_to_end(&mut data) {
        Ok(_) => Ok(data),
        Err(error) => Err(Error::damaged(format!("its data can't be unpacked: {error}"))),
    }
}

/// Packs with zlib's best compression, as the game's makers did: every block of the game that I
/// tried gives its own bytes again. Other libraries unpack to the same data but pack to other
/// bytes, so this one calls zlib itself.
#[cfg(feature = "zlib-of-the-game")]
pub(crate) fn pack(data: &[u8]) -> Result<Vec<u8>> {
    let too_large = || Error::invalid(format!("{} bytes are too many for one resource", data.len()));
    let source_length: libz_sys::uLong = data.len().try_into().map_err(|_| too_large())?;
    // SAFETY: `compressBound` only calculates.
    let mut length = unsafe { libz_sys::compressBound(source_length) };
    let mut packed: Vec<u8> = Vec::with_capacity(length.try_into().map_err(|_| too_large())?);
    // SAFETY: `source` is valid for `source_length` bytes, and `packed` has room for `length`
    // bytes, which nobody else sees yet. zlib writes at most that many, and sets `length` to
    // how many it wrote.
    let status = unsafe {
        libz_sys::compress2(
            packed.as_mut_ptr(),
            &mut length,
            data.as_ptr(),
            source_length,
            libz_sys::Z_BEST_COMPRESSION,
        )
    };
    if status != libz_sys::Z_OK {
        // With enough room, which it has, only a lack of memory is left.
        return Err(Error::invalid(format!("zlib couldn't pack {} bytes (error {status})", data.len())));
    }
    // SAFETY: zlib reported success, so it wrote the first `length` bytes.
    unsafe { packed.set_len(length as usize) };
    Ok(packed)
}

/// Packs quickly, and to other bytes than the game's makers did: for files that only this run of the game reads.
#[cfg(not(feature = "zlib-of-the-game"))]
pub(crate) fn pack(data: &[u8]) -> Result<Vec<u8>> {
    let mut packed = Vec::new();
    match flate2::read::ZlibEncoder::new(data, flate2::Compression::fast()).read_to_end(&mut packed) {
        Ok(_) => Ok(packed),
        Err(error) => Err(Error::invalid(format!("{} bytes can't be packed: {error}", data.len()))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Numbers that repeat a little, so that a packer has choices to make.
    fn data() -> Vec<u8> {
        let mut state = 1u32;
        (0..100_000)
            .map(|_| {
                state = state.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                (state >> 16) as u8 & 0x0F
            })
            .collect()
    }

    #[test]
    fn what_is_packed_can_be_unpacked() {
        for data in [&b""[..], b"a", &data()] {
            assert_eq!(unpack(&pack(data).unwrap(), data.len()).unwrap(), data);
        }
    }

    #[cfg(feature = "zlib-of-the-game")]
    #[test]
    fn zlib_packs_like_the_one_in_python() {
        // From Python, over the same data: `zlib.crc32(zlib.compress(data, 9))`. If this fails,
        // some crate asked `libz-sys` for another zlib (its feature `zlib-ng`).
        let packed = pack(&data()).unwrap();
        assert_eq!((packed.len(), crc32fast::hash(&packed)), (57_556, 468_755_216));
    }

    #[test]
    fn a_wrong_size_is_noticed() {
        let packed = pack(b"twelve bytes").unwrap();
        assert!(unpack(&packed, 11).unwrap_err().to_string().contains("more than the 11 bytes"));
        assert!(unpack(&packed, 13).unwrap_err().to_string().contains("less than the 13 bytes"));
        assert!(unpack(&packed[..8], 12).is_err());
        assert!(unpack(b"not packed at all", 12).unwrap_err().to_string().contains("can't be unpacked"));
    }
}
