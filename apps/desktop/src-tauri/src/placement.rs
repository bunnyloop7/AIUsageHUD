#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
}

pub const EDGE_MARGIN: f64 = 14.0;
pub const TOP_OFFSET: f64 = if cfg!(target_os = "macos") {
    88.0
} else {
    92.0
};

impl Rect {
    fn right(self) -> i64 {
        i64::from(self.x) + i64::from(self.w)
    }

    fn bottom(self) -> i64 {
        i64::from(self.y) + i64::from(self.h)
    }

    fn overlap(self, other: Rect) -> i64 {
        let w = self.right().min(other.right()) - i64::from(self.x.max(other.x));
        let h = self.bottom().min(other.bottom()) - i64::from(self.y.max(other.y));
        if w > 0 && h > 0 { w * h } else { 0 }
    }
}

fn physical(logical: f64, scale: f64) -> i64 {
    (logical * scale).round() as i64
}

fn length(logical: f64, scale: f64) -> u32 {
    physical(logical, scale).clamp(1, i64::from(u32::MAX)) as u32
}

fn coord(value: i64) -> i32 {
    value.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
}

pub fn default_rect(work: Rect, scale: f64, width: f64, height: f64, top_offset: f64) -> Rect {
    let w = length(width, scale);
    let h = length(height, scale);
    let x = work.right() - physical(EDGE_MARGIN, scale) - i64::from(w);
    let y = i64::from(work.y) + physical(top_offset, scale);
    clamp_into(
        Rect {
            x: coord(x),
            y: coord(y),
            w,
            h,
        },
        work,
    )
}

pub fn anchor_resize(current: Rect, width: f64, height: f64, scale: f64) -> Rect {
    let w = length(width, scale);
    Rect {
        x: coord(current.right() - i64::from(w)),
        y: current.y,
        w,
        h: length(height, scale),
    }
}

pub fn clamp_into(rect: Rect, work: Rect) -> Rect {
    let fit = |pos: i32, size: u32, start: i32, span: u32| {
        let max = i64::from(start) + i64::from(span) - i64::from(size);
        coord(i64::from(pos).min(max).max(i64::from(start)))
    };
    Rect {
        x: fit(rect.x, rect.w, work.x, work.w),
        y: fit(rect.y, rect.h, work.y, work.h),
        ..rect
    }
}

pub fn best_area(rect: Rect, areas: &[Rect]) -> Option<usize> {
    areas
        .iter()
        .enumerate()
        .map(|(i, a)| (i, rect.overlap(*a)))
        .filter(|&(_, o)| o > 0)
        .max_by_key(|&(i, o)| (o, std::cmp::Reverse(i)))
        .map(|(i, _)| i)
}

#[cfg(test)]
mod tests {
    use super::*;

    const WORK: Rect = Rect {
        x: 0,
        y: 0,
        w: 1920,
        h: 1032,
    };

    #[test]
    fn default_position_is_right_top_with_offsets() {
        assert_eq!(
            default_rect(WORK, 1.0, 224.0, 140.0, 92.0),
            Rect {
                x: 1920 - 14 - 224,
                y: 92,
                w: 224,
                h: 140
            }
        );
        let r = default_rect(WORK, 1.5, 224.0, 140.0, 92.0);
        assert_eq!(
            r,
            Rect {
                x: 1920 - 21 - 336,
                y: 138,
                w: 336,
                h: 210
            }
        );
        let mac = default_rect(
            Rect {
                x: 0,
                y: 74,
                w: 3024,
                h: 1890,
            },
            2.0,
            224.0,
            140.0,
            88.0,
        );
        assert_eq!((mac.x, mac.y), (3024 - 28 - 448, 74 + 176));
        let second = default_rect(
            Rect {
                x: -2560,
                y: -200,
                w: 2560,
                h: 1400,
            },
            1.25,
            224.0,
            140.0,
            92.0,
        );
        assert_eq!((second.x, second.y), (-18 - 280, -200 + 115));
    }

    #[test]
    fn resize_keeps_right_top_corner() {
        for scale in [1.0, 1.25, 1.5, 1.75, 2.0] {
            let hud = default_rect(WORK, scale, 224.0, 151.0, 92.0);
            let pill = anchor_resize(hud, 142.0, 26.0, scale);
            assert_eq!(pill.x + pill.w as i32, hud.x + hud.w as i32);
            assert_eq!(pill.y, hud.y);
            let back = anchor_resize(pill, 224.0, 151.0, scale);
            assert_eq!(back, hud);
        }
    }

    #[test]
    fn clamps_into_work_area() {
        let off = Rect {
            x: 1900,
            y: -40,
            w: 224,
            h: 140,
        };
        assert_eq!(
            clamp_into(off, WORK),
            Rect {
                x: 1696,
                y: 0,
                w: 224,
                h: 140
            }
        );
        let huge = Rect {
            x: 50,
            y: 50,
            w: 3000,
            h: 2000,
        };
        assert_eq!((clamp_into(huge, WORK).x, clamp_into(huge, WORK).y), (0, 0));
        let inside = Rect {
            x: 100,
            y: 100,
            w: 224,
            h: 140,
        };
        assert_eq!(clamp_into(inside, WORK), inside);
    }

    #[test]
    fn picks_the_monitor_with_most_overlap() {
        let left = Rect {
            x: -1920,
            y: 0,
            w: 1920,
            h: 1040,
        };
        let areas = [WORK, left];
        let straddle = Rect {
            x: -200,
            y: 10,
            w: 224,
            h: 100,
        };
        assert_eq!(best_area(straddle, &areas), Some(1));
        let lost = Rect {
            x: 5000,
            y: 5000,
            w: 224,
            h: 100,
        };
        assert_eq!(best_area(lost, &areas), None);
        assert_eq!(best_area(lost, &[]), None);
    }
}
