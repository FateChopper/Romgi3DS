use crate::model::Key;
use crate::{art::Art, model::*};
use egui::{
    epaint::{RectShape, Vertex},
    *,
};
use std::f32::consts::TAU;

const INK: Color32 = Color32::from_rgb(27, 65, 84);
const SOFT: Color32 = Color32::from_rgb(67, 100, 119);
const TEAL: Color32 = Color32::from_rgb(0, 131, 160);
const ORANGE: Color32 = Color32::from_rgb(255, 131, 27);
const WHITE: Color32 = Color32::WHITE;
const MIDDLE: Align2 = Align2::CENTER_CENTER;
const LEFT: Align2 = Align2::LEFT_CENTER;
const RIGHT: Align2 = Align2::RIGHT_CENTER;
fn box_at(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_center_size(pos2(x, y), vec2(w, h))
}
fn wash(a: u8) -> Color32 {
    Color32::from_white_alpha(a)
}
fn dark(a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(14, 79, 107, a)
}
fn label(p: &Painter, c: Pos2, align: Align2, value: &str, size: f32, color: Color32, max: f32) {
    let text = p.layout_no_wrap(value.to_owned(), FontId::proportional(size), color);
    if text.size().x < max {
        p.galley(align.anchor_size(c, text.size()).min, text, color);
    } else {
        let mut job = text::LayoutJob::simple_singleline(
            value.to_owned(),
            // Leave room for pixel rounding when laying out the smaller font.
            FontId::proportional((size * max * 0.97 / text.size().x).max(size * 0.76)),
            color,
        );
        job.wrap.max_width = max;
        job.wrap.max_rows = 1;
        job.wrap.break_anywhere = true;
        let galley = p.layout_job(job);
        p.galley(align.anchor_size(c, galley.size()).min, galley, color);
    }
}
fn panel(p: &Painter, r: Rect, rad: u8, color: Color32) {
    let mut shadow = RectShape::filled(r.translate(vec2(0., 4.)), rad, dark(38));
    shadow.blur_width = 10.;
    p.add(shadow);
    p.rect_filled(r, rad, color);
    p.rect_stroke(r, rad, Stroke::new(1.6_f32, wash(220)), StrokeKind::Inside);
}
fn focus(p: &Painter, r: Rect, rad: u8) {
    p.rect_stroke(
        r.expand(1.),
        rad,
        Stroke::new(3.0_f32, ORANGE),
        StrokeKind::Outside,
    );
    p.rect_stroke(
        r.expand(4.),
        rad + 3,
        Stroke::new(1.4_f32, wash(240)),
        StrokeKind::Outside,
    );
}
fn uv(i: usize) -> Rect {
    let origin = pos2((i % 3) as f32 / 3., (i / 3) as f32 / 3.);
    Rect::from_min_size(origin, vec2(1. / 3., 1. / 3.)).shrink(0.0036)
}
fn icon(p: &Painter, atlas: TextureId, i: usize, r: Rect, radius: u8) {
    p.add(RectShape::filled(r, radius, WHITE).with_texture(atlas, uv(i)));
}
fn sparkle(p: &Painter, x: f32, y: f32, s: f32, alpha: u8) {
    for i in 0..4 {
        let u = Vec2::angled(i as f32 * TAU / 4.);
        let v = u.rot90();
        let c = pos2(x, y);
        p.add(Shape::convex_polygon(
            vec![c, c + u * s, c + (u + v) * s * 0.26, c + v * s],
            wash(alpha),
            Stroke::NONE,
        ));
    }
}
fn arrow(p: &Painter, c: Pos2, dir: f32, color: Color32) {
    p.add(Shape::line(
        vec![
            c + vec2(-dir * 4., -8.),
            c + vec2(dir * 4., 0.),
            c + vec2(-dir * 4., 8.),
        ],
        Stroke::new(4.0_f32, color),
    ));
}
fn lens(p: &Painter, c: Pos2, col: Color32) {
    p.circle_stroke(c - vec2(2., 2.), 7.8, Stroke::new(3.0_f32, col));
    p.line_segment(
        [c + vec2(4., 4.), c + vec2(11., 11.)],
        Stroke::new(3.5_f32, col),
    );
}
fn badge(p: &Painter, c: Pos2, s: &str) {
    p.circle_filled(c, 12.5, SOFT);
    label(p, c, MIDDLE, s, 16., WHITE, 20.);
}

pub struct View {
    atlas: TextureHandle,
    art: Art,
    hits: Vec<(Rect, Action)>,
    serial: u64,
}
impl View {
    pub fn new(ctx: &Context) -> Self {
        let mut fonts = FontDefinitions::default();
        fonts.font_data.insert(
            "Nunito".to_string(),
            FontData::from_static(include_bytes!("../assets/Nunito_700Bold.ttf")).into(),
        );
        fonts
            .families
            .get_mut(&FontFamily::Proportional)
            .unwrap()
            .insert(0, "Nunito".into());
        ctx.set_fonts(fonts);
        let img = image::load_from_memory(include_bytes!("../assets/icons.webp"))
            .unwrap()
            .into_rgba8();
        let atlas = ctx.load_texture(
            "Island",
            ColorImage::from_rgba_unmultiplied(
                [img.width() as usize, img.height() as usize],
                img.as_raw(),
            ),
            TextureOptions {
                mipmap_mode: Some(TextureFilter::Linear),
                ..TextureOptions::LINEAR
            },
        );
        Self {
            atlas,
            art: Art::new(),
            hits: vec![],
            serial: 0,
        }
    }
    pub fn input(&mut self, m: &mut Model, keys: &[Key], ppp: f32, t: f64) {
        m.ticks = t;
        for &k in keys {
            if let Key::Tap(x, y) = k {
                if self.serial == m.serial {
                    if let Some((_, a)) = self
                        .hits
                        .iter()
                        .rev()
                        .find(|(r, _)| r.contains(pos2(x / ppp, y / ppp)))
                    {
                        m.act(*a)
                    }
                }
            } else {
                m.input(k)
            }
        }
    }
    fn hit(&mut self, r: Rect, a: Action) {
        self.hits.push((r, a))
    }
    pub fn draw(&mut self, ctx: &Context, m: &mut Model, role: Role, r: Rect, t: f64) {
        self.hits.clear();
        self.serial = m.serial;
        let p = ctx.layer_painter(LayerId::background());
        let rows = m.rows();
        if !m.editing() {
            m.cursor = m.cursor.min(rows.len().saturating_sub(1))
        }
        let time = if m.prefs.reduce { 0. } else { t as f32 };
        let slide = if m.prefs.reduce {
            0.
        } else {
            (1. - ((t - m.picked) / 0.26).clamp(0., 1.) as f32).powi(3) * m.direction
        };
        if role == Role::Hero {
            self.hero(&p, m, r, &rows, time, slide);
        } else {
            self.header(&p, m, r, role);
            if m.route == Route::Home {
                self.carousel(&p, m, r, time, slide);
            } else if m.editing() {
                self.keyboard(&p, m, r);
            } else {
                self.list(&p, m, r, &rows, time, slide);
            }
        }
    }
    fn header(&mut self, p: &Painter, m: &Model, r: Rect, role: Role) {
        let w = r.width();
        let title = if m.route == Route::Home {
            "Menu"
        } else {
            "Back"
        };
        let a = box_at(81., 42., 126., 47.);
        panel(p, a, 23, if m.route == Route::Home { TEAL } else { WHITE });
        if m.route == Route::Home {
            for j in -1..=1 {
                p.line_segment(
                    [
                        pos2(40., 42. + j as f32 * 6.),
                        pos2(58., 42. + j as f32 * 6.),
                    ],
                    Stroke::new(2.7_f32, WHITE),
                );
            }
        } else {
            arrow(p, pos2(48., 42.), -1., INK)
        }
        label(
            p,
            pos2(94., 42.),
            MIDDLE,
            title,
            21.,
            if m.route == Route::Home { WHITE } else { INK },
            70.,
        );
        self.hit(
            a,
            if m.route == Route::Home {
                Action::Go(Route::Settings)
            } else {
                Action::Back
            },
        );
        let title = if m.route == Route::Home && role == Role::Solo {
            "romgi"
        } else {
            m.title()
        };
        label(
            p,
            pos2(w / 2., 41.),
            MIDDLE,
            title,
            if title == "romgi" { 37. } else { 25. },
            INK,
            w - 356.,
        );
        for (i, (ic, action)) in [
            (
                if m.route == Route::Home { 6 } else { 8 },
                if m.route == Route::Home {
                    Action::Toggle
                } else {
                    Action::Home
                },
            ),
            (2, Action::Go(Route::Downloads)),
        ]
        .into_iter()
        .enumerate()
        {
            let rect = box_at(w - 48. - i as f32 * 62., 42., 48., 48.);
            panel(p, rect, 16, WHITE);
            icon(p, self.atlas.id(), ic, rect.shrink(4.), 12);
            if ic == 6 && m.prefs.muted {
                p.line_segment(
                    [
                        rect.left_bottom() + vec2(5., -5.),
                        rect.right_top() + vec2(-5., 5.),
                    ],
                    Stroke::new(4.0_f32, INK),
                );
            }
            self.hit(rect.expand(5.), action);
        }
    }
    fn carousel(&mut self, p: &Painter, m: &Model, r: Rect, time: f32, slide: f32) {
        let (w, h) = (r.width(), r.height());
        let x = w / 2.;
        let y = h * 0.398;
        let step = (w * 0.293).clamp(198., 224.);
        let bob = if m.prefs.reduce {
            0.
        } else {
            (time * 2.7).sin() * 3.
        };
        let atlas = self.atlas.id();
        for j in -3i32..=3 {
            let i = (m.cursor as i32 + j).rem_euclid(8) as usize;
            let d = j as f32 + slide;
            let power = (1. - d.abs()).max(0.);
            let s = 142. + power * 39.;
            let tile = box_at(x + step * d, y + power * bob, s, s);
            if !tile.intersects(r) {
                continue;
            }
            let mut shadow = RectShape::filled(tile.translate(vec2(0., 10.)), 32, dark(58));
            shadow.blur_width = 22.;
            p.add(shadow);
            p.rect_filled(
                tile.translate(vec2(0., 5.)),
                31,
                Color32::from_rgb(187, 218, 224),
            );
            p.rect_filled(tile, 31, WHITE);
            icon(p, atlas, i, tile.shrink(6.), 26);
            p.rect_filled(tile.shrink(6.), 26, wash((12. * (1. - power)) as u8));
            if j == 0 {
                let b = tile.expand(8. + bob.abs() / 2.);
                p.rect_stroke(b, 38, Stroke::new(7.0_f32, ORANGE), StrokeKind::Middle);
                p.rect_stroke(
                    b.expand(5.),
                    42,
                    Stroke::new(2.0_f32, WHITE),
                    StrokeKind::Middle,
                );
                for sign in [-1., 1.] {
                    sparkle(
                        p,
                        b.center().x + sign * 86.,
                        b.center().y + sign * 86.,
                        10. + bob,
                        250,
                    );
                }
            }
            self.hit(
                tile.expand(7.),
                if j == 0 {
                    Action::Go(
                        [
                            Route::Browse,
                            Route::Search,
                            Route::Downloads,
                            Route::Library,
                            Route::Favorite,
                            Route::Source,
                            Route::Music,
                            Route::Settings,
                        ][i],
                    )
                } else {
                    Action::Select(i)
                },
            );
        }
        let name = HOME[m.cursor].0;
        let cap = box_at(
            x,
            y + 144.,
            (name.chars().count() as f32 * 15. + 68.).max(156.),
            46.,
        );
        panel(p, cap, 21, WHITE);
        label(p, cap.center(), MIDDLE, name, 25., INK, cap.width() - 20.);
        self.hit(cap, m.rows()[m.cursor].action);
        for i in 0..8 {
            let c = pos2(x + (i as f32 - 3.5) * 21., y + 189.);
            p.circle_filled(
                c,
                if i == m.cursor { 5.5 } else { 3.6 },
                if i == m.cursor { ORANGE } else { dark(76) },
            );
            self.hit(Rect::from_center_size(c, vec2(21., 30.)), Action::Select(i));
        }
        let width = (w - 60.).min(820.);
        let bar = box_at(x, h - 83., width, 55.);
        panel(p, bar, 27, WHITE);
        lens(p, bar.left_center() + vec2(30., 0.), TEAL);
        label(
            p,
            bar.left_center() + vec2(57., 0.),
            LEFT,
            if m.query.is_empty() {
                "Search games"
            } else {
                &m.query
            },
            21.,
            SOFT,
            width - 130.,
        );
        badge(p, bar.right_center() - vec2(30., 0.), "X");
        self.hit(bar, Action::Go(Route::Search));
        for (i, (s, a)) in [
            ("Favorites", Route::Favorite),
            ("Library", Route::Library),
            ("Catalog", Route::Source),
        ]
        .into_iter()
        .enumerate()
        {
            let q = box_at(x + (i as f32 - 1.) * width / 3., h - 26., width / 3., 45.);
            label(p, q.center(), MIDDLE, s, 18.5, TEAL, q.width() - 12.);
            self.hit(q, Action::Go(a));
            if i < 2 {
                p.line_segment(
                    [
                        q.right_center() - vec2(0., 9.),
                        q.right_center() + vec2(0., 9.),
                    ],
                    Stroke::new(1.5_f32, dark(42)),
                );
            }
        }
    }
    fn hero(&mut self, p: &Painter, m: &Model, r: Rect, rows: &[Row], t: f32, slide: f32) {
        let w = r.width();
        let h = r.height();
        let center = r.center();
        let row = rows.get(m.cursor);
        let mut title = row.map(|i| i.label.as_str()).unwrap_or(m.title());
        let mut subtitle = row
            .map(|i| i.hint.as_str())
            .unwrap_or("Use the on-screen keyboard");
        let mut i = row.map(|i| i.icon).unwrap_or(m.icon());
        let mut art = row.map(|i| i.art.as_str()).unwrap_or_default();
        if m.route == Route::Game {
            title = &m.game.title;
            subtitle = &m.game.platform;
            art = &m.game.art;
            i = 3
        }
        if m.route == Route::Music {
            title = "Tide Pool";
            subtitle = if m.prefs.muted {
                "Music paused"
            } else {
                "Now playing"
            };
            i = 6;
        }
        let screen = self.art.get(p.ctx(), art);
        let tint = m.tint();
        let backdrop = Color32::from_rgb(
            (tint[0] * 74.) as u8,
            (tint[1] * 87.) as u8,
            (tint[2] * 98.) as u8,
        );
        let side = (w * 0.324).min(286.);
        let c = pos2(w * 0.714 + slide * 44., center.y + (t * 1.6).sin() * 7.);
        p.add(Shape::ellipse_filled(
            pos2(w * 0.714, center.y + side * 0.605),
            vec2(side * 0.42, side * 0.041),
            dark(42),
        ));
        for (dx, dy, s) in [
            (-0.56, -0.43, 18.),
            (0.52, 0.44, 11.),
            (0.61, 0.31, 7.),
            (-0.61, -0.31, 8.),
        ] {
            sparkle(
                p,
                c.x + side * dx,
                c.y + side * dy,
                s + (t * 2.5 + dy).sin() * 2.5,
                230,
            );
        }
        floating_tile(
            p,
            c,
            side,
            t,
            screen.unwrap_or((self.atlas.id(), 1.)),
            if screen.is_some() {
                Rect::from_min_max(Pos2::ZERO, pos2(1., 1.))
            } else {
                uv(i)
            },
        );
        let x = w * 0.073 + slide * 26.;
        let col = w * 0.436;
        let font = (col * 1.9 / title.chars().count().max(1) as f32).clamp(32., 75.);
        label(p, pos2(x, center.y - 22.), LEFT, title, font, backdrop, col);
        let g = p.layout(
            subtitle.to_owned(),
            FontId::proportional(24.),
            backdrop,
            col - 12.,
        );
        p.with_clip_rect(Rect::from_min_size(pos2(x, center.y + 32.), vec2(col, 86.)))
            .galley(pos2(x, center.y + 33.), g, backdrop);
        p.rect_filled(Rect::from_min_max(r.min, pos2(w, 66.)), 0, wash(222));
        label(p, pos2(31., 31.), LEFT, "romgi", 35., TEAL, 145.);
        label(p, pos2(w / 2., 33.), MIDDLE, m.title(), 23., INK, w - 410.);
        let audio = if m.prefs.muted { "Muted" } else { "Tide Pool" };
        let bars = pos2(w - 140., 33.);
        for j in 0..4 {
            let h = if m.prefs.muted {
                3.
            } else {
                13. + (t * 4. + j as f32 * 1.7).sin() * 7.
            };
            p.rect_filled(box_at(bars.x + j as f32 * 5., bars.y, 3., h), 2, TEAL);
        }
        label(p, pos2(w - 28., 33.), RIGHT, audio, 19., TEAL, 104.);
        self.hit(box_at(w - 86., 33., 150., 60.), Action::Toggle);
        let b = Rect::from_min_max(pos2(0., h - 56.), r.max);
        p.rect_filled(b, 0, wash(213));
        let status = if m.backend.loading {
            m.backend.status.clone()
        } else if m.backend.available {
            format!(
                "{} games   •   {} systems",
                m.backend.total,
                m.backend.platforms.len()
            )
        } else {
            "Connect a catalog to browse games".into()
        };
        label(p, b.center(), MIDDLE, &status, 20., INK, w - 60.);
        self.hit(b, Action::Go(Route::Source));
    }
    fn list(&mut self, p: &Painter, m: &Model, r: Rect, rows: &[Row], t: f32, slide: f32) {
        let (w, h) = (r.width(), r.height());
        let x = w / 2.;
        let width = (w - 80.).min(892.);
        let has_info = matches!(
            m.route,
            Route::Game | Route::Transfer | Route::Source | Route::Music | Route::Confirm
        );
        let y = if has_info { 185. } else { 125. };
        let count = if has_info { 4 } else { 5 };
        if has_info {
            let job = m.backend.jobs.iter().find(|j| j.id == m.job);
            let detail = match m.route {
                Route::Game => m.game.title.as_str(),
                Route::Transfer | Route::Confirm => {
                    job.map(|j| j.game.title.as_str()).unwrap_or("File details")
                }
                Route::Source => "Romgi v4   •   HTTPS or local database",
                Route::Music => "Tide Pool   •   1:20   •   Stereo",
                _ => "",
            };
            label(p, pos2(x, 111.), MIDDLE, detail, 23., TEAL, width);
        }
        let start = if rows.len() > count {
            m.cursor.saturating_sub(count / 2).min(rows.len() - count)
        } else {
            0
        };
        let offset = if rows.len() < count {
            (count - rows.len()) as f32 * 25.
        } else {
            0.
        };
        for (i, row) in rows.iter().enumerate().skip(start).take(count) {
            let focused = i == m.cursor;
            let y = y + (i - start) as f32 * 80. + offset + slide * 8.;
            let q = box_at(x, y, width - if focused { 0. } else { 14. }, 66.);
            panel(p, q, 19, if focused { WHITE } else { wash(210) });
            if focused {
                focus(p, q, 19)
            }
            let cover = box_at(q.left() + 36., y, 50., 50.);
            if let Some((id, aspect)) = self.art.get(p.ctx(), &row.art) {
                let cover = Rect::from_center_size(
                    cover.center(),
                    cover.size() * vec2(aspect.min(1.), (1. / aspect).min(1.)),
                );
                p.add(
                    RectShape::filled(cover, 11, WHITE)
                        .with_texture(id, Rect::from_min_max(Pos2::ZERO, pos2(1., 1.))),
                );
            } else {
                icon(p, self.atlas.id(), row.icon, cover, 12);
            }
            let left = q.left() + 78.;
            let line = q.width() - 145.;
            let info = !row.hint.is_empty();
            label(
                p,
                pos2(left, y - if info { 11. } else { 0. }),
                LEFT,
                &row.label,
                21.,
                INK,
                line,
            );
            if info {
                label(p, pos2(left, y + 13.), LEFT, &row.hint, 16.5, SOFT, line);
            }
            if matches!(row.action, Action::Volume(5)) {
                let half = q.width() * 0.22;
                let b = box_at(q.right() - half - 36., y, half * 1.6, 10.);
                p.rect_filled(b, 5, dark(25));
                p.rect_filled(
                    Rect::from_min_size(b.min, vec2(b.width() * m.prefs.volume as f32 / 100., 10.)),
                    5,
                    TEAL,
                );
            } else if matches!(row.action, Action::Toggle) && !m.prefs.muted {
                for j in 0..8 {
                    let h = 17. + (t * 4. + j as f32 * 0.9).sin() * 10.;
                    p.rect_filled(box_at(q.right() - 94. + j as f32 * 7., y, 4., h), 2, TEAL);
                }
            } else if let Action::Job(id) = row.action {
                if let Some(job) = m.backend.jobs.iter().find(|j| j.id == id && j.total > 0) {
                    let f = (job.done as f32 / job.total as f32).min(1.);
                    p.rect_filled(
                        Rect::from_min_size(pos2(left, q.bottom() - 6.), vec2(line * f, 3.)),
                        2,
                        TEAL,
                    );
                }
            }
            arrow(
                p,
                q.right_center() - vec2(26., 0.),
                1.,
                if focused { ORANGE } else { dark(110) },
            );
            self.hit(q, row.action);
        }
        if rows.len() > count {
            let track = box_at(
                x + width / 2. + 18.,
                y + 40. * (count - 1) as f32,
                6.,
                count as f32 * 80. - 20.,
            );
            p.rect_filled(track, 3, dark(22));
            let dy = track.height() / rows.len() as f32;
            p.rect_filled(
                Rect::from_min_size(
                    track.min + vec2(0., start as f32 * dy),
                    vec2(6., dy * count as f32),
                ),
                3,
                TEAL,
            );
        }
        let msg = if !m.hint.is_empty() {
            m.hint.clone()
        } else if m.backend.busy && m.route == Route::Browse {
            "Loading…".into()
        } else if m.backend.details_busy && m.route == Route::Game {
            "Finding files…".into()
        } else if m.route == Route::Browse && m.backend.available {
            format!("Page {}   •   L / R to change page", m.offset / PAGE + 1)
        } else if m.route == Route::Source {
            "Only download files you have permission to use.".into()
        } else if m.route == Route::Settings {
            format!("Romgi   •   {}", env!("CARGO_PKG_VERSION"))
        } else if rows.len() > count {
            format!("{}  /  {}", m.cursor + 1, rows.len())
        } else {
            String::new()
        };
        label(p, pos2(x, h - 31.), MIDDLE, &msg, 17., SOFT, width - 185.);
        for (sign, key, value, action) in [
            (-1., "B", "Back", Action::Back),
            (
                1.,
                "A",
                "Select",
                rows.get(m.cursor)
                    .map(|r| r.action)
                    .unwrap_or(Action::Nothing),
            ),
        ] {
            let q = box_at(x + sign * (width / 2. - 45.), h - 31., 106., 45.);
            badge(p, q.center() - vec2(32., 0.), key);
            label(p, q.center() + vec2(13., 0.), MIDDLE, value, 18., INK, 65.);
            self.hit(q, action)
        }
    }
    fn keyboard(&mut self, p: &Painter, m: &Model, r: Rect) {
        let w = (r.width() - 55.).min(910.);
        let x = r.center().x;
        let field = box_at(x, 121., w, 66.);
        panel(p, field, 22, WHITE);
        lens(p, field.left_center() + vec2(32., 0.), TEAL);
        let text = if m.edit.is_empty() {
            if m.route == Route::Search {
                "Enter a title".into()
            } else {
                "Paste an HTTPS URL or database path".into()
            }
        } else {
            m.edit.clone()
        };
        let galley = p.layout_no_wrap(text, FontId::proportional(23.), INK);
        let left = (field.right() - 22. - galley.size().x).min(field.left() + 60.);
        if !m.edit.is_empty() {
            let caret = left + galley.size().x + 3.;
            p.rect_filled(box_at(caret, 120., 2.5, 25.), 1, TEAL);
        }
        p.with_clip_rect(Rect::from_min_max(
            field.min + vec2(50., 0.),
            field.max - vec2(12., 0.),
        ))
        .galley(pos2(left, 120. - galley.size().y / 2.), galley, INK);
        for (i, name) in m.keys.iter().enumerate() {
            let row = i / 10;
            let cols = if row < 4 { 10 } else { m.keys.len() - 40 };
            let cw = w / cols as f32;
            let q = box_at(
                x - w / 2. + (i % 10) as f32 * cw + cw / 2.,
                207. + row as f32 * 65.,
                cw - 10.,
                51.,
            );
            let done = name == "Done";
            panel(p, q, 14, if done { TEAL } else { WHITE });
            if m.cursor == i {
                focus(p, q, 14)
            }
            label(
                p,
                q.center(),
                MIDDLE,
                name,
                if row == 4 { 18. } else { 24. },
                if done { WHITE } else { INK },
                q.width() - 8.,
            );
            self.hit(q.expand(4.), Action::Key(i));
        }
    }
}

// Project the rounded front face and bevel of the active tile. Each outline
// point rotates around the same 3D pivot, so the narrow edge stays attached.
fn floating_tile(
    p: &Painter,
    c: Pos2,
    s: f32,
    t: f32,
    (texture, aspect): (TextureId, f32),
    uv: Rect,
) {
    let fit = vec2(aspect.min(1.), (1. / aspect).min(1.));
    let yaw = -0.26 + 0.14 * (t * 0.96).sin();
    let roll = 0.067 + 0.034 * (t * 0.73).sin();
    let project = |x: f32, y: f32, z: f32| {
        let (x, y) = (x * fit.x, y * fit.y);
        let depth = 1. + (x * yaw.sin() + z * yaw.cos()) * 0.27;
        let u = x * yaw.cos() - z * yaw.sin();
        c + vec2(
            u * roll.cos() - y * roll.sin(),
            u * roll.sin() + y * roll.cos(),
        ) * s
            / depth
    };
    let mut points = vec![];
    for (q, (x, y)) in [(1., 1.), (-1., 1.), (-1., -1.), (1., -1.)]
        .into_iter()
        .enumerate()
    {
        for n in 0..=14 {
            let a = (q as f32 + n as f32 / 14.) * TAU / 4.;
            points.push(vec2(
                x * 0.325 + 0.175 * a.cos(),
                y * 0.325 + 0.175 * a.sin(),
            ));
        }
    }
    for j in (0..=9).rev() {
        let z = j as f32 * 0.013;
        let shade = (255. - j as f32 * 7.) as u8;
        p.add(Shape::convex_polygon(
            points
                .iter()
                .map(|v| project(v.x * 1.06, v.y * 1.06, z))
                .collect(),
            Color32::from_rgb(
                shade,
                (shade as u16 + 18).min(255) as u8,
                (shade as u16 + 23).min(255) as u8,
            ),
            Stroke::NONE,
        ));
    }
    let mut mesh = Mesh::with_texture(texture);
    mesh.vertices.push(Vertex {
        pos: c,
        uv: uv.center(),
        color: WHITE,
    });
    for (i, v) in points.iter().enumerate() {
        mesh.vertices.push(Vertex {
            pos: project(v.x, v.y, 0.),
            uv: uv.center() + *v * uv.size(),
            color: WHITE,
        });
        mesh.add_triangle(0, (i + 1) as u32, ((i + 1) % points.len() + 1) as u32);
    }
    p.add(mesh);
}
