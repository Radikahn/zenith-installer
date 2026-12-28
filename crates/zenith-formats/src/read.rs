//! Numbers out of bytes. The PC's files are little endian throughout.

/// Four bytes at `at`. The caller has checked that they're there.
pub(crate) fn u32_at(data: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(data[at..at + 4].try_into().expect("four bytes"))
}

pub(crate) fn u16_at(data: &[u8], at: usize) -> u16 {
    u16::from_le_bytes(data[at..at + 2].try_into().expect("two bytes"))
}

pub(crate) fn u64_at(data: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(data[at..at + 8].try_into().expect("eight bytes"))
}

/// `N` numbers in a row.
pub(crate) fn u32s_at<const N: usize>(data: &[u8], at: usize) -> [u32; N] {
    std::array::from_fn(|n| u32_at(data, at + 4 * n))
}
