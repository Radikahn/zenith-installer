//! How an original is known, without a byte of it in the pack.

use sha2::{Digest, Sha256};
use zenith_formats::Resource;

use crate::form::Original;
use crate::{Parts, Result};

/// A resource with fewer bytes than this that aren't 0 has no sum. The sum of a single number or of a yes or no gives it
/// away, because one can try them all.
pub const FEWEST_BYTES: usize = 32;

/// What a pack says about an original, so that it can be told from another.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sum {
    /// All its bytes, unpacked.
    pub size: u64,
    /// 64 hexadecimal digits, or `None` if there's too little in it.
    pub sum: Option<String>,
}

impl Sum {
    pub(crate) fn fits(&self, original: &Original) -> bool {
        self.size == original.size && self.sum == original.sum
    }
}

/// SHA-256 over the type, then for the data, the imports and the graphics the length of each and what's in it. All
/// numbers little endian: 4 bytes for the type, 8 for a length.
pub fn sum_of(resource: &Resource) -> Result<Sum> {
    let parts = Parts::of(resource)?;
    let parts = [&parts.data, &parts.imports, &parts.graphics];
    let mut sum = Sha256::new();
    sum.update(resource.kind().0.to_le_bytes());
    for part in parts {
        sum.update((part.len() as u64).to_le_bytes());
        sum.update(part);
    }
    let there = parts.into_iter().flatten().filter(|byte| **byte != 0).take(FEWEST_BYTES).count();
    let digits = sum.finalize().iter().map(|byte| format!("{byte:02x}")).collect();
    Ok(Sum {
        size: parts.into_iter().map(|part| part.len() as u64).sum(),
        sum: (there == FEWEST_BYTES).then_some(digits),
    })
}
