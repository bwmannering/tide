//! Tide's icon: a moon with two waves crossing in front of it. It is drawn from shapes, so it can wear any colors at any size.

/// The box behind it, the moon, the wave behind and the wave in front.
pub type Dress = [u32; 4];

/// What it wears where there is no theme to match.
pub const DEEP: Dress = [0x101d24, 0xe6d8bb, 0x3b8f8f, 0x56cda2];

/// Where the picture is 256 wide, the moon is this far from the middle to its edge.
const MOON: f64 = 84.0;
/// How much bigger it is shown in its box, and without one, where it fills the picture.
const IN_BOX: f64 = 106.0 / MOON;
const ALONE: f64 = 127.0 / MOON;
/// The top of each wave, as two curves from the left edge to the right one.
const BEHIND: [(f64, f64); 7] = [(0.0, 172.0), (40.0, 176.0), (84.0, 170.0), (124.0, 156.0), (164.0, 142.0), (212.0, 134.0), (256.0, 150.0)];
const FRONT: [(f64, f64); 7] = [(0.0, 180.0), (44.0, 160.0), (92.0, 160.0), (132.0, 178.0), (172.0, 196.0), (216.0, 196.0), (256.0, 174.0)];

/// How high a wave stands at `x`.
fn top(wave: &[(f64, f64); 7], x: f64) -> f64 {
    let half = if x <= wave[3].0 { &wave[..4] } else { &wave[3..] };
    let at = |t: f64, of: fn(&(f64, f64)) -> f64| {
        let u = 1.0 - t;
        u * u * u * of(&half[0]) + 3.0 * u * u * t * of(&half[1]) + 3.0 * u * t * t * of(&half[2]) + t * t * t * of(&half[3])
    };
    // They only ever go to the right, so halving finds the place.
    let (mut low, mut high) = (0.0, 1.0);
    for _ in 0..24 {
        let mid = (low + high) / 2.0;
        if at(mid, |p| p.0) < x {
            low = mid;
        } else {
            high = mid;
        }
    }
    at(low, |p| p.1)
}

/// The icon `size` pixels wide, as red, green, blue and how solid. Without its box the moon fills the picture.
pub fn draw(size: usize, dress: Dress, boxed: bool) -> Vec<u8> {
    /// Looks at each pixel in this many places across and down, which makes the edges smooth.
    const FINE: usize = 8;
    let wide = size * FINE;
    let grow = if boxed { IN_BOX } else { ALONE };
    let place = |i: usize| (i as f64 + 0.5) * 256.0 / wide as f64;
    let inner = |v: f64| (v - 128.0) / grow + 128.0;
    let tops: Vec<(f64, f64)> = (0..wide).map(|x| inner(place(x)).clamp(0.0, 256.0)).map(|x| (top(&BEHIND, x), top(&FRONT, x))).collect();
    let color = |x: usize, y: usize| {
        let (px, py) = (place(x), place(y));
        let (mx, my) = (inner(px), inner(py));
        if (mx - 128.0).hypot(my - 128.0) <= MOON {
            return Some(dress[if my >= tops[x].1 { 3 } else if my >= tops[x].0 { 2 } else { 1 }]);
        }
        // A square with round corners.
        let past = |v: f64| ((v - 128.0).abs() - 70.0).max(0.0);
        (boxed && past(px).hypot(past(py)) <= 58.0).then_some(dress[0])
    };
    let mut out = Vec::with_capacity(size * size * 4);
    for y in 0..size {
        for x in 0..size {
            let (mut sum, mut hits) = ([0u32; 3], 0u32);
            for c in (0..FINE * FINE).filter_map(|i| color(x * FINE + i % FINE, y * FINE + i / FINE)) {
                hits += 1;
                for (s, shift) in sum.iter_mut().zip([16, 8, 0]) {
                    *s += c >> shift & 255;
                }
            }
            out.extend(sum.map(|s| (s / hits.max(1)) as u8));
            out.push((hits * 255 / (FINE * FINE) as u32) as u8);
        }
    }
    out
}

/// The icon as a drawing for a page. `id` has to be its own on that page.
pub fn svg(id: &str, dress: Dress, boxed: bool) -> String {
    let [back, moon, behind, front] = dress.map(|c| format!("#{c:06x}"));
    let line = |w: &[(f64, f64); 7]| {
        let p = w.map(|(x, y)| format!("{x} {y}"));
        format!("M{}C{} {} {} {} {} {}V256H0z", p[0], p[1], p[2], p[3], p[4], p[5], p[6])
    };
    let (back, grow) = if boxed { (format!("<rect width=\"256\" height=\"256\" rx=\"58\" fill=\"{back}\"/>"), IN_BOX) } else { (String::new(), ALONE) };
    format!(
        "<svg viewBox=\"0 0 256 256\" aria-hidden=\"true\"><clipPath id=\"{id}\"><circle cx=\"128\" cy=\"128\" r=\"{MOON}\"/></clipPath>{back}\
         <g transform=\"translate(128 128) scale({grow}) translate(-128 -128)\"><g clip-path=\"url(#{id})\"><circle cx=\"128\" cy=\"128\" r=\"86\" fill=\"{moon}\"/>\
         <path d=\"{}\" fill=\"{behind}\"/><path d=\"{}\" fill=\"{front}\"/></g></g></svg>",
        line(&BEHIND),
        line(&FRONT)
    )
}

/// An icon file for Windows, with every size it asks for.
pub fn file(dress: Dress, boxed: bool) -> Vec<u8> {
    const SIZES: [usize; 8] = [256, 64, 48, 40, 32, 24, 20, 16];
    let mut head = vec![0, 0, 1, 0, SIZES.len() as u8, 0];
    let mut body = Vec::new();
    for size in SIZES {
        // The picture goes from the bottom up, and after it comes an empty mask from before pictures could be see-through.
        let mask = size.div_ceil(32) * 4 * size;
        let long = 40 + size * size * 4 + mask;
        let at = 6 + 16 * SIZES.len() + body.len();
        head.extend([size as u8, size as u8, 0, 0, 1, 0, 32, 0]);
        head.extend((long as u32).to_le_bytes());
        head.extend((at as u32).to_le_bytes());
        for n in [40, size as u32, size as u32 * 2, 1 | 32 << 16, 0, 0, 0, 0, 0, 0] {
            body.extend(n.to_le_bytes());
        }
        for row in draw(size, dress, boxed).chunks(size * 4).rev() {
            body.extend(row.chunks(4).flat_map(|p| [p[2], p[1], p[0], p[3]]));
        }
        body.resize(body.len() + mask, 0);
    }
    head.extend(body);
    head
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_icon_is_a_moon_over_two_waves() {
        for (size, boxed) in [(16, true), (16, false), (64, true), (64, false)] {
            let all = draw(size, DEEP, boxed);
            assert_eq!(all.len(), size * size * 4);
            let at = |x: f64, y: f64| {
                let i = ((y * size as f64) as usize * size + (x * size as f64) as usize) * 4;
                (u32::from_be_bytes([0, all[i], all[i + 1], all[i + 2]]), all[i + 3])
            };
            assert_eq!(at(0.5, 0.3), (DEEP[1], 255), "moon");
            assert_eq!(at(0.45, 0.84), (DEEP[3], 255), "wave in front");
            assert_eq!(at(0.0, 0.0).1, 0, "corners are see-through");
            assert_eq!(at(0.5, 0.04).0, if boxed { DEEP[0] } else { DEEP[1] });
        }
        let big = draw(256, DEEP, true);
        assert_eq!(big[(155 * 256 + 190) * 4..][..4], [0x3b, 0x8f, 0x8f, 255], "wave behind");
    }

    #[test]
    fn the_icon_file_says_where_each_size_is() {
        let all = file(DEEP, true);
        let n = |at: usize| u32::from_le_bytes(all[at..at + 4].try_into().unwrap()) as usize;
        let mut end = 6 + 16 * 8;
        for i in 0..8 {
            assert_eq!(n(6 + i * 16 + 12), end);
            assert_eq!(n(end), 40);
            end += n(6 + i * 16 + 8);
        }
        assert_eq!(end, all.len());
    }
}
