//! The box and the ball around corners that are stored already.
//!
//! Zenith measures them like this when it moves a part of the game's, and a pack only says by how much it moved. So here
//! the same has to come out, to the last bit and on every machine: it's only `+ - * /`, a square root and
//! rounding, which all give the one nearest result everywhere, written out one after the other, with nothing of a library
//! that could do two of them at once.

/// The lowest and the highest number of each axis.
fn ends(places: &[[f64; 3]]) -> Option<([f64; 3], [f64; 3])> {
    let mut ends = (*places.first()?, *places.first()?);
    for place in places {
        for (n, value) in place.iter().enumerate() {
            ends.0[n] = ends.0[n].min(*value);
            ends.1[n] = ends.1[n].max(*value);
        }
    }
    Some(ends)
}

/// A box that isn't turned, with all of these in it. `None` without any.
///
/// Its center is stored in few bits. So how far it goes is measured from where the center is then, and rounded up.
pub(crate) fn box_around(places: &[[f64; 3]]) -> Option<[u8; 16]> {
    let (low, high) = ends(places)?;
    let center = [0, 1, 2].map(|n| (low[n] + high[n]) / 2.0);
    let mut reach = 2.0;
    let short = |value: f64, reach: f64| (value / reach * 32768.0).round_ties_even();
    while center.iter().any(|value| short(*value, reach).abs() > 32767.0) {
        reach *= 2.0;
    }
    let center = center.map(|value| short(value, reach));
    let half = [0, 1, 2].map(|n| {
        let stored = center[n] / 32768.0 * reach;
        (high[n] - stored).max(stored - low[n])
    });
    let (mut unit, mut exponent) = (2.0 / 256.0, 128u8);
    while half.iter().any(|value| (value / unit).ceil() > 255.0) {
        unit *= 2.0;
        exponent += 1;
    }
    let [[x, x_high], [y, y_high], [z, z_high]] = center.map(|value| (value as i16).to_le_bytes());
    let [width, height, depth] = half.map(|value| (value / unit).ceil() as u8);
    // The upper half of a float.
    let [_, _, reach, reach_high] = (reach as f32).to_le_bytes();
    Some([x, x_high, reach, reach_high, z, z_high, y, y_high, depth, height, width, exponent, 126, 0, 0, 0])
}

/// The center and the radius of a ball with all of these in it, around the middle of the box. `None` without any.
///
/// The radius is measured from where the center is with 32 bits, and if it's smaller with 32 bits itself, it's the next
/// larger number.
pub(crate) fn ball_around(places: &[[f64; 3]]) -> Option<([f32; 3], f32)> {
    let (low, high) = ends(places)?;
    let center = [0, 1, 2].map(|n| ((low[n] + high[n]) / 2.0) as f32);
    let mut farthest = 0.0f64;
    for place in places {
        let [x, y, z] = [0, 1, 2].map(|n| place[n] - f64::from(center[n]));
        farthest = farthest.max((x * x + y * y + z * z).sqrt());
    }
    let radius = farthest as f32;
    Some((center, if f64::from(radius) < farthest { radius.next_up() } else { radius }))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As 16 bits are read.
    fn place(steps: [i16; 3]) -> [f64; 3] {
        steps.map(|step| f64::from(step) / 32767.0 * 10.0)
    }

    /// Many sets of corners all over what 16 bits reach, always the same ones.
    fn sets() -> impl Iterator<Item = Vec<[f64; 3]>> {
        let mut last = 1u32;
        let mut next = move || {
            last = last.wrapping_mul(1_103_515_245).wrapping_add(12345);
            (last >> 16) as i16
        };
        (0..3000).map(move |n| {
            // From the size of a bolt to that of a car.
            let smaller = 1i16 << (n % 12);
            let middle = [next(), next(), next()].map(|step| step / 2);
            (0..=n % 9).map(|_| place(middle.map(|step| step + next() / 2 / smaller))).collect()
        })
    }

    /// The program that makes packs measures the same sets, and has the same sum of all that comes out in its test. So the
    /// two calculate the same to the last bit, on whatever this runs.
    #[test]
    fn both_programs_measure_the_same() {
        let mut sum = 0xCBF2_9CE4_8422_2325u64;
        for places in sets() {
            let (center, radius) = ball_around(&places).unwrap();
            let ball = center.into_iter().chain([radius]).flat_map(f32::to_le_bytes);
            for byte in box_around(&places).unwrap().into_iter().chain(ball) {
                sum = (sum ^ u64::from(byte)).wrapping_mul(0x0100_0000_01B3);
            }
        }
        assert_eq!(sum, 7_530_197_329_777_746_087);
    }

    /// Bytes that a few lines of Python gave: another program has to get the same.
    #[test]
    fn the_same_corners_give_the_same_bytes() {
        let places = [place([3277, 0, -6553]), place([6553, 3277, 0])];
        assert_eq!(box_around(&places).unwrap(), [0, 96, 0, 64, 1, 192, 1, 32, 128, 65, 64, 128, 126, 0, 0, 0]);
        assert_eq!(box_around(&[]), None);
        assert_eq!(ball_around(&[]), None);
        assert_eq!(ball_around(&[place([0; 3])]), Some(([0.0; 3], 0.0)));
    }
}
