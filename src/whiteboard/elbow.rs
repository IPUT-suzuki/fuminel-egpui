//! A manually routed elbow stores the path at the last edit, including
//! endpoints. The live anchors always win when resolving its ends.
use super::*;
use BoardPoint as P;
use geometry::{along, distance, minus};
use gpui::CursorStyle;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Bend {
    Corner(usize),
    Segment(usize, usize),
}

// The coordinate which must stay equal on an orthogonal segment.
fn normal(a: P, b: P) -> usize {
    usize::from(a[0] != b[0])
}

pub(super) fn simplify(points: Vec<P>) -> Vec<P> {
    let mut path = Vec::<P>::with_capacity(points.len());
    for p in points {
        if path.last() == Some(&p) {
            continue;
        }
        if let [.., a, b] = path.as_slice()
            && normal(*a, *b) == normal(*b, p)
        {
            path.pop();
            if path.last() == Some(&p) {
                continue;
            }
        }
        path.push(p);
    }
    path
}

pub(super) fn reattach(path: &[P], a: P, b: P) -> Vec<P> {
    let last = path.len() - 1;
    let start = normal(path[0], path[1]);
    let end = normal(path[last], path[last - 1]);
    let mut points = path.to_vec();
    let by = minus(a, path[0]);
    if distance(by, minus(b, path[last])) < 1e-7 {
        for p in &mut points {
            *p = offset(*p, by, 1.);
        }
    }
    points[0] = a;
    points[1][start] = a[start];
    points[last] = b;
    points[last - 1][end] = b[end];
    simplify(points)
}

impl Wire {
    pub(super) fn grips(&self, path: &[P], zoom: f64) -> Vec<(Bend, P)> {
        if self.style.route != Route::Elbow || path.len() < 2 {
            return vec![];
        }
        let label = (!self.label.is_empty()).then(|| along(path, self.fraction));
        let free = |p| label.is_none_or(|m| !drawing::label_hit(self, m, p, zoom));
        let mut grips = Vec::new();
        for (i, &point) in path.iter().enumerate().take(path.len() - 1).skip(1) {
            if free(point) {
                grips.push((Bend::Corner(i), point));
            }
        }
        for (i, s) in path.windows(2).enumerate() {
            let [a, b] = [s[0], s[1]];
            let length = distance(a, b) * zoom;
            // Don't cover the endpoint controls or the label's own drag target.
            for f in [0.5_f64, 0.25, 0.75] {
                let point = offset(a, minus(b, a), f);
                if length * f.min(1. - f) >= 16. && free(point) {
                    grips.push((Bend::Segment(i, normal(a, b)), point));
                    break;
                }
            }
        }
        grips
    }
}

impl Bend {
    pub(super) fn cursor(self) -> CursorStyle {
        match self {
            Self::Corner(_) => CursorStyle::OpenHand,
            Self::Segment(_, 0) => CursorStyle::ResizeLeftRight,
            Self::Segment(..) => CursorStyle::ResizeUpDown,
        }
    }

    pub(super) fn moved(self, path: &[P], delta: P, bound: [bool; 2]) -> Vec<P> {
        let mut points = path.to_vec();
        let last = path.len() - 1;
        match self {
            Self::Segment(i, axis) => {
                points[i][axis] += delta[axis];
                points[i + 1][axis] += delta[axis];
            }
            Self::Corner(i) => {
                let p = offset(path[i], delta, 1.);
                points[i] = p;
                for j in [i - 1, i + 1] {
                    let axis = normal(path[j], path[i]);
                    points[j][axis] = p[axis];
                }
            }
        }
        // Leave the last part of a bound segment perpendicular to its
        // card. Without this step the edited leg would run along the border.
        for (i, j, fixed) in [(last, last - 1, bound[1]), (0, 1, bound[0])] {
            let end = path[i];
            if points[i] == end {
                continue;
            }
            if fixed {
                let axis = 1 - normal(end, path[j]);
                let mut turn = end;
                let leg = path[j][axis] - end[axis];
                turn[axis] += (leg * 0.25).clamp(-24., 24.);
                points[i][axis] = turn[axis];
                points.insert(if i == 0 { 0 } else { points.len() }, turn);
            }
            points.insert(if i == 0 { 0 } else { points.len() }, end);
        }
        simplify(points)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const LINE: [P; 4] = [[0., 0.], [100., 0.], [100., 100.], [200., 100.]];

    #[test]
    fn move_middle_or_corner_without_detaching() {
        let path = Bend::Segment(1, 0).moved(&LINE, [24., 12.], [false; 2]);
        assert_eq!(path, [LINE[0], [124., 0.], [124., 100.], LINE[3]]);
        let path = Bend::Corner(1).moved(&path, [-4., 30.], [false; 2]);
        assert_eq!(path, [LINE[0], [0., 30.], [120., 30.], [120., 100.], LINE[3]]);
        let path = Bend::Corner(2).moved(&path, [0., -30.], [false; 2]);
        assert_eq!(path, [LINE[0], [120., 0.], [120., 100.], LINE[3]]);
    }

    #[test]
    fn aligned_ends_can_gain_and_lose_bends() {
        let line = [[10., 20.], [100., 20.]];
        let path = Bend::Segment(0, 1).moved(&line, [20., 50.], [false; 2]);
        assert_eq!(path, [line[0], [10., 70.], [100., 70.], line[1]]);
        assert_eq!(Bend::Segment(1, 1).moved(&path, [0., -50.], [false; 2]), line);
    }

    #[test]
    fn moving_a_segment_between_cards_keeps_the_port_directions() {
        let path = Bend::Segment(0, 1).moved(&LINE[..2], [0., 40.], [true; 2]);
        assert_eq!(path, [LINE[0], [24., 0.], [24., 40.], [76., 40.], [76., 0.], LINE[1]]);
    }

    #[test]
    fn manual_path_follows_one_or_both_anchors() {
        assert_eq!(
            reattach(&LINE, [20., 30.], LINE[3]),
            [[20., 30.], [100., 30.], LINE[2], LINE[3]]
        );
        assert_eq!(
            reattach(&LINE, [20., 30.], [220., 130.]),
            LINE.map(|p| offset(p, [20., 30.], 1.))
        );
        assert_eq!(
            reattach(&LINE[..3], [20., 30.], [80., 70.]),
            [[20., 30.], [80., 30.], [80., 70.]]
        );
    }
}
