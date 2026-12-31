//! All geometry here is in board units. Hit testing uses the same polyline as painting.
use super::*;
use BoardPoint as P;

pub(super) fn distance(a: P, b: P) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn dot(a: P, b: P) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}
pub(super) fn minus(a: P, b: P) -> P {
    offset(a, b, -1.)
}
fn segment(p: P, a: P, b: P) -> f64 {
    let d = minus(b, a);
    let t = (dot(minus(p, a), d) / dot(d, d).max(1e-12)).clamp(0., 1.);
    distance(p, offset(a, d, t))
}
fn crosses(a: P, b: P, c: P, d: P, r: f64) -> bool {
    let orient = |a: P, b: P, c: P| (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
    (orient(a, b, c) * orient(a, b, d) < 0. && orient(c, d, a) * orient(c, d, b) < 0.)
        || segment(a, c, d) <= r
        || segment(b, c, d) <= r
        || segment(c, a, b) <= r
        || segment(d, a, b) <= r
}
pub(super) fn hits(path: &[P], a: P, b: P, r: f64) -> bool {
    if let [p] = path {
        return segment(*p, a, b) <= r;
    }
    path.windows(2).any(|s| crosses(a, b, s[0], s[1], r))
}
pub(super) fn projection(path: &[P], p: P) -> f64 {
    let mut best = f64::INFINITY;
    let mut at = 0.;
    let mut total = 0.;
    for s in path.windows(2) {
        let d = minus(s[1], s[0]);
        let ratio = (dot(minus(p, s[0]), d) / dot(d, d).max(1e-12)).clamp(0., 1.);
        let gap = distance(p, offset(s[0], d, ratio));
        let length = distance(s[0], s[1]);
        if gap < best {
            at = total + ratio * length;
            best = gap;
        }
        total += length;
    }
    (at / total.max(1e-10)).clamp(0., 1.)
}
pub(super) fn along(path: &[P], fraction: f64) -> P {
    let mut left = path.windows(2).map(|s| distance(s[0], s[1])).sum::<f64>() * fraction;
    for s in path.windows(2) {
        let len = distance(s[0], s[1]);
        if len >= left {
            return offset(s[0], minus(s[1], s[0]), left / len.max(1e-10));
        }
        left -= len;
    }
    path.first().copied().unwrap_or_default()
}

pub(super) fn bounds(id: u64, style: CardStyle, path: &[P], pad: f64) -> BoardCard {
    let mut lo = path[0];
    let mut hi = lo;
    for p in path {
        for i in 0..2 {
            lo[i] = lo[i].min(p[i]);
            hi[i] = hi[i].max(p[i]);
        }
    }
    BoardCard {
        id,
        style,
        center: offset(lo, hi, 1.).map(|v| v / 2.),
        extent: minus(hi, lo).map(|v| v + 2. * pad),
        title: "".into(),
        text: "".into(),
        image: None,
        color: 0,
    }
}

const SIDES: [P; 4] = [[1., 0.], [0., 1.], [-1., 0.], [0., -1.]];
impl BoardCard {
    fn angle(&self) -> f64 {
        match self.style {
            CardStyle::Ink(angle) => angle.into(),
            _ => 0.,
        }
    }
    pub(super) fn outer_extent(&self) -> P {
        if self.angle() == 0. {
            return self.extent;
        }
        let (sin, cos) = transform::sin_cos(self.angle());
        std::array::from_fn(|i| self.extent[i] * cos.abs() + self.extent[1 - i] * sin.abs())
    }
    fn world(&self, p: P) -> P {
        if self.angle() == 0. {
            return p;
        }
        offset(self.center, transform::rotate(self.angle())(minus(p, self.center)), 1.)
    }
    pub(super) fn corners(&self) -> [P; 5] {
        let [x, y] = self.center;
        let [a, b] = self.extent.map(|n| n / 2.);
        [
            [x - a, y - b],
            [x + a, y - b],
            [x + a, y + b],
            [x - a, y + b],
            [x - a, y - b],
        ]
        .map(|p| self.world(p))
    }
    pub(super) fn port(&self, side: u8) -> P {
        let normal = SIDES[side as usize % 4];
        self.world([
            self.center[0] + normal[0] * self.extent[0] / 2.,
            self.center[1] + normal[1] * self.extent[1] / 2.,
        ])
    }
    fn nearest(&self, p: P) -> u8 {
        (0..4)
            .min_by(|&a, &b| distance(self.port(a), p).total_cmp(&distance(self.port(b), p)))
            .unwrap_or(0)
    }
    pub(super) fn anchor(&self, p: P, r: f64) -> Anchor {
        if self.angle() != 0. {
            let local = offset(self.center, transform::rotate(-self.angle())(minus(p, self.center)), 1.);
            let unrotated = BoardCard {
                style: CardStyle::Ink(0),
                ..self.clone()
            };
            return unrotated.anchor(local, r);
        }
        let side = self.nearest(p);
        let port = self.port(side);
        // At a port snap to the middle. The rest of the border is also a valid fixed target.
        let mut edge = port;
        if distance(port, p) > r && self.style != CardStyle::Round {
            let relative = minus(p, self.center);
            let side = (0..4)
                .min_by(|&a, &b| {
                    let gap = |i: usize| (self.extent[i % 2] / 2. - dot(relative, SIDES[i])).abs();
                    gap(a).total_cmp(&gap(b))
                })
                .unwrap_or(0);
            edge = self.port(side as u8);
            let k = 1 - side % 2;
            let half = self.extent[k] / 2.;
            edge[k] += relative[k].clamp(-half, half);
            if distance(p, edge) > 8. {
                return Anchor::Bound(self.id, None);
            }
        } else if distance(port, p) > r {
            return Anchor::Bound(self.id, None);
        }
        Anchor::Bound(
            self.id,
            Some(std::array::from_fn(|i| {
                ((edge[i] - self.center[i]) / self.extent[i] + 0.5).clamp(0., 1.)
            })),
        )
    }
}
impl Anchor {
    pub(super) fn target(self) -> Option<u64> {
        match self {
            Self::Free(_) => None,
            Self::Bound(id, _) => Some(id),
        }
    }
    fn point(self, cards: &[BoardCard], toward: Option<P>) -> Option<(P, P)> {
        match self {
            Self::Free(p) => Some((p, [0.; 2])),
            Self::Bound(id, fixed) => {
                let card = cards.iter().find(|c| c.id == id)?;
                if let Some(ratio) = fixed {
                    let pos = std::array::from_fn(|k| card.center[k] + (ratio[k] - 0.5) * card.extent[k]);
                    let normal = if (ratio[0] - 0.5).abs() > (ratio[1] - 0.5).abs() {
                        [(ratio[0] - 0.5).signum(), 0.]
                    } else {
                        [0., (ratio[1] - 0.5).signum()]
                    };
                    return Some((card.world(pos), transform::rotate(card.angle())(normal)));
                }
                let Some(side) = toward.map(|p| card.nearest(p)) else {
                    return Some((card.center, [0.; 2]));
                };
                Some((card.port(side), transform::rotate(card.angle())(SIDES[side as usize])))
            }
        }
    }
    pub(super) fn snap(self, cards: &[BoardCard], p: P) -> Anchor {
        let Some((origin, _)) = self.point(cards, Some(p)) else {
            return Anchor::Free(p);
        };
        let [x, y] = minus(p, origin);
        let step = std::f64::consts::PI / 12.;
        let angle = (y.atan2(x) / step).round() * step;
        Anchor::Free(offset(origin, [angle.cos(), angle.sin()], x.hypot(y)))
    }
}

impl Wire {
    pub(super) fn path(&self, cards: &[BoardCard]) -> Option<Vec<P>> {
        let [start, end] = self.ends;
        let (a, mut na) = start.point(cards, Some(end.point(cards, None)?.0))?;
        let (b, mut nb) = end.point(cards, Some(a))?;
        let delta = minus(b, a);
        let axis = usize::from(delta[1].abs() > delta[0].abs());
        if na == [0.; 2] {
            na[axis] = delta[axis].signum();
        }
        if nb == [0.; 2] {
            nb[axis] = -delta[axis].signum();
        }
        let mut points = vec![a];
        match self.style.route {
            Route::Straight => {}
            Route::Elbow if self.manual_path.len() >= 3 => {
                return Some(elbow::reattach(&self.manual_path, a, b));
            }
            Route::Elbow => {
                // Curves leave a rotated edge along its normal. Elbows use the
                // closest cardinal direction to keep every leg orthogonal.
                let cardinal = |[x, y]: P| {
                    if x.abs() > y.abs() {
                        [x.signum(), 0.]
                    } else {
                        [0., y.signum()]
                    }
                };
                let [na, nb] = [na, nb].map(cardinal);
                let bend = |a: P, b: P, axis: usize, points: &mut Vec<P>| {
                    let mut p = a;
                    p[axis] = (a[axis] + b[axis]) / 2.;
                    points.push(p);
                    p[1 - axis] = b[1 - axis];
                    points.push(p);
                };
                let axis = usize::from(na[0] == 0.);
                let away = dot(delta, na) < 0. || dot(delta, nb) > 0.;
                if away || na == nb {
                    let c = offset(a, na, 24.);
                    let d = offset(b, nb, 24.);
                    points.push(c);
                    if na == nb {
                        let mut p = c;
                        p[axis] = if na[axis] > 0. {
                            c[axis].max(d[axis])
                        } else {
                            c[axis].min(d[axis])
                        };
                        points.push(p);
                        p[1 - axis] = d[1 - axis];
                        points.push(p);
                    } else {
                        bend(c, d, 1 - axis, &mut points);
                    }
                    points.push(d);
                } else if dot(na, nb) == 0. {
                    let mut p = a;
                    p[axis] = b[axis];
                    points.push(p);
                } else {
                    bend(a, b, axis, &mut points);
                }
            }
            Route::Curve => {
                let reach = distance(a, b) * 0.45;
                let c = offset(a, na, reach);
                let d = offset(b, nb, reach);
                for i in 1..40 {
                    let t = i as f64 / 40.;
                    let u = 1. - t;
                    points.push(std::array::from_fn(|k| {
                        u * u * u * a[k] + 3. * u * u * t * c[k] + 3. * u * t * t * d[k] + t * t * t * b[k]
                    }));
                }
            }
        }
        points.push(b);
        if self.style.route == Route::Elbow {
            return Some(elbow::simplify(points));
        }
        points.dedup();
        Some(points)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_fast_eraser_catches_crossings_and_dots() {
        let path = [[1., -8.], [1., 7.]];
        assert!(hits(&path, [-50., 0.], [50., 1.], 1.));
        assert!(!hits(&path, [-50., 9.], [50., 9.], 1.));
        assert!(hits(&path[..1], [1., -8.], [1., -8.], 1.));
    }
    #[test]
    fn fixed_and_floating_ports_follow_the_card() {
        let mut card = bounds(1, CardStyle::Box, &[[0., 0.], [80., 40.]], 0.);
        let mut wire = Wire {
            ends: [Anchor::Bound(1, None), Anchor::Free([200., 80.])],
            style: WireStyle::default(),
            manual_path: vec![],
            label: "".into(),
            fraction: 0.5,
        };
        assert_eq!(wire.path(&[card.clone()]).unwrap()[0], [80., 20.]);
        card.center = [300., 80.];
        assert_eq!(wire.path(&[card.clone()]).unwrap()[0], [260., 80.]);
        wire.ends[0] = Anchor::Bound(1, Some([0.5, 1.]));
        wire.style.route = Route::Elbow;
        let p = wire.path(&[card]).unwrap();
        assert_eq!(p[0], [300., 100.]);
        assert!(p.windows(2).all(|s| s[0][0] == s[1][0] || s[0][1] == s[1][1]));
        assert!(wire.path(&[]).is_none());
    }
    #[test]
    fn fixed_port_turns_with_the_stroke_and_elbows_stay_orthogonal() {
        let card = bounds(1, CardStyle::Ink(90), &[[0., 0.], [100., 60.]], 0.);
        let source = card.anchor([50., 80.], 8.);
        assert_eq!(source, Anchor::Bound(1, Some([1., 0.5])));
        let wire = Wire {
            ends: [source, Anchor::Free([200., 150.])],
            style: WireStyle {
                route: Route::Elbow,
                ..WireStyle::default()
            },
            manual_path: vec![],
            label: "".into(),
            fraction: 0.5,
        };
        for angle in [0, 30, 90, 175, 270] {
            let mut card = card.clone();
            card.style = CardStyle::Ink(angle);
            let port = card.port(0);
            let path = wire.path(&[card]).unwrap();
            assert_eq!(path[0], port);
            assert!(path.windows(2).all(|s| s[0][0] == s[1][0] || s[0][1] == s[1][1]));
        }
    }
    #[test]
    fn label_follows_distance_on_a_bent_path() {
        let path = [[1., 1.], [7., 1.], [7., 5.]];
        let d = projection(&path, [8., 3.]);
        assert_eq!(d, 0.8);
        assert_eq!(along(&path, d), [7., 3.]);
        assert_eq!(projection(&path, [7., 25.]), 1.);
    }
    #[test]
    fn shift_snaps_to_fifteen_degrees() {
        let Anchor::Free(p) = Anchor::Free([0.; 2]).snap(&[], [100., 24.]) else {
            panic!()
        };
        assert!((p[1].atan2(p[0]).to_degrees() - 15.).abs() < 1e-8);
    }
}
