//! Orthogonal routes are derived from the current endpoints, including while dragging.
//! Only the two attached elements affect routing.
use super::{BoardCard, BoardPoint as P};

const CLEARANCE: f64 = 20.;

#[derive(Clone, Copy)]
struct Rect {
    lo: P,
    hi: P,
}

impl Rect {
    fn around(card: &BoardCard) -> Self {
        let extent = card.outer_extent();
        Self {
            lo: std::array::from_fn(|i| card.center[i] - extent[i] * 0.5),
            hi: std::array::from_fn(|i| card.center[i] + extent[i] * 0.5),
        }
    }

    fn crosses(self, a: P, b: P) -> bool {
        (0..2).all(|i| a[i].max(b[i]) > self.lo[i] && a[i].min(b[i]) < self.hi[i])
    }
}

// Exit a port in its normal direction, even when the port is on a rotated stroke.
fn exit(mut point: P, normal: P, rect: Rect) -> P {
    let axis = usize::from(normal[1].abs() > normal[0].abs());
    point[axis] = if normal[axis] > 0. {
        rect.hi[axis]
    } else {
        rect.lo[axis]
    };
    point
}

fn via(a: P, b: P, axis: usize, at: f64) -> [P; 2] {
    let mut turns = [a, b];
    for p in &mut turns {
        p[axis] = at;
    }
    turns
}

fn merge(points: &[P]) -> Vec<P> {
    let mut path = Vec::<P>::with_capacity(points.len());
    for &p in points {
        if path.last() == Some(&p) {
            continue;
        }
        if let [.., a, b] = path.as_slice()
            && (0..2).any(|i| a[i] == b[i] && b[i] == p[i])
        {
            path.pop();
        }
        if path.last() != Some(&p) {
            path.push(p);
        }
    }
    path
}

pub(super) fn path(ends: [P; 2], normals: [P; 2], cards: [Option<&BoardCard>; 2]) -> Vec<P> {
    let [a, b] = ends;
    let major = usize::from((b[1] - a[1]).abs() > (b[0] - a[0]).abs());
    if cards.iter().all(Option::is_none) {
        let [c, d] = via(a, b, major, (a[major] + b[major]) * 0.5);
        return merge(&[a, c, d, b]);
    }

    let mut bounds = cards.map(|c| c.map(Rect::around));
    // Narrow the clearance on facing sides if the cards are less than 40 units apart.
    let mut middle: P = std::array::from_fn(|i| (a[i] + b[i]) * 0.5);
    for (i, mid) in middle.iter_mut().enumerate() {
        for rect in bounds.iter_mut().flatten() {
            rect.lo[i] -= CLEARANCE;
            rect.hi[i] += CLEARANCE;
        }
        if let [Some(left), Some(right)] = &mut bounds {
            let (near, far) = if left.lo[i] < right.lo[i] {
                (left, right)
            } else {
                (right, left)
            };
            if far.lo[i] + 2. * CLEARANCE >= near.hi[i] {
                *mid = (near.hi[i] + far.lo[i]) * 0.5;
                near.hi[i] = near.hi[i].min(*mid);
                far.lo[i] = far.lo[i].max(*mid);
            }
        }
    }
    let [start, end] = std::array::from_fn(|i| bounds[i].map_or(ends[i], |rect| exit(ends[i], normals[i], rect)));

    // Between two rectangles, try the middle lanes first, then the outer edges.
    // A leg may follow a clearance boundary but must not cut through it.
    let mut best = None;
    let mut shortest = f64::INFINITY;
    for axis in [major, 1 - major] {
        let edges = bounds.iter().flatten().flat_map(|r| [r.lo[axis], r.hi[axis]]);
        for at in std::iter::once(middle[axis]).chain(edges) {
            let [c, d] = via(start, end, axis, at);
            let length = (start[axis] - at).abs() + (end[axis] - at).abs() + (start[1 - axis] - end[1 - axis]).abs();
            if length < shortest
                && !bounds
                    .iter()
                    .flatten()
                    .any(|r| r.crosses(start, c) || r.crosses(c, d) || r.crosses(d, end))
            {
                shortest = length;
                best = Some([c, d]);
            }
        }
    }
    if let Some([c, d]) = best {
        merge(&[a, start, c, d, end, b])
    } else {
        // Overlapping cards can put an endpoint inside the other card.
        merge(&[a, [a[0], b[1]], b])
    }
}

#[cfg(test)]
mod tests {
    use crate::whiteboard::{Anchor, CardStyle, Route, Wire, WireStyle, geometry::bounds};

    fn elbow(ends: [Anchor; 2]) -> Wire {
        Wire {
            ends,
            style: WireStyle {
                route: Route::Elbow,
                ..WireStyle::default()
            },
            label: "".into(),
            fraction: 0.5,
        }
    }

    #[test]
    fn dragging_an_endpoint_recomputes_the_middle_leg() {
        let mut line = elbow([Anchor::Free([0., 0.]), Anchor::Free([200., 100.])]);
        assert_eq!(
            line.path(&[]).unwrap(),
            [[0., 0.], [100., 0.], [100., 100.], [200., 100.]]
        );
        line.ends[1] = Anchor::Free([100., 200.]);
        assert_eq!(
            line.path(&[]).unwrap(),
            [[0., 0.], [0., 100.], [100., 100.], [100., 200.]]
        );
        line.ends[1] = Anchor::Free([100., 0.]);
        assert_eq!(line.path(&[]).unwrap(), [[0., 0.], [100., 0.]]);
        line.ends[1] = line.ends[0];
        assert_eq!(line.path(&[]).unwrap(), [[0., 0.]]);
    }

    #[test]
    fn follows_moving_cards_and_routes_around_outward_ports() {
        let mut cards = [
            bounds(1, CardStyle::Box, &[[0., 0.], [100., 100.]], 0.),
            bounds(2, CardStyle::Box, &[[200., 0.], [300., 100.]], 0.),
        ];
        let mut line = elbow([Anchor::Bound(1, Some([0.5, 0.])), Anchor::Bound(2, Some([1., 0.5]))]);
        assert_eq!(
            line.path(&cards).unwrap(),
            [[50., 0.], [50., -20.], [320., -20.], [320., 50.], [300., 50.]]
        );
        line.ends[1] = Anchor::Bound(2, None);
        assert_eq!(
            line.path(&cards).unwrap(),
            [[50., 0.], [50., -20.], [150., -20.], [150., 50.], [200., 50.]]
        );
        line.ends[0] = Anchor::Bound(1, None);
        assert_eq!(line.path(&cards).unwrap(), [[100., 50.], [200., 50.]]);
        cards[1].center = [170., 80.];
        assert_eq!(
            line.path(&cards).unwrap(),
            [[100., 50.], [110., 50.], [110., 80.], [120., 80.]]
        );
    }
}
