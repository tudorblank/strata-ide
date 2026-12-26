// How everything here moves: it leaves softly, goes fast in the middle, and lands softly. The same curve everywhere, so it
// all feels like one thing. It's a bezier with these two handles, like in CSS

const HANDLES: [(f64, f64); 2] = [(0.6, 0.0), (0.1, 1.0)];

// `t`: how much of the time is over, 0 to 1. Gives back how much of the way
pub fn ease(t: f64) -> f64 {
    if t <= 0.0 { return 0.0 }
    if t >= 1.0 { return 1.0 }
    let at = |s: f64, a: f64, b: f64| 3.0 * (1.0 - s) * (1.0 - s) * s * a + 3.0 * (1.0 - s) * s * s * b + s * s * s;
    let [(x1, y1), (x2, y2)] = HANDLES;
    // which point of the curve is at this time: half of what's left, over and over
    let (mut low, mut high) = (0.0, 1.0);
    for _ in 0..24 { let s = (low + high) / 2.0; if at(s, x1, x2) < t { low = s; } else { high = s; } }
    at((low + high) / 2.0, y1, y2)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn soft_fast_soft() {
        let all: Vec<f64> = (0..=100).map(|n| ease(f64::from(n) / 100.0)).collect();
        assert_eq!((all[0], all[100], ease(-1.0), ease(9.0)), (0.0, 1.0, 0.0, 1.0));
        assert!(all.windows(2).all(|w| w[1] >= w[0]), "it never goes back");
        assert!(all[5] < 0.02 && all[95] > 0.99 && all[60] > 0.8, "{all:?}");
    }
}
