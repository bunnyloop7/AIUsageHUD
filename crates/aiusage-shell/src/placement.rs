use aiusage_core::config::Offset;
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
}

pub const EDGE_MARGIN: f64 = 14.0;
pub const BAND: f64 = 24.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Side {
    Below,
    Above,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Anchor {
    pub right: i32,
    pub top: i32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Screen {
    pub key: String,
    pub work: Rect,
    pub unit: f64,
    pub primary: bool,
}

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

    pub fn contains(self, x: f64, y: f64) -> bool {
        x >= f64::from(self.x)
            && y >= f64::from(self.y)
            && x < self.right() as f64
            && y < self.bottom() as f64
    }
}

fn px(logical: f64, unit: f64) -> i64 {
    (logical * unit).round() as i64
}

fn length(logical: f64, unit: f64) -> u32 {
    px(logical, unit).clamp(1, i64::from(u32::MAX)) as u32
}

fn coord(value: i64) -> i32 {
    value.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
}

pub fn size_px(width: f64, height: f64, unit: f64) -> (u32, u32) {
    (length(width, unit), length(height, unit))
}

pub fn band_px(unit: f64) -> u32 {
    length(BAND, unit)
}

pub fn panel_rect(anchor: Anchor, (w, h): (u32, u32)) -> Rect {
    Rect {
        x: coord(i64::from(anchor.right) - i64::from(w)),
        y: anchor.top,
        w,
        h,
    }
}

pub fn anchor_of(panel: Rect) -> Anchor {
    Anchor {
        right: coord(panel.right()),
        top: panel.y,
    }
}

pub fn window_rect(panel: Rect, band: Option<(Side, u32)>) -> Rect {
    match band {
        None => panel,
        Some((Side::Below, b)) => Rect {
            h: panel.h.saturating_add(b),
            ..panel
        },
        Some((Side::Above, b)) => Rect {
            y: coord(i64::from(panel.y) - i64::from(b)),
            h: panel.h.saturating_add(b),
            ..panel
        },
    }
}

pub fn panel_of(window: Rect, band: Option<(Side, u32)>) -> Rect {
    let Some((side, b)) = band else {
        return window;
    };
    let h = window.h.saturating_sub(b).max(1);
    match side {
        Side::Below => Rect { h, ..window },
        Side::Above => Rect {
            y: coord(i64::from(window.y) + i64::from(b)),
            h,
            ..window
        },
    }
}

pub fn hover_side(panel: Rect, band: u32, work: Rect) -> Side {
    if panel.bottom() + i64::from(band) <= work.bottom() {
        Side::Below
    } else {
        Side::Above
    }
}

pub fn drag_origin(cursor: (f64, f64), grab: (f64, f64), unit: f64) -> (i32, i32) {
    (
        coord((cursor.0 - grab.0 * unit).round() as i64),
        coord((cursor.1 - grab.1 * unit).round() as i64),
    )
}

fn tidy(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

pub fn offset_of(panel: Rect, screen: &Screen) -> Offset {
    Offset {
        right: tidy((screen.work.right() - panel.right()) as f64 / screen.unit),
        top: tidy((i64::from(panel.y) - i64::from(screen.work.y)) as f64 / screen.unit),
    }
}

pub fn anchor_on(screen: &Screen, offset: Option<Offset>, top_offset: f64) -> Anchor {
    let (right, top) = offset.map_or((EDGE_MARGIN, top_offset), |o| (o.right, o.top));
    Anchor {
        right: coord(screen.work.right() - px(right, screen.unit)),
        top: coord(i64::from(screen.work.y) + px(top, screen.unit)),
    }
}

pub fn shown(anchor: Anchor, size: (u32, u32), work: Rect) -> Rect {
    clamp_into(panel_rect(anchor, size), work)
}

pub fn restore(
    screens: &[Screen],
    positions: &BTreeMap<String, Offset>,
    last: Option<&str>,
) -> Option<(usize, Option<Offset>)> {
    let i = last
        .and_then(|k| screens.iter().position(|s| s.key == k))
        .or_else(|| screens.iter().position(|s| s.primary))
        .or((!screens.is_empty()).then_some(0))?;
    Some((i, positions.get(&screens[i].key).copied()))
}

pub fn fallback_key(name: &str, logical: (f64, f64), origin: (i32, i32)) -> String {
    format!(
        "{name}|{}x{}|{},{}",
        logical.0.round(),
        logical.1.round(),
        origin.0,
        origin.1
    )
}

pub fn monitor_keys(raw: &[(Option<String>, String)]) -> Vec<String> {
    raw.iter()
        .map(|(id, fallback)| match id {
            Some(id)
                if !id.is_empty()
                    && raw.iter().filter(|(o, _)| o.as_ref() == Some(id)).count() == 1 =>
            {
                id.clone()
            }
            _ => fallback.clone(),
        })
        .collect()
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

    fn screen(key: &str, work: Rect, unit: f64, primary: bool) -> Screen {
        Screen {
            key: key.into(),
            work,
            unit,
            primary,
        }
    }

    #[test]
    fn default_position_is_right_top_with_the_configured_offset() {
        let main = screen("a", WORK, 1.0, true);
        let a = anchor_on(&main, None, 120.0);
        assert_eq!(
            panel_rect(a, (224, 140)),
            Rect {
                x: 1920 - 14 - 224,
                y: 120,
                w: 224,
                h: 140
            }
        );
        let hi = screen("b", WORK, 1.5, true);
        let size = size_px(224.0, 140.0, 1.5);
        assert_eq!(size, (336, 210));
        let r = shown(anchor_on(&hi, None, 120.0), size, hi.work);
        assert_eq!((r.x, r.y), (1920 - 21 - 336, 180));
        let left = screen(
            "c",
            Rect {
                x: -2560,
                y: -200,
                w: 2560,
                h: 1400,
            },
            1.25,
            false,
        );
        let size = size_px(224.0, 140.0, 1.25);
        let r = shown(anchor_on(&left, None, 92.0), size, left.work);
        assert_eq!((r.x, r.y), (-18 - 280, -200 + 115));
    }

    #[test]
    fn hover_grows_down_or_up_without_moving_the_panel() {
        for unit in [1.0, 1.25, 1.5, 2.0] {
            let band = band_px(unit);
            let size = size_px(224.0, 151.0, unit);
            let top = panel_rect(
                Anchor {
                    right: 1906,
                    top: 92,
                },
                size,
            );
            assert_eq!(hover_side(top, band, WORK), Side::Below);
            let grown = window_rect(top, Some((Side::Below, band)));
            assert_eq!((grown.x, grown.y, grown.w), (top.x, top.y, top.w));
            assert_eq!(grown.h, top.h + band);
            assert_eq!(panel_of(grown, Some((Side::Below, band))), top);

            let low = panel_rect(
                Anchor {
                    right: 1906,
                    top: 1032 - size.1 as i32 - band as i32 + 1,
                },
                size,
            );
            assert_eq!(hover_side(low, band, WORK), Side::Above);
            let grown = window_rect(low, Some((Side::Above, band)));
            assert_eq!(grown.y, low.y - band as i32);
            assert_eq!(grown.h, low.h + band);
            assert_eq!(panel_of(grown, Some((Side::Above, band))), low);
            assert_eq!(window_rect(low, None), low);
            assert_eq!(anchor_of(low).right, 1906);
        }
        let fits = panel_rect(Anchor { right: 500, top: 0 }, (224, 1008));
        assert_eq!(hover_side(fits, 24, WORK), Side::Below);
    }

    #[test]
    fn drag_keeps_the_pressed_point_under_the_cursor_across_dpi() {
        let grab = (100.0, 10.0);
        assert_eq!(drag_origin((3000.0, 500.0), grab, 1.5), (2850, 485));
        assert_eq!(drag_origin((1500.0, 500.0), grab, 1.0), (1400, 490));
        assert_eq!(drag_origin((-300.0, 40.0), grab, 1.25), (-425, 28));
        for (cursor, unit) in [((812.4, 333.6), 1.75), ((-1.0, -1.0), 2.0)] {
            let (x, y) = drag_origin(cursor, grab, unit);
            assert!((f64::from(x) + grab.0 * unit - cursor.0).abs() <= 0.5);
            assert!((f64::from(y) + grab.1 * unit - cursor.1).abs() <= 0.5);
        }
    }

    #[test]
    fn offsets_round_trip_per_monitor_and_clamp_on_change() {
        let wide = screen(
            "wide",
            Rect {
                x: 1920,
                y: 0,
                w: 3840,
                h: 2100,
            },
            2.0,
            false,
        );
        let size = size_px(224.0, 140.0, 2.0);
        let panel = Rect {
            x: 4000,
            y: 300,
            w: size.0,
            h: size.1,
        };
        let saved = offset_of(panel, &wide);
        assert_eq!((saved.right, saved.top), (656.0, 150.0));
        assert_eq!(anchor_on(&wide, Some(saved), 120.0), anchor_of(panel));

        let shrunk = Screen {
            work: Rect {
                w: 1600,
                ..wide.work
            },
            ..wide.clone()
        };
        let moved = shown(anchor_on(&shrunk, Some(saved), 120.0), size, shrunk.work);
        assert_eq!(clamp_into(moved, shrunk.work), moved);
        assert_eq!(moved.x, 1920);
        let rescaled = Screen {
            unit: 1.0,
            work: Rect {
                w: 1920,
                h: 1050,
                ..wide.work
            },
            ..wide
        };
        let small = size_px(224.0, 140.0, 1.0);
        let back = shown(
            anchor_on(&rescaled, Some(saved), 120.0),
            small,
            rescaled.work,
        );
        assert_eq!((back.x, back.y), (1920 + 1920 - 656 - 224, 150));
    }

    #[test]
    fn growing_content_stays_on_screen_and_shrinking_returns_home() {
        for unit in [1.0, 1.5] {
            let s = screen("a", WORK, unit, true);
            let small = size_px(224.0, 116.0, unit);
            let tall = size_px(224.0, 163.0, unit);
            let dropped = Rect {
                x: 1200,
                y: 1032 - small.1 as i32,
                w: small.0,
                h: small.1,
            };
            let home = anchor_of(dropped);
            let saved = offset_of(dropped, &s);
            let steps: Vec<Rect> = [small, tall, small]
                .into_iter()
                .map(|size| shown(home, size, WORK))
                .collect();
            for r in &steps {
                assert_eq!(clamp_into(*r, WORK), *r);
            }
            assert_eq!(steps[0], dropped);
            assert_eq!(steps[1].y, 1032 - tall.1 as i32);
            assert_eq!(steps[1].x, dropped.x);
            assert_eq!(steps[2], dropped);
            let band = band_px(unit);
            let up = window_rect(steps[1], Some((hover_side(steps[1], band, WORK), band)));
            assert_eq!(clamp_into(up, WORK), up);

            let restarted = anchor_on(&s, Some(saved), 120.0);
            assert_eq!(restarted, home);
            let start = shown(restarted, size_px(224.0, 140.0, unit), WORK);
            assert_eq!(clamp_into(start, WORK), start);
            assert_eq!(shown(restarted, tall, WORK), steps[1]);
            assert_eq!(shown(restarted, small, WORK), dropped);
        }
    }

    #[test]
    fn restore_prefers_the_last_monitor_then_the_primary() {
        let a = screen("A", WORK, 1.0, true);
        let b = screen(
            "B",
            Rect {
                x: 1920,
                y: 0,
                w: 2560,
                h: 1400,
            },
            1.0,
            false,
        );
        let at = |right, top| Offset { right, top };
        let positions = BTreeMap::from([("B".to_string(), at(40.0, 60.0))]);
        let both = [a.clone(), b.clone()];
        assert_eq!(
            restore(&both, &positions, Some("B")),
            Some((1, Some(at(40.0, 60.0))))
        );
        let unplugged = [a.clone()];
        assert_eq!(restore(&unplugged, &positions, Some("B")), Some((0, None)));
        assert_eq!(positions.len(), 1);
        let replugged = [b.clone(), a.clone()];
        assert_eq!(
            restore(&replugged, &positions, Some("B")),
            Some((0, Some(at(40.0, 60.0))))
        );
        let mut more = positions.clone();
        more.insert("A".into(), at(10.0, 20.0));
        assert_eq!(
            restore(&both, &more, Some("gone")),
            Some((0, Some(at(10.0, 20.0))))
        );
        assert_eq!(restore(&both, &BTreeMap::new(), None), Some((0, None)));
        let no_primary = [Screen {
            primary: false,
            ..b
        }];
        assert_eq!(
            restore(&no_primary, &positions, None),
            Some((0, Some(at(40.0, 60.0))))
        );
        assert_eq!(restore(&[], &positions, Some("B")), None);
    }

    #[test]
    fn monitor_keys_fall_back_when_missing_or_duplicated() {
        let fb = |n: &str| fallback_key(n, (1512.0, 982.4), (0, 25));
        assert_eq!(fb("Monitor #1"), "Monitor #1|1512x982|0,25");
        let raw = vec![
            (Some("path-1".to_string()), fb("one")),
            (Some("dup".to_string()), fb("two")),
            (Some("dup".to_string()), fb("three")),
            (None, fb("four")),
            (Some(String::new()), fb("five")),
        ];
        assert_eq!(
            monitor_keys(&raw),
            [
                "path-1".to_string(),
                fb("two"),
                fb("three"),
                fb("four"),
                fb("five")
            ]
        );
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
        assert!(inside.contains(100.0, 239.5) && !inside.contains(324.0, 120.0));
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
