//! Keep the samples in unrotated board coordinates. Each drag is evaluated from
//! the original points so that resampling and rounding never accumulate.
use super::*;
use BoardPoint as P;
use geometry::{bounds, hits, minus};
use gpui::CursorStyle;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Transform {
    Rotate,
    Resize(P, u16),
}

impl Transform {
    pub(super) fn cursor(self) -> CursorStyle {
        match self {
            Self::Rotate => CursorStyle::OpenHand,
            Self::Resize([x, y], angle) => {
                let direction = (y.atan2(x).to_degrees() + f64::from(angle)) / 45.;
                match (direction.round() as i32).rem_euclid(4) {
                    0 => CursorStyle::ResizeLeftRight,
                    // gpui_platform_web maps the two diagonal CSS cursors in reverse.
                    1 if cfg!(target_arch = "wasm32") => CursorStyle::ResizeUpRightDownLeft,
                    1 => CursorStyle::ResizeUpLeftDownRight,
                    2 => CursorStyle::ResizeUpDown,
                    _ if cfg!(target_arch = "wasm32") => CursorStyle::ResizeUpLeftDownRight,
                    _ => CursorStyle::ResizeUpRightDownLeft,
                }
            }
        }
    }
}

// Exact quarter turns keep aligned ports and segments on the same coordinate.
pub(super) fn sin_cos(angle: f64) -> (f64, f64) {
    match angle.rem_euclid(360.) {
        0. => (0., 1.),
        90. => (1., 0.),
        180. => (0., -1.),
        270. => (-1., 0.),
        _ => angle.to_radians().sin_cos(),
    }
}

pub(super) fn rotate(angle: f64) -> impl Fn(P) -> P {
    let (s, c) = sin_cos(angle);
    move |[x, y]| [x * c - y * s, x * s + y * c]
}

impl Stroke {
    pub(super) fn card(&self, id: u64) -> BoardCard {
        bounds(
            id,
            CardStyle::Ink(self.rotation),
            &self.points,
            f64::from(self.brush.width) / 2.,
        )
    }

    pub(super) fn projected(&self, by: P) -> Vec<P> {
        if self.rotation == 0 {
            return self.points.iter().map(|&p| offset(p, by, 1.)).collect();
        }
        let c = self.card(0).center;
        let turn = rotate(self.rotation.into());
        self.points
            .iter()
            .map(|&p| offset(offset(c, by, 1.), turn(minus(p, c)), 1.))
            .collect()
    }

    pub(super) fn intersects(&self, a: P, b: P, radius: f64) -> bool {
        let r = radius + f64::from(self.brush.width) / 2.;
        if self.rotation == 0 || self.points.is_empty() {
            return hits(&self.points, a, b, r);
        }
        let c = self.card(0).center;
        let undo = rotate(-f64::from(self.rotation));
        let local = |p| offset(c, undo(minus(p, c)), 1.);
        hits(&self.points, local(a), local(b), r)
    }

    pub(super) fn grip(&self, pos: P, zoom: f64) -> Option<Transform> {
        let frame = self.card(0);
        let local = rotate(-f64::from(self.rotation))(minus(pos, frame.center));
        let sign = local.map(f64::signum);
        let [x, y] = std::array::from_fn(|i| (local[i].abs() - frame.extent[i] * 0.5) * zoom);
        let can_scale = frame.extent.map(|v| v > f64::from(self.brush.width));
        // The outer part of each corner turns the stroke. Use screen units
        // so that zooming out never makes the targets smaller.
        if x >= 0. && y >= 0. && x.max(y) > 6. && x.max(y) <= 12. {
            return Some(Transform::Rotate);
        }
        let side = if x.abs() <= 6. && y.abs() <= 6. && can_scale.contains(&true) {
            sign
        } else if x.abs() <= 3. && y < 0. && can_scale[0] && frame.extent[0] * zoom > 6. {
            [sign[0], 0.]
        } else if y.abs() <= 3. && x < 0. && can_scale[1] && frame.extent[1] * zoom > 6. {
            [0., sign[1]]
        } else {
            return None;
        };
        let side = std::array::from_fn(|i| if can_scale[i] { side[i] } else { 0. });
        Some(Transform::Resize(side, self.rotation))
    }

    pub(super) fn transformed(&self, handle: Transform, start: P, pos: P, shift: bool) -> Stroke {
        let frame = self.card(0);
        let c = frame.center;
        let mut result = self.clone();
        let Transform::Resize(side, _) = handle else {
            let angle = |p: P| (p[1] - c[1]).atan2(p[0] - c[0]).to_degrees();
            let step = if shift { 15. } else { 1. };
            let value = f64::from(self.rotation) + angle(pos) - angle(start);
            result.rotation = ((value / step).round() * step).rem_euclid(360.) as u16;
            return result;
        };
        let theta = f64::from(self.rotation);
        let delta = rotate(-theta)(minus(pos, start));
        let extent = frame.extent;
        let width = f64::from(self.brush.width);
        let mut target: P = std::array::from_fn(|i| extent[i] + side[i] * delta[i]);
        if shift && extent.iter().all(|v| *v > width) {
            let ratio = (target[0] / extent[0]).abs().min((target[1] / extent[1]).abs());
            target = std::array::from_fn(|i| (extent[i] * ratio).copysign(target[i]));
        }
        let mut move_by = [0.; 2];
        let mut span = extent.map(|v| v - width);
        for i in 0..2 {
            if span[i] <= 1e-9 {
                continue;
            }
            // Keep the opposite edge fixed, including the half-width padding.
            // Preserve a recoverable centreline when dragging through zero.
            let next = target[i].abs().clamp(width + 0.01, 1e6);
            move_by[i] = (next.copysign(target[i]) - extent[i]) * side[i] * 0.5;
            span[i] = (next - width).copysign(target[i]);
        }
        let center = offset(c, rotate(theta)(move_by), 1.);
        for p in &mut result.points {
            *p = std::array::from_fn(|i| {
                let old = extent[i] - width;
                if old == span[i] {
                    return p[i] + (center[i] - c[i]);
                }
                // Normalize first: at the ends this is exactly +/- 0.5.
                center[i] + ((p[i] - c[i]) / old) * span[i]
            });
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn stroke() -> Stroke {
        Stroke {
            points: vec![[100., 100.], [200., 200.]],
            rotation: 0,
            brush: Brush {
                color: 0,
                width: 4,
                marker: false,
            },
        }
    }

    #[test]
    fn resize_keeps_padding_and_the_opposite_corner() {
        let s = stroke();
        let h = s.grip([98., 98.], 1.).unwrap();
        let resized = s.transformed(h, [98., 98.], [118., 138.], false);
        assert_eq!(resized.points, [[120., 140.], [200., 200.]]);
        assert_eq!(resized.card(1).extent, [84., 64.]);
        let locked = s.transformed(h, [98., 98.], [118., 138.], true);
        assert_eq!(locked.card(1).extent, [64., 64.]);
    }

    #[test]
    fn rotated_hit_eraser_and_edge_use_the_same_frame() {
        let s = stroke();
        let h = s.grip([94., 94.], 2.).unwrap();
        assert_eq!(h, Transform::Rotate);
        let mut s = s.transformed(h, [94., 94.], [201., 90.], true);
        assert_eq!(s.rotation, 90);
        assert!(s.intersects([200., 100.], [200., 100.], 0.));
        assert!(!s.intersects([100., 100.], [105., 105.], 2.));
        let h = s.grip([150., 202.], 1.).unwrap();
        s = s.transformed(h, [150., 202.], [222., 252.], false);
        assert_eq!(s.card(1).outer_extent(), [104., 154.]);
        assert_eq!(s.projected([0., 0.]), [[200., 100.], [100., 250.]]);
        s.rotation = 45;
        s.brush.width = 12;
        assert!((s.card(1).outer_extent()[0] - 274. / 2f64.sqrt()).abs() < 1e-6);
    }

    #[test]
    fn horizontal_highlighter_can_be_moved_and_stretched() {
        let mut s = stroke();
        s.points[1][1] = 100.;
        s.brush.marker = true;
        assert!(s.grip([150., 100.], 1.).is_none());
        let h = s.grip([202., 102.], 1.).unwrap();
        let s = s.transformed(h, [202., 102.], [252., 200.], false);
        assert_eq!(s.points, [[100., 100.], [250., 100.]]);
        let marker = Stroke {
            points: vec![[-277., -155.5], [-97., -155.5]],
            brush: Brush { width: 22, ..s.brush },
            ..s
        };
        let next = marker.transformed(h, [591., 189.], [631., 165.], false);
        assert_eq!(next.points, [[-277., -155.5], [-57., -155.5]]);
    }
}
