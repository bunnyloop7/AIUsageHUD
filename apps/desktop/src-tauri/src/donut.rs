use std::f64::consts::TAU;

pub const SIZE: u32 = 32;
const OUTER: f64 = 15.0;
const INNER: f64 = 9.5;
const SAMPLES: u32 = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Level {
    Normal,
    Warn,
    Danger,
    Blocked,
}

impl Level {
    pub fn of(percent: f64) -> Level {
        if percent >= 100.0 {
            Level::Blocked
        } else if percent >= 90.0 {
            Level::Danger
        } else if percent >= 75.0 {
            Level::Warn
        } else {
            Level::Normal
        }
    }

    pub fn color(self) -> [u8; 4] {
        match self {
            Level::Normal => [59, 130, 246, 255],
            Level::Warn => [245, 158, 11, 255],
            Level::Danger => [239, 68, 68, 255],
            Level::Blocked => [220, 38, 38, 255],
        }
    }
}

pub fn render(percent: Option<f64>, fill: [u8; 4], track: [u8; 4]) -> Vec<u8> {
    let sweep = percent.map_or(0.0, |p| p.clamp(0.0, 100.0) / 100.0 * TAU);
    let center = f64::from(SIZE) / 2.0;
    let step = 1.0 / f64::from(SAMPLES);
    let total = f64::from(SAMPLES * SAMPLES);
    let mut rgba = Vec::with_capacity((SIZE * SIZE * 4) as usize);
    for py in 0..SIZE {
        for px in 0..SIZE {
            let (mut on, mut off) = (0.0, 0.0);
            for sy in 0..SAMPLES {
                for sx in 0..SAMPLES {
                    let dx = f64::from(px) + (f64::from(sx) + 0.5) * step - center;
                    let dy = f64::from(py) + (f64::from(sy) + 0.5) * step - center;
                    let r = dx.hypot(dy);
                    if !(INNER..=OUTER).contains(&r) {
                        continue;
                    }
                    let angle = dx.atan2(-dy).rem_euclid(TAU);
                    if angle < sweep {
                        on += 1.0;
                    } else {
                        off += 1.0;
                    }
                }
            }
            let a_on = on / total * f64::from(fill[3]);
            let a_off = off / total * f64::from(track[3]);
            let alpha = a_on + a_off;
            if alpha <= 0.0 {
                rgba.extend_from_slice(&[0, 0, 0, 0]);
                continue;
            }
            let mix = |i: usize| {
                ((f64::from(fill[i]) * a_on + f64::from(track[i]) * a_off) / alpha).round() as u8
            };
            rgba.extend_from_slice(&[mix(0), mix(1), mix(2), alpha.round().min(255.0) as u8]);
        }
    }
    rgba
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILL: [u8; 4] = [255, 0, 0, 255];
    const TRACK: [u8; 4] = [0, 0, 255, 100];

    fn pixel(img: &[u8], x: u32, y: u32) -> [u8; 4] {
        let i = ((y * SIZE + x) * 4) as usize;
        [img[i], img[i + 1], img[i + 2], img[i + 3]]
    }

    #[test]
    fn draws_a_ring_with_a_clockwise_fill() {
        let half = render(Some(50.0), FILL, TRACK);
        assert_eq!(half.len(), (SIZE * SIZE * 4) as usize);
        assert_eq!(pixel(&half, 16, 16)[3], 0);
        assert_eq!(pixel(&half, 0, 0)[3], 0);
        assert_eq!(pixel(&half, 28, 16), FILL);
        assert_eq!(pixel(&half, 3, 16), TRACK);
        assert_eq!(pixel(&half, 16, 28), [255, 0, 0, 255]);

        let full = render(Some(100.0), FILL, TRACK);
        assert_eq!(pixel(&full, 3, 16), FILL);
        let empty = render(None, FILL, TRACK);
        assert_eq!(pixel(&empty, 28, 16), TRACK);
        assert_eq!(render(Some(250.0), FILL, TRACK), full);
    }

    #[test]
    fn levels_follow_thresholds() {
        assert_eq!(Level::of(74.9), Level::Normal);
        assert_eq!(Level::of(75.0), Level::Warn);
        assert_eq!(Level::of(90.0), Level::Danger);
        assert_eq!(Level::of(100.0), Level::Blocked);
    }
}
