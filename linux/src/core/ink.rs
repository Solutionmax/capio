//! Dark letters on white out of any picture. Tesseract picks one limit between light and dark for a whole picture and loses
//! light words on a coloured button that way. Here only counts how far a pixel is from what is round it.

/// The window round a pixel, in points: wider than a letter, smaller than a button.
const ROUND: usize = 30;
/// It is worked out for one in so many points: what is behind letters is even.
const STEP: usize = 2;
const GAIN: u8 = 2;

/// `grey` has `w` by `h` pixels, `scale` of them in a point.
pub fn ink(grey: &[u8], w: usize, h: usize, scale: f64) -> Vec<u8> {
    let step = ((STEP as f64 * scale).round() as usize).max(1);
    let (across, down) = (w.div_ceil(step), h.div_ceil(step));
    let small: Vec<u8> = (0..across * down).map(|i| average(grey, w, h, (i % across * step, i / across * step), step)).collect();
    let behind = medians(&small, across, down, ROUND / STEP / 2);
    let far = |i: usize| grey[i].abs_diff(behind[i / w / step * across + i % w / step]);
    (0..w * h).map(|i| 255 - far(i).saturating_mul(GAIN)).collect()
}

/// Of the block that starts at `x`, `y`.
fn average(grey: &[u8], w: usize, h: usize, (x, y): (usize, usize), step: usize) -> u8 {
    let (right, bottom) = ((x + step).min(w), (y + step).min(h));
    let sum: usize = (y..bottom).flat_map(|row| &grey[row * w + x..row * w + right]).map(|v| usize::from(*v)).sum();
    (sum / ((right - x) * (bottom - y))) as u8
}

/// The middle value of the square `r` to every side of each pixel. The counts move along with it, so a wide one costs no more.
fn medians(grey: &[u8], w: usize, h: usize, r: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(grey.len());
    for y in 0..h {
        let rows = y.saturating_sub(r)..(y + r + 1).min(h);
        let mut counts = [0usize; 256];
        for x in 0..r.min(w) {
            rows.clone().for_each(|row| counts[usize::from(grey[row * w + x])] += 1);
        }
        for x in 0..w {
            if x + r < w {
                rows.clone().for_each(|row| counts[usize::from(grey[row * w + x + r])] += 1);
            }
            if x > r {
                rows.clone().for_each(|row| counts[usize::from(grey[row * w + x - r - 1])] -= 1);
            }
            let n = rows.len() * ((x + r + 1).min(w) - x.saturating_sub(r));
            let mut seen = 0;
            let middle = counts.iter().position(|c| {
                seen += c;
                seen * 2 >= n
            });
            out.push(middle.unwrap_or(0) as u8);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two fields next to each other, with lines of two pixels as letters.
    fn picture(scale: usize) -> (Vec<u8>, usize, usize) {
        let (w, h) = (160 * scale, 60 * scale);
        let pixel = |i: usize| {
            let (x, y) = (i % w / scale, i / w / scale);
            let is_letter = x % 8 < 2 && (20..32).contains(&y);
            match (x < 80, is_letter) {
                (true, true) => 0,
                (true, false) => 255,
                (false, true) => 255,
                (false, false) => 140,
            }
        };
        ((0..w * h).map(pixel).collect(), w, h)
    }

    #[test]
    fn light_letters_on_a_colour_are_as_dark_as_black_ones_on_white() {
        for scale in [1, 2] {
            let (grey, w, h) = picture(scale);
            let out = ink(&grey, w, h, scale as f64);
            let at = |x: usize, y: usize| out[y * scale * w + x * scale];
            assert!(at(40, 25) == 0 && at(120, 25) < 40, "letters {} {}", at(40, 25), at(120, 25));
            assert!(at(44, 25) == 255 && at(124, 25) == 255 && at(20, 5) == 255 && at(140, 50) == 255, "what is behind them");
        }
    }

    #[test]
    fn the_middle_value_is_right_at_the_edges_too() {
        let grey = [9, 1, 5, 200, 7, 3, 8, 2, 6, 4, 250, 0];
        let slow = |x: usize, y: usize| {
            let near = |a: usize, b: usize| a.abs_diff(b) <= 1;
            let mut all: Vec<u8> = (0..12).filter(|i| near(i % 4, x) && near(i / 4, y)).map(|i| grey[i]).collect();
            all.sort_unstable();
            all[(all.len() - 1) / 2]
        };
        let right: Vec<u8> = (0..12).map(|i| slow(i % 4, i / 4)).collect();
        assert_eq!(medians(&grey, 4, 3, 1), right);
    }

    #[test]
    fn a_picture_of_one_pixel_is_no_trouble() {
        assert_eq!(ink(&[7], 1, 1, 2.0), [255]);
    }
}
