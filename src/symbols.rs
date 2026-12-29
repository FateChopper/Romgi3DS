//! Single-ink menu pictograms. Coordinates use a 100-unit square.
//! The paths leave all counters transparent, including the spanner's eye.
use egui::{vec2, Color32, Mesh, Painter, Pos2, Rect, Shape, Stroke, Vec2};
use std::f32::consts::{FRAC_1_SQRT_2, PI, TAU};

pub fn draw(p: &Painter, index: usize, rect: Rect, ink: Color32) {
    let edge = rect.width().min(rect.height());
    if !edge.is_finite() || edge <= 0. || ink == Color32::TRANSPARENT {
        return;
    }
    let g = Glyph {
        p,
        ink,
        origin: rect.center() - Vec2::splat(edge / 2.),
        unit: edge / 100.,
    };
    match index {
        0 => g.bag(true, false),
        1 => {
            g.line(&[(60., 60.), (90., 90.)], 13.);
            p.circle_stroke(g.pt(38., 38.), 29. * g.unit, Stroke::new(9.8 * g.unit, ink));
        }
        2 => {
            g.line(&[(50., 9.), (50., 61.)], 10.5);
            g.path(&[(27., 42.), (50., 65.), (73., 42.)], 5., 10.5, false);
            g.path(
                &[(10., 64.), (10., 89.), (90., 89.), (90., 64.)],
                12.,
                9.5,
                false,
            );
        }
        3 => {
            // Two hardbacks and a third volume leaning on its neighbours.
            for x in [7., 37.] {
                g.path(
                    &[(x, 13.), (x + 19., 13.), (x + 19., 88.), (x, 88.)],
                    6.,
                    7.4,
                    true,
                );
                g.line(&[(x + 2., 31.), (x + 17., 31.)], 6.);
                g.line(&[(x + 2., 71.), (x + 17., 71.)], 6.);
            }
            g.path(
                &[(64., 21.), (81., 17.), (95., 84.), (78., 88.)],
                5.,
                7.4,
                true,
            );
            g.line(&[(69., 37.), (83., 34.)], 6.);
        }
        4 => {
            let star: Vec<_> = (0..10)
                .map(|i| {
                    let a = TAU * i as f32 / 10.;
                    let r = if i % 2 == 0 { 50. } else { 26. };
                    (50. + r * a.sin(), 54. - r * a.cos())
                })
                .collect();
            g.path(&star, 8.4, 8.8, true);
        }
        5 => g.store(),
        6 => {
            g.path(
                &[(34., 78.), (34., 24.), (84., 12.), (84., 65.)],
                4.,
                9.,
                false,
            );
            g.line(&[(34., 33.), (84., 21.)], 10.);
            for (x, y) in [(23., 79.), (73., 66.)] {
                let oval = (0..36)
                    .map(|i| {
                        let a = TAU * i as f32 / 36.;
                        g.pt(x + 15.2 * a.cos(), y - 4. * a.cos() + 11.8 * a.sin())
                    })
                    .collect();
                p.add(Shape::convex_polygon(oval, ink, Stroke::NONE));
            }
        }
        7 => {
            g.sub(0., 0., 86.).bag(false, true);
            g.sub(41., 41., 59.).wrench(false);
        }
        8 => {
            g.path(&[(7., 46.), (50., 9.), (93., 46.)], 7., 9.5, false);
            g.path(
                &[
                    (18., 39.),
                    (18., 90.),
                    (41., 90.),
                    (41., 62.),
                    (59., 62.),
                    (59., 90.),
                    (82., 90.),
                    (82., 39.),
                ],
                6.,
                8.5,
                false,
            );
        }
        9 => g.wrench(false),
        10 => g.bag(false, false),
        11 => g.gamepad(),
        12 => g.wrench(true),
        13 => {
            for (inset, y) in [(10., 9.), (17., 57.)] {
                let right = 100. - inset;
                g.path(
                    &[(inset, y), (right, y), (right, y + 34.), (inset, y + 34.)],
                    7.,
                    8.,
                    true,
                );
            }
        }
        14 => {
            g.line(&[(14., 30.), (86., 30.)], 9.);
            g.path(&[(70., 11.), (90., 30.), (70., 49.)], 5., 9., false);
            g.line(&[(86., 70.), (14., 70.)], 9.);
            g.path(&[(30., 51.), (10., 70.), (30., 89.)], 5., 9., false);
        }
        15 => {
            let dial = (0..=48)
                .map(|i| {
                    let a = PI * (5. / 6. + i as f32 / 36.);
                    g.pt(50. + 42. * a.cos(), 58. + 42. * a.sin())
                })
                .collect();
            g.stroke(dial, 8.5, false);
            for i in [0, 1, 2, 4] {
                let a = PI * (1. + i as f32 / 4.);
                let at = |r: f32| (50. + r * a.cos(), 58. + r * a.sin());
                g.line(&[at(40.), at(31.)], 7.);
            }
            g.line(&[(50., 58.), (71., 36.)], 8.);
            g.dot(50., 58., 8.);
        }
        16 => {
            for y in [30., 70.] {
                g.line(&[(17., y), (34., y)], 8.);
            }
            g.line(&[(7., 50.), (27., 50.)], 8.);
            p.circle_stroke(g.pt(66., 50.), 26. * g.unit, Stroke::new(9. * g.unit, ink));
        }
        17 => {
            g.ring();
            let meridian = (0..48)
                .map(|i| {
                    let a = TAU * i as f32 / 48.;
                    g.pt(50. + 17. * a.cos(), 50. + 41. * a.sin())
                })
                .collect();
            g.stroke(meridian, 6.8, true);
            g.line(&[(10., 50.), (90., 50.)], 7.);
        }
        18 => {
            g.path(
                &[
                    (8., 34.),
                    (24., 34.),
                    (46., 14.),
                    (46., 86.),
                    (24., 66.),
                    (8., 66.),
                ],
                5.,
                8.,
                true,
            );
            for r in [29., 48.] {
                let wave = (0..=24)
                    .map(|i| {
                        let a = (i as f32 / 12. - 1.) * 0.73;
                        g.pt(43. + r * a.cos(), 50. + r * a.sin())
                    })
                    .collect();
                g.stroke(wave, 8.5, false);
            }
        }
        19 => {
            g.path(
                &[(9., 91.), (16., 65.), (73., 8.), (92., 27.), (35., 84.)],
                5.,
                8.,
                true,
            );
            g.line(&[(60., 21.), (79., 40.)], 7.);
            g.line(&[(16., 65.), (35., 84.)], 6.5);
        }
        20 => {
            g.path(
                &[(14., 9.), (73., 9.), (86., 22.), (86., 91.), (14., 91.)],
                5.,
                8.,
                true,
            );
            g.path(
                &[(31., 11.), (31., 49.), (67., 49.), (67., 11.)],
                5.,
                7.,
                false,
            );
            for x in [33., 50., 67.] {
                g.line(&[(x, 75.), (x, 89.)], 7.);
            }
        }
        21 => {
            g.path(&[(33., 10.), (10., 32.), (33., 54.)], 5., 9.5, false);
            g.path(
                &[(14., 32.), (90., 32.), (90., 82.), (33., 82.)],
                25.,
                9.5,
                false,
            );
        }
        22 => {
            g.ring();
            g.line(&[(35., 35.), (65., 65.)], 9.);
            g.line(&[(35., 65.), (65., 35.)], 9.);
        }
        23 => {
            g.ring();
            // Optical centering leaves slightly more room behind the vertical edge.
            let mut play = Vec::with_capacity(27);
            for (a, b, c) in [
                ((37., 34.), (37., 25.), (45., 30.)),
                ((69., 45.), (77., 50.), (69., 55.)),
                ((45., 70.), (37., 75.), (37., 66.)),
            ] {
                let (a, b, c) = (g.pt(a.0, a.1), g.pt(b.0, b.1), g.pt(c.0, c.1));
                for j in 0..=8 {
                    let t = j as f32 / 8.;
                    play.push(a.lerp(b, t).lerp(b.lerp(c, t), t));
                }
            }
            p.add(Shape::convex_polygon(play, ink, Stroke::NONE));
        }
        24 => {
            g.ring();
            for x in [40., 60.] {
                g.line(&[(x, 34.), (x, 66.)], 10.5);
            }
        }
        25 => {
            g.path(
                &[
                    (19., 33.),
                    (13., 33.),
                    (13., 90.),
                    (87., 90.),
                    (87., 33.),
                    (81., 33.),
                ],
                7.,
                8.,
                false,
            );
            g.line(&[(50., 55.), (50., 11.)], 9.);
            g.path(&[(31., 28.), (50., 9.), (69., 28.)], 5., 9., false);
            g.line(&[(42., 73.), (58., 73.)], 6.5);
        }
        26 => {
            // Cloud with a short arrow, drawn in the same ink as the bag.
            let mut outline = Vec::new();
            for (x, y, r, start, end) in [
                (24., 60., 17., 90., 263.),
                (49., 40., 27., 174., 367.),
                (76., 60., 17., 270., 450.),
            ] {
                for n in 0..=32 {
                    let a = (start + (end - start) * n as f32 / 32.).to_radians();
                    outline.push(g.pt(x + r * a.cos(), y + r * a.sin()));
                }
            }
            outline.extend([g.pt(66., 77.)]);
            outline.insert(0, g.pt(34., 77.));
            g.stroke(outline, 8., false);
            g.line(&[(50., 43.), (50., 87.)], 8.);
            g.path(&[(37., 75.), (50., 89.), (63., 75.)], 3., 8., false);
        }
        _ => {}
    }
}

struct Glyph<'a> {
    p: &'a Painter,
    ink: Color32,
    origin: Pos2,
    unit: f32,
}

impl Glyph<'_> {
    fn pt(&self, x: f32, y: f32) -> Pos2 {
        self.origin + vec2(x, y) * self.unit
    }
    fn sub(&self, x: f32, y: f32, size: f32) -> Self {
        Self {
            origin: self.pt(x, y),
            unit: self.unit * size / 100.,
            ..*self
        }
    }
    fn dot(&self, x: f32, y: f32, r: f32) {
        self.p.circle_filled(self.pt(x, y), self.unit * r, self.ink);
    }
    fn ring(&self) {
        self.p.circle_stroke(
            self.pt(50., 50.),
            42. * self.unit,
            Stroke::new(8. * self.unit, self.ink),
        );
    }
    fn line(&self, points: &[(f32, f32)], width: f32) {
        self.path(points, 0., width, false);
    }
    // Trim both limbs at each corner and bridge them with a tangent quadratic.
    fn path(&self, points: &[(f32, f32)], radius: f32, width: f32, closed: bool) {
        let n = points.len();
        let mut path = Vec::with_capacity(n * 9);
        let point = |i: usize| self.pt(points[i].0, points[i].1);
        for i in 0..n {
            let b = point(i);
            if radius == 0. || (!closed && (i == 0 || i == n - 1)) {
                path.push(b);
                continue;
            }
            let v = point((i + n - 1) % n) - b;
            let w = point((i + 1) % n) - b;
            let d = (radius * self.unit).min(v.length().min(w.length()) * 0.49);
            let a = b + v.normalized() * d;
            let c = b + w.normalized() * d;
            for k in 0..=8 {
                let t = k as f32 / 8.;
                path.push(a.lerp(b, t).lerp(b.lerp(c, t), t));
            }
        }
        self.stroke(path, width, closed);
    }
    fn stroke(&self, path: Vec<Pos2>, width: f32, closed: bool) {
        let stroke = Stroke::new(width * self.unit, self.ink);
        if closed {
            self.p.add(Shape::closed_line(path, stroke));
        } else {
            for end in [path[0], path[path.len() - 1]] {
                self.p.circle_filled(end, stroke.width / 2., self.ink);
            }
            self.p.add(Shape::line(path, stroke));
        }
    }
    fn bag(&self, face: bool, cut: bool) {
        let mut body = vec![(37., 92.), (8., 92.), (14., 32.), (86., 32.), (87., 40.)];
        if !cut {
            body = vec![(8., 92.), (14., 32.), (86., 32.), (92., 92.)];
        }
        self.path(&body, 7.5, 8.5, !cut);
        let handle = (0..=32)
            .map(|i| {
                let a = PI * i as f32 / 32.;
                self.pt(50. - 22. * a.cos(), 32. - 24. * a.sin())
            })
            .collect();
        self.stroke(handle, 8.5, false);
        if face {
            self.dot(35., 55., 5.);
            self.dot(65., 55., 5.);
            let smile = (0..=24)
                .map(|i| {
                    let t = i as f32 / 12. - 1.;
                    self.pt(50. + 15. * t, 74. - 7.5 * t * t)
                })
                .collect();
            self.stroke(smile, 6.6, false);
        }
    }
    fn store(&self) {
        self.path(
            &[(15., 49.), (15., 89.), (85., 89.), (85., 49.)],
            7.,
            8.,
            false,
        );
        self.path(
            &[(38., 88.), (38., 64.), (62., 64.), (62., 88.)],
            5.,
            7.,
            false,
        );
        self.path(
            &[(7., 39.), (19., 12.), (81., 12.), (93., 39.)],
            7.,
            8.,
            false,
        );
        self.line(&[(7., 39.), (93., 39.)], 7.);
        for i in 0..4 {
            let x = 7. + i as f32 * 21.5;
            let scallop = (0..=16)
                .map(|j| {
                    let a = PI * j as f32 / 16.;
                    self.pt(x + 10.75 * (1. - a.cos()), 39. + 11. * a.sin())
                })
                .collect();
            self.stroke(scallop, 7., false);
        }
        for i in -1..=1 {
            self.line(
                &[(50. + i as f32 * 15.5, 13.), (50. + i as f32 * 21.5, 39.)],
                6.,
            );
        }
    }
    fn gamepad(&self) {
        let mut outline = Vec::new();
        let mut a = self.pt(50., 25.);
        for (x1, y1, x2, y2, x3, y3) in [
            (38., 25., 36., 19., 27., 20.),
            (14., 21., 11., 35., 7., 55.),
            (2., 84., 15., 89., 28., 73.),
            (37., 62., 35., 63., 50., 63.),
            (65., 63., 63., 62., 72., 73.),
            (85., 89., 98., 84., 93., 55.),
            (89., 35., 86., 21., 73., 20.),
            (64., 19., 62., 25., 50., 25.),
        ] {
            let (b, c, d) = (self.pt(x1, y1), self.pt(x2, y2), self.pt(x3, y3));
            for i in 0..14 {
                let t = i as f32 / 14.;
                let m = b.lerp(c, t);
                outline.push(a.lerp(b, t).lerp(m, t).lerp(m.lerp(c.lerp(d, t), t), t));
            }
            a = d;
        }
        self.stroke(outline, 8., true);
        self.line(&[(23., 43.), (41., 43.)], 7.);
        self.line(&[(32., 34.), (32., 52.)], 7.);
        self.dot(64., 48., 5.);
        self.dot(76., 38., 5.);
    }

    // Build two halves along the handle axis. The annular tail, shank and
    // fork meet at shared edges so even translucent banner icons stay flat.
    fn wrench(&self, mirror: bool) {
        let map =
            |u: f32, v: f32| self.pt(16. + (u + v) * FRAC_1_SQRT_2, 84. + (v - u) * FRAC_1_SQRT_2);
        let mut mesh = Mesh::default();
        for sign in [1., -1.] {
            let xy = |x, y| map(x, y * sign);
            let mut rim = Vec::new();
            let mut hole = Vec::new();
            for j in 0..=24 {
                let t = j as f32 / 24.;
                let a = PI - (PI - 0.74) * t;
                rim.push(xy(13. * a.cos(), 13. * a.sin()));
                hole.push(xy(-5.1 * (PI * t).cos(), 5.1 * (PI * t).sin()));
            }
            let eye_end = hole.len();
            for (x, y) in [
                (11., 8.1),
                (12.5, 7.9),
                (48., 7.9),
                (50., 8.2),
                (51.5, 9.),
                (52.6, 10.6),
            ] {
                rim.push(xy(x, y));
                hole.push(xy(x, 0.));
            }
            for i in 0..rim.len() - 1 {
                let b = mesh.vertices.len() as u32;
                for v in [rim[i], rim[i + 1], hole[i], hole[i + 1]] {
                    mesh.colored_vertex(v, self.ink);
                }
                mesh.add_triangle(b, b + 1, b + 2);
                mesh.add_triangle(b + 1, b + 2, b + 3);
            }
            let neck = rim.len() - 1;
            for j in 1..=32 {
                let a = 2.7 - 2.18 * j as f32 / 32.;
                rim.push(xy(75. + 24.8 * a.cos(), 24.8 * a.sin()));
            }
            for (x, y) in [
                (97., 11.3),
                (96.8, 10.4),
                (96., 9.8),
                (95., 9.6),
                (77., 9.6),
                (75.8, 9.2),
                (69.7, 3.1),
                (69.2, 2.),
                (69.2, 0.),
            ] {
                rim.push(xy(x, y));
            }
            let pivot = mesh.vertices.len() as u32;
            mesh.colored_vertex(xy(69., 12.), self.ink);
            for &v in &rim[neck..] {
                mesh.colored_vertex(v, self.ink);
            }
            mesh.colored_vertex(xy(52.6, 0.), self.ink);
            for i in pivot + 1..mesh.vertices.len() as u32 - 1 {
                mesh.add_triangle(pivot, i, i + 1);
            }
            mesh.add_triangle(pivot, mesh.vertices.len() as u32 - 1, pivot + 1);
            // Feather only the exposed edges, never the interior seams.
            for (edge, dir) in [(&rim[..], sign), (&hole[..eye_end], -sign)] {
                let base = mesh.vertices.len() as u32;
                for (i, &v) in edge.iter().enumerate() {
                    let prev = edge[i.saturating_sub(1)];
                    let next = edge[(i + 1).min(edge.len() - 1)];
                    let normal = (next - prev).normalized().rot90() * (-dir);
                    mesh.colored_vertex(v, self.ink);
                    mesh.colored_vertex(
                        v + normal / self.p.pixels_per_point(),
                        Color32::TRANSPARENT,
                    );
                    if i > 0 {
                        let j = base + 2 * i as u32;
                        mesh.add_triangle(j - 2, j - 1, j);
                        mesh.add_triangle(j - 1, j, j + 1);
                    }
                }
            }
        }
        if mirror {
            let axis = 2. * self.pt(50., 50.).x;
            for v in &mut mesh.vertices {
                v.pos.x = axis - v.pos.x;
            }
        }
        self.p.add(Shape::mesh(mesh));
    }
}
