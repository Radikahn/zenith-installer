//! The list of a car's parts, where a pack leads some of them elsewhere and another mod has put something of its own in.
//!
//! The list is bytes with places that lead to the models. A pack can only change where those lead. Another mod may have
//! something to keep beside them, for a program of its own for example. It then makes room in the middle, and everything
//! behind that moves on. And it may lead places elsewhere itself, such as one to a body of its own. The two go together
//! if that's really all that the other mod has done, and if none of its places is one of the pack's. What it put there,
//! nobody has to know.

use std::collections::HashMap;

use zenith_formats::Import;

/// The bytes of a list, and where it leads.
pub(crate) type List<'a> = (&'a [u8], &'a [Import]);

/// Where all places of `there` lead once the pack's change from `old` to `new` is in it. `None` if they don't go
/// together.
///
/// `there` has to be `old`, at most with one stretch put in, in front of a place that leads somewhere. Without the
/// stretch, each word is the same, or a pointer to something behind it that has moved by its length. All places of `old`
/// are there, and all others are in the stretch. A place that the pack changes leads where it did in `old`, or already
/// where the pack leads it. The others may lead elsewhere, and still do.
pub(crate) fn over(old: List, there: List, new: List) -> Option<Vec<Import>> {
    let ((old_data, old_ways), (data, ways), (new_data, new_ways)) = (old, there, new);
    let longer = data.len().checked_sub(old_data.len())?;
    let is_whole = |size: usize| size.is_multiple_of(4);
    if !is_whole(longer) || !is_whole(old_data.len()) {
        return None;
    }
    let is_same_place = |(old, new): (&Import, &Import)| (old.offset, old.handle) == (new.offset, new.handle);
    if new_data != old_data || new_ways.len() != old_ways.len() || !old_ways.iter().zip(new_ways).all(is_same_place) {
        return None;
    }

    let mut lead: HashMap<usize, &Import> = HashMap::new();
    for way in ways {
        // Two at one place, and nobody knows which one counts.
        if lead.insert(way.offset as usize, way).is_some() {
            return None;
        }
    }
    // With nothing put in, the stretch is an empty one at the end.
    let begins =
        if longer == 0 { vec![old_data.len()] } else { old_ways.iter().map(|way| way.offset as usize).collect() };
    let mut best: Option<(usize, HashMap<usize, usize>)> = None;
    let mut is_one_of_two = false;
    for from in begins {
        if !is_whole(from) || !is_moved(old_data, data, from, longer) {
            continue;
        }
        let Some((elsewhere, places)) = places(old_ways, &lead, from, longer) else { continue };
        match &best {
            Some((least, _)) if *least < elsewhere => {}
            Some((least, others)) if *least == elsewhere => is_one_of_two |= *others != places,
            _ => (best, is_one_of_two) = (Some((elsewhere, places)), false),
        }
    }
    // The stretch could be at either, and nothing says at which.
    if is_one_of_two {
        return None;
    }

    let (_, places) = best?;
    let leads = |way: &Import| {
        let Some(n) = places.get(&(way.offset as usize)) else { return Some(*way) };
        let (old, new) = (old_ways[*n].id, new_ways[*n].id);
        let id = if way.id == old { new } else { way.id };
        // Both lead it elsewhere, and not to the same.
        (new == old || id == new).then_some(Import { id, ..*way })
    };
    ways.iter().map(leads).collect()
}

/// Which place of the old list each one is, by where it is now, if the stretch was put in at `from`, and how many lead
/// elsewhere. Those in the stretch aren't in it. `None` if it can't have been there.
fn places(
    old: &[Import],
    now: &HashMap<usize, &Import>,
    from: usize,
    longer: usize,
) -> Option<(usize, HashMap<usize, usize>)> {
    let (mut elsewhere, mut places) = (0, HashMap::new());
    for (n, old) in old.iter().enumerate() {
        let at = old.offset as usize;
        let at = if at < from { at } else { at + longer };
        let there = now.get(&at).filter(|there| there.handle == old.handle)?;
        elsewhere += usize::from(there.id != old.id);
        if places.insert(at, n).is_some() {
            return None;
        }
    }
    let is_put_in = |at: &usize| (from..from + longer).contains(at);
    now.keys().all(|at| places.contains_key(at) || is_put_in(at)).then_some((elsewhere, places))
}

/// Whether the words of `old` are all in `new`, with a stretch of this length put in at `from`.
fn is_moved(old: &[u8], new: &[u8], from: usize, longer: usize) -> bool {
    let (Some(front), Some(back)) = (new.get(..from), new.get(from + longer..)) else { return false };
    // A number that only happens to be as large as such a pointer is taken for one. Then the two don't go together.
    let leads_behind = from..old.len();
    let is_it = |(old, new)| new == if leads_behind.contains(&old) { old + longer } else { old };
    words(old).zip(words(front).chain(words(back))).all(is_it)
}

fn words(bytes: &[u8]) -> impl Iterator<Item = usize> {
    bytes.as_chunks().0.iter().map(|word| u32::from_le_bytes(*word) as usize)
}

#[cfg(test)]
mod tests {
    use zenith_formats::ResourceId;

    use super::*;

    const SIZE: usize = 64;
    const BEHIND: usize = 48;

    /// A list of 64 bytes. At 8 it points to 48, where two models are. At 16 there's another one, and at 24 a number.
    struct Made {
        data: Vec<u8>,
        ways: Vec<Import>,
    }

    impl Made {
        fn old() -> Self {
            let mut data = vec![0; SIZE];
            data[8..12].copy_from_slice(&(BEHIND as u32).to_le_bytes());
            data[24..28].copy_from_slice(&1.5f32.to_le_bytes());
            Self { data, ways: vec![lead(1, 16), lead(2, 48), lead(3, 52)] }
        }

        /// With so many bytes put in there, and all that's behind them moved.
        fn longer(from: usize, longer: usize) -> Self {
            let mut made = Self::old();
            made.data.splice(from..from, vec![0xAA; longer]);
            for way in made.ways.iter_mut().filter(|way| way.offset as usize >= from) {
                way.offset += longer as u32;
            }
            if from <= BEHIND {
                made.point(BEHIND + longer);
            }
            made
        }

        fn point(&mut self, to: usize) {
            self.data[8..12].copy_from_slice(&(to as u32).to_le_bytes());
        }

        fn with(mut self, id: u64, at: u32) -> Self {
            self.ways.push(lead(id, at));
            self
        }

        fn list(&self) -> List<'_> {
            (&self.data, &self.ways)
        }
    }

    fn lead(id: u64, at: u32) -> Import {
        Import::pointer(ResourceId(id), at)
    }

    /// What comes of it with a pack that leads the second and the third elsewhere.
    fn over(there: &Made) -> Option<Vec<Import>> {
        let (old, mut new) = (Made::old(), Made::old());
        (new.ways[1].id, new.ways[2].id) = (ResourceId(20), ResourceId(30));
        super::over(old.list(), there.list(), new.list())
    }

    #[test]
    fn what_another_mod_put_in_stays_there() {
        assert_eq!(over(&Made::longer(48, 32)), Some(vec![lead(1, 16), lead(20, 80), lead(30, 84)]));
        // With something that it leads to itself, first or last in the table.
        let there = Made::longer(48, 32).with(9, 60);
        assert_eq!(over(&there), Some(vec![lead(1, 16), lead(20, 80), lead(30, 84), lead(9, 60)]));
        let mut there = Made::longer(48, 32);
        there.ways.insert(0, lead(9, 48));
        assert_eq!(over(&there), Some(vec![lead(9, 48), lead(1, 16), lead(20, 80), lead(30, 84)]));
        // What's in the stretch is the other mod's own, also if it leads to one of the car's parts.
        let there = Made::longer(48, 32).with(3, 52);
        assert_eq!(over(&there), Some(vec![lead(1, 16), lead(20, 80), lead(30, 84), lead(3, 52)]));
        // In the middle of the two.
        assert_eq!(over(&Made::longer(52, 4)), Some(vec![lead(1, 16), lead(20, 48), lead(30, 56)]));
    }

    #[test]
    fn what_another_mod_leads_elsewhere_still_leads_there() {
        // Behind the stretch, in front of it, and with nothing put in at all. The first place isn't one of the pack's.
        let elsewhere = |mut there: Made| {
            there.ways[0].id = ResourceId(7);
            over(&there)
        };
        assert_eq!(elsewhere(Made::longer(16, 32)), Some(vec![lead(7, 48), lead(20, 80), lead(30, 84)]));
        assert_eq!(elsewhere(Made::longer(48, 32)), Some(vec![lead(7, 16), lead(20, 80), lead(30, 84)]));
        assert_eq!(elsewhere(Made::old()), Some(vec![lead(7, 16), lead(20, 48), lead(30, 52)]));
        assert_eq!(over(&Made::old()), Some(vec![lead(1, 16), lead(20, 48), lead(30, 52)]));
        // One that's already as the pack has it.
        let mut there = Made::longer(48, 32);
        there.ways[1].id = ResourceId(20);
        assert_eq!(elsewhere(there), Some(vec![lead(7, 16), lead(20, 80), lead(30, 84)]));
        let mut there = Made::old();
        there.ways[1].id = ResourceId(8);
        assert_eq!(over(&there), None);
    }

    #[test]
    fn a_stretch_that_could_be_at_either_of_two_places_is_refused() {
        // Four bytes put in between or in front of two places that follow each other, all zero. Of the three that lead
        // somewhere now, one is the other mod's.
        let (old, new) = ([lead(1, 4), lead(2, 8)], [lead(1, 4), lead(20, 8)]);
        let over = |ways: [Import; 3]| super::over((&[0; 16], &old), (&[0; 20], &ways), (&[0; 16], &new));
        assert_eq!(over([lead(9, 4), lead(1, 8), lead(2, 12)]), Some(vec![lead(9, 4), lead(1, 8), lead(20, 12)]));
        assert_eq!(over([lead(1, 4), lead(9, 8), lead(2, 12)]), Some(vec![lead(1, 4), lead(9, 8), lead(20, 12)]));
        assert_eq!(over([lead(7, 4), lead(9, 8), lead(2, 12)]), None);
        // Two are as good as each other, and a third is better. Then it's that one, whether it comes first or last.
        for back in [false, true] {
            let turned = |ways: [Import; 3]| if back { [ways[2], ways[1], ways[0]] } else { ways };
            let (old, new) =
                (turned([lead(1, 4), lead(2, 8), lead(3, 12)]), turned([lead(1, 4), lead(2, 8), lead(30, 12)]));
            let there = [lead(7, 4), lead(2, 8), lead(9, 12), lead(3, 16)];
            let came = super::over((&[0; 20], &old), (&[0; 24], &there), (&[0; 20], &new));
            assert_eq!(came, Some(vec![lead(7, 4), lead(2, 8), lead(9, 12), lead(30, 16)]));
        }
    }

    #[test]
    fn anything_else_does_not_go_together() {
        let changed = |change: &dyn Fn(&mut Made)| {
            let mut there = Made::longer(48, 32);
            change(&mut there);
            over(&there)
        };
        assert!(changed(&|_| {}).is_some());
        for (what, came) in [
            ("shorter", changed(&|there| there.data.truncate(SIZE - 4))),
            ("empty", changed(&|there| there.data.clear())),
            ("at the very beginning", over(&Made::longer(0, 16))),
            ("at the end", over(&Made::longer(SIZE, 16))),
            ("no whole words", over(&Made::longer(48, 30))),
            ("not on a word", over(&Made::longer(47, 32))),
            ("bytes at the end", changed(&|there| there.data.extend([0; 3]))),
            ("another number", changed(&|there| there.data[24] ^= 1)),
            ("another number behind it", changed(&|there| there.data[SIZE + 28] ^= 1)),
            ("a pointer that didn't move", changed(&|there| there.point(BEHIND))),
            ("a pointer that moved too far", changed(&|there| there.point(BEHIND + 36))),
            ("a place is missing", changed(&|there| there.ways.retain(|way| way.offset != 16))),
            ("a place behind it is missing", changed(&|there| there.ways.truncate(2))),
            ("a place twice", changed(&|there| there.ways.push(lead(3, 84)))),
            ("a place twice, and not the same", changed(&|there| there.ways.push(lead(7, 84)))),
            ("a new one in front", changed(&|there| there.ways.push(lead(9, 20)))),
            ("a new one behind", changed(&|there| there.ways.push(lead(9, 88)))),
            ("a new one outside of the list", changed(&|there| there.ways.push(lead(9, u32::MAX)))),
            ("one of the pack's leads elsewhere", changed(&|there| there.ways[2].id = ResourceId(7))),
            ("a handle", changed(&|there| there.ways[1].handle = true)),
            ("no places", changed(&|there| there.ways.clear())),
        ] {
            assert_eq!(came, None, "{what}");
        }
    }

    #[test]
    fn two_stretches_do_not_go_together() {
        for (first, second) in [(48, 32), (52, 32), (20, 32), (28, 8)] {
            let mut there = Made::longer(48, 32);
            let at = if first >= 48 { first + 32 } else { first };
            there.data.splice(at..at, vec![0xBB; second]);
            for way in there.ways.iter_mut().filter(|way| way.offset as usize >= at) {
                way.offset += second as u32;
            }
            // One right in front of what the first one moved is a single one with it.
            let is_one = first == 48;
            there.point(BEHIND + 32 + if first == 52 { 0 } else { second });
            assert_eq!(over(&there).is_some(), is_one, "{first}");
        }
    }

    /// Every list that's cut off somewhere, or has one byte or place of another, comes to an end without a panic.
    #[test]
    fn nothing_breaks_it() {
        let whole = Made::longer(48, 32).with(9, 60);
        for size in 0..whole.data.len() {
            let cut = Made { data: whole.data[..size].to_vec(), ways: whole.ways.clone() };
            assert_eq!(over(&cut), None, "{size}");
            let mut other = Made { data: whole.data.clone(), ways: whole.ways.clone() };
            other.data[size] ^= 0xFF;
            // What the other mod has in its stretch is its own.
            assert_eq!(over(&other).is_some(), (48..80).contains(&size), "{size}");
        }
        for n in 0..whole.ways.len() {
            for offset in (0..200).chain([u32::MAX - 3, u32::MAX]) {
                let mut other = Made { data: whole.data.clone(), ways: whole.ways.clone() };
                other.ways[n].offset = offset;
                let is_fine = offset == whole.ways[n].offset || n == 3 && (48..80).contains(&offset);
                assert_eq!(over(&other).is_some(), is_fine, "{n} at {offset}");
            }
        }
        // Whatever the unchanged one is: it's the game's, but nobody has to rely on that.
        for size in 0..8 {
            let old = vec![0; size];
            let ways = [lead(1, 0), lead(2, 6), lead(3, u32::MAX)];
            for more in 0..12 {
                drop(super::over((&old, &ways), (&vec![0; size + more], &ways), (&old, &ways)));
            }
        }
    }
}
