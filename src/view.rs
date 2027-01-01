use crate::model::Key;
use crate::{art::Art, model::*, symbols};
use egui::{
    epaint::{RectShape, Vertex},
    *,
};
use std::f32::consts::TAU;

const INK: Color32 = Color32::from_rgb(73, 57, 42);
const SOFT: Color32 = Color32::from_rgb(104, 92, 72);
const TEAL: Color32 = Color32::from_rgb(16, 123, 150);
const ORANGE: Color32 = Color32::from_rgb(249, 125, 18);
const PRINT: Color32 = Color32::from_rgb(231, 100, 23);
const WHITE: Color32 = Color32::WHITE;
const MIDDLE: Align2 = Align2::CENTER_CENTER;
const LEFT: Align2 = Align2::LEFT_CENTER;
const RIGHT: Align2 = Align2::RIGHT_CENTER;
fn rgb(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}
fn box_at(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_center_size(pos2(x, y), vec2(w, h))
}
fn wash(a: u8) -> Color32 {
    Color32::from_white_alpha(a)
}
fn dark(a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(85, 59, 28, a)
}
fn amber(alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(255, 136, 9, alpha)
}

// Rounded vertical gradient, tessellated only at the two curved ends.
// The straight middle stays two triangles even on a 4K framebuffer.
fn enamel(p: &Painter, r: Rect, rad: f32, top: Color32, bottom: Color32) {
    let radius = rad.min(r.width() * 0.5).min(r.height() * 0.5);
    let steps = if radius == 0. { 0 } else { 10 };
    let mut mesh = Mesh::default();
    let mut row = |inset: f32, y: f32| {
        let color = top.lerp_to_gamma(bottom, (y - r.top()) / r.height());
        let index = mesh.vertices.len() as u32;
        mesh.colored_vertex(pos2(r.left() + inset, y), color);
        mesh.colored_vertex(pos2(r.right() - inset, y), color);
        if index > 0 {
            mesh.add_triangle(index - 2, index - 1, index);
            mesh.add_triangle(index - 1, index + 1, index);
        }
    };
    if steps == 0 {
        row(0., r.top());
        row(0., r.bottom());
    } else {
        for sign in [-1., 1.] {
            for n in 0..=steps {
                let frac = if sign < 0. { steps - n } else { n } as f32 / steps as f32;
                let (s, c) = (frac * TAU * 0.25).sin_cos();
                row(
                    radius * (1. - c),
                    r.center().y + sign * (r.height() * 0.5 - radius + radius * s),
                );
            }
        }
    }
    p.add(Shape::mesh(mesh));
}
fn rim(p: &Painter, r: Rect, rad: u8, width: f32, c: Color32) {
    p.rect_stroke(r, rad, Stroke::new(width, c), StrokeKind::Inside);
}
fn shadow(p: &Painter, r: Rect, rad: u8, dy: f32, blur: f32, color: Color32) {
    let mut shape = RectShape::filled(r.translate(vec2(0., dy)), rad, color);
    shape.blur_width = blur;
    p.add(shape);
}
fn panel(p: &Painter, r: Rect, rad: u8, color: Color32) {
    shadow(p, r, rad, 3., 6., dark(50));
    p.rect_filled(r.translate(vec2(0., 2.)), rad, rgb(184, 167, 136));
    enamel(
        p,
        r,
        rad as f32,
        color,
        color.lerp_to_gamma(rgb(227, 222, 210), 0.47),
    );
    rim(p, r, rad, 1., dark(58));
    rim(p, r.shrink(1.2), rad.saturating_sub(1), 1.2, wash(230));
}
fn focus(p: &Painter, r: Rect, rad: u8) {
    rim(p, r.expand(4.), rad + 4, 3.8, ORANGE);
    rim(p, r.expand(5.), rad + 5, 1.3, wash(220));
}
fn symbol(p: &Painter, index: usize, rect: Rect, ink: Color32) {
    symbols::draw(p, index, rect, ink)
}
fn tab(p: &Painter, r: Rect) {
    shadow(p, r, 20, 3., 8., dark(82));
    enamel(p, r, 20., rgb(255, 171, 47), rgb(235, 90, 11));
    rim(p, r, 20, 1.1, rgb(205, 83, 10));
    rim(p, r.shrink(1.4), 19, 1.2, wash(130));
    enamel(
        &p.with_clip_rect(Rect::from_min_max(
            r.min,
            r.center_top() + vec2(r.width() * 0.5, r.height() * 0.48),
        )),
        r,
        20.,
        wash(85),
        wash(0),
    );
}
fn band(p: &Painter, rect: Rect, top: Color32, bottom: Color32) {
    enamel(p, rect, 0., top, bottom);
    p.hline(
        rect.x_range(),
        rect.top() + 1.,
        Stroke::new(1.5_f32, wash(210)),
    );
    p.hline(
        rect.x_range(),
        rect.bottom() - 0.7,
        Stroke::new(1.0_f32, dark(80)),
    );
}

// The raised key and the orange selector are separate. Moving the row never
// displaces the frame itself, including when wrapping past the last tile.
fn keycap(p: &Painter, r: Rect, index: usize, power: f32) {
    let radius = (r.height() * 0.134) as u8;
    shadow(p, r, radius, 6., 15., dark(87));
    enamel(
        p,
        r.translate(vec2(0., 3.)),
        radius as f32,
        rgb(235, 229, 207),
        rgb(175, 154, 117),
    );
    enamel(p, r, radius as f32, rgb(254, 253, 247), rgb(206, 200, 182));
    rim(p, r, radius, 1., dark(53));
    let face = r.shrink(5.);
    enamel(
        p,
        face,
        (radius - 4) as f32,
        rgb(255, 255, 252),
        rgb(238, 237, 226),
    );
    rim(p, face, radius - 4, 2., wash(230));
    let sz = r.height() * 0.655;
    let art = Rect::from_center_size(r.center(), vec2(sz, sz));
    symbol(p, index, art.translate(vec2(0., 2.1)), wash(240));
    symbol(p, index, art, rgb(232, 122, 66).lerp_to_gamma(PRINT, power));
}
fn embossed(p: &Painter, i: usize, r: Rect, c: Color32) {
    let edge = c.lerp_to_gamma(rgb(170, 71, 7), 0.38);
    symbol(p, i, r.translate(vec2(0., 5.)), wash(235));
    symbol(p, i, r.translate(vec2(0., 2.6)), edge);
    symbol(
        p,
        i,
        r.translate(vec2(0., -1.6)),
        c.lerp_to_gamma(WHITE, 0.53),
    );
    symbol(p, i, r, c);
}
fn shine(p: &Painter, c: Pos2, s: f32) {
    for i in 0..4 {
        let u = Vec2::angled(i as f32 * TAU / 4.);
        let v = u.rot90();
        p.add(Shape::convex_polygon(
            vec![c, c + u * s, c + (u + v) * s * 0.27, c + v * s],
            rgb(255, 200, 76),
            Stroke::NONE,
        ));
    }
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

enum TapTarget {
    Button(Action),
    Row(usize, Action, Option<RowIdentity>),
    Select(usize, Action, Option<RowIdentity>),
    Scrollbar(usize),
}

fn row_matches(m: &Model, index: usize, action: Action, identity: Option<&RowIdentity>) -> bool {
    m.window(index, index, 1)
        .get(index)
        .is_some_and(|row| row.action == action)
        && m.row_identity(action).as_ref() == identity
}

fn scrollbar_index(y_from_top: f32, height: f32, rows: usize) -> usize {
    // The bottom edge is inclusive. A shared boundary selects the later row,
    // matching the former reverse search through the individual row targets.
    ((y_from_top * rows as f32 / height) as usize).min(rows.saturating_sub(1))
}

// Android chooses a panel's role before dispatching that frame's input.
// Both panels share the model, but their previous hit maps are independent.
#[derive(Clone, Copy, PartialEq, Eq)]
struct PanelLayout {
    dual: bool,
    linked: bool,
    swap: bool,
    recovery_id: u64,
}
impl PanelLayout {
    fn current(m: &Model) -> Self {
        Self {
            dual: m.prefs.dual,
            linked: m.linked,
            swap: m.prefs.swap,
            recovery_id: m.recovery_id,
        }
    }
}

pub struct View {
    art: Art,
    hits: Vec<(Rect, TapTarget)>,
    focused_row: Option<(usize, Action, Option<RowIdentity>)>,
    first_row: usize,
    serial: u64,
    layout_changed_at: Option<f64>,
    panel_changed_at: Option<f64>,
    resized_controls: bool,
    hit_layout: Option<PanelLayout>,
    drawing_layout: Option<PanelLayout>,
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
        Self {
            art: Art::new(),
            hits: vec![],
            focused_row: None,
            first_row: 0,
            serial: 0,
            layout_changed_at: None,
            panel_changed_at: None,
            resized_controls: false,
            hit_layout: None,
            drawing_layout: None,
        }
    }
    pub fn input(&mut self, m: &mut Model, keys: &[Key], ppp: f32, t: f64) {
        m.ticks = t;
        // A down event can arrive after layout starts but before the new
        // frame swaps. A different choice may then occupy the same pixels.
        // Rearm only after the resized review has been shown.
        if std::mem::take(&mut self.resized_controls)
            && self.serial == m.serial
            && m.route.is_confirmation()
        {
            m.reset_panel_review();
        }
        let layout = PanelLayout::current(m);
        self.drawing_layout = Some(layout);
        let stale_layout = self.hit_layout.is_some_and(|last| last != layout);
        if stale_layout {
            self.panel_changed_at = Some(t);
        }
        if self.hit_layout != Some(layout) {
            self.retire_hits(t);
        }
        // A stick click can arrive alongside a tap or A/Start on an
        // already armed review. Handle only the first shortcut in the batch.
        if let Some(action) = keys.iter().copied().find_map(Key::recovery_action) {
            m.act(action);
            return;
        }
        // A hero, faded-out frame or stale page has no eligible row hits.
        if self.serial == m.serial
            && (m.route.is_confirmation()
                || matches!(
                    m.route,
                    Route::ReviewCatalog | Route::Updates | Route::Transfer
                ))
        {
            m.mark_visible_actions(self.hits.iter().filter_map(|(_, target)| match target {
                TapTarget::Row(_, action, identity) | TapTarget::Select(_, action, identity) => {
                    Some((*action, identity.as_ref()))
                }
                _ => None,
            }));
        }
        if self.serial == m.serial
            && m.route == Route::Game
            && self
                .hits
                .iter()
                .any(|(_, target)| matches!(target, TapTarget::Row(..)))
        {
            m.mark_visible_links(self.hits.iter().filter_map(|(rect, target)| {
                let TapTarget::Row(i, Action::Link(index), Some(RowIdentity::Link(link))) = target
                else {
                    return None;
                };
                let focused = self
                    .focused_row
                    .as_ref()
                    .is_some_and(|(cursor, ..)| cursor == i);
                Some((*index, link, rect.center().y, focused))
            }));
        }
        for &k in keys {
            let (k, down_ns, tap_start) = match k {
                Key::TimedTap((x0, y0), (x, y), ns) => {
                    (Key::Tap(x, y), Some(ns), Some(pos2(x0 / ppp, y0 / ppp)))
                }
                Key::TimedOk(ns) => (Key::Ok, Some(ns), None),
                Key::TimedSubmit(ns) => (Key::Submit, Some(ns), None),
                Key::TimedNext(ns) => (Key::Next, Some(ns), None),
                _ => (k, None, None),
            };
            // Both panels share the route. A second press can reach a new
            // page in the same batch, or after the old hit map was replaced.
            // R1 only activates a control in an editor.
            if matches!(k, Key::Tap(..) | Key::Ok | Key::Submit) || (k == Key::Next && m.editing())
            {
                if stale_layout || PanelLayout::current(m) != layout {
                    continue;
                }
                // A resize alone retires only taps and editor activations.
                let since = if matches!(k, Key::Tap(..)) || m.editing() {
                    self.layout_changed_at
                } else {
                    self.panel_changed_at
                };
                if let Some(down) = down_ns.and_then(|ns| m.press_time(ns)) {
                    if down < m.route_changed_at || since.is_some_and(|time| down < time) {
                        continue;
                    }
                }
            }
            // The controller can act on the focus rendered on either panel.
            // Reject both an action change (e.g. Pause becoming Export) and
            // a new identity at the same index until redrawn. Moving focus
            // intentionally (including D-pad + A in a batch) still works.
            if matches!(k, Key::Ok | Key::Submit)
                && self.serial == m.serial
                && self.focused_row.as_ref().is_some_and(|(i, a, identity)| {
                    *i == m.cursor && !row_matches(m, *i, *a, identity.as_ref())
                })
            {
                continue;
            }
            if let Key::Tap(x, y) = k {
                if self.serial == m.serial {
                    let point = pos2(x / ppp, y / ppp);
                    if let Some((rect, target)) =
                        self.hits.iter().rev().find(|(r, _)| r.contains(point))
                    {
                        match target {
                            TapTarget::Button(a) => m.act(*a),
                            // Select follows focus. A different panel may have
                            // moved it after this footer was drawn. Direct row
                            // taps still target the row under the finger.
                            TapTarget::Select(i, a, _)
                                if *i != m.cursor || !m.focus_ready(*a, down_ns) =>
                            {
                                continue
                            }
                            TapTarget::Row(i, a, identity) | TapTarget::Select(i, a, identity) => {
                                // A short tap can cross from Cached only to
                                // Fetch, or from Save to Copy. Both endpoints
                                // must belong to the same row or Select button.
                                if (m.route.is_confirmation()
                                    || a.file_destination()
                                    || matches!(a, Action::Link(_)))
                                    && tap_start.is_some_and(|start| !rect.contains(start))
                                {
                                    continue;
                                }
                                // A new snapshot can replace an item at the same
                                // index, without changing its positional action.
                                if !row_matches(m, *i, *a, identity.as_ref())
                                    || !m.accepts_press(*a, down_ns)
                                {
                                    continue;
                                }
                                m.set_row_focus(*i);
                                m.direction = 0.;
                                m.act(*a);
                            }
                            TapTarget::Scrollbar(rows) => m.act(Action::Focus(scrollbar_index(
                                point.y - rect.top(),
                                rect.height(),
                                *rows,
                            ))),
                        }
                    }
                }
            } else {
                m.input_at(k, down_ns)
            }
        }
    }
    fn hit(&mut self, r: Rect, a: Action) {
        self.hits.push((r, TapTarget::Button(a)))
    }
    fn retire_hits(&mut self, t: f64) {
        self.hits.clear();
        // A role change can put a different control under a held finger
        // even when the surface size stays the same.
        if self.hit_layout.is_some() {
            self.layout_changed_at = Some(t);
        }
    }
    pub fn clear_resized_hits(&mut self, old: [u32; 2], new: [u32; 2], t: f64) {
        if old != new {
            self.resized_controls |= self
                .hits
                .iter()
                .any(|(_, target)| matches!(target, TapTarget::Row(..)));
            self.retire_hits(t);
        }
    }
    pub fn move_targets(&mut self, offset: f32, opacity: f32) {
        if opacity < 0.3 {
            self.hits.clear();
        } else {
            for (r, _) in &mut self.hits {
                *r = r.translate(vec2(offset, 0.));
            }
        }
    }
    // Capture after transition clipping. A preview, faded frame or old
    // layout must never authorize the new controls.
    pub(crate) fn cloud_focus(&self, m: &Model) -> Option<CloudFocus> {
        let focus = m.cloud_focus()?;
        (self.serial == m.serial
            && self.hit_layout == Some(PanelLayout::current(m))
            && self.hits.iter().any(|(_, target)| {
                matches!(target, TapTarget::Select(i, action, _) if *i == m.cursor && (action.confirms_choice() || action.file_destination()))
            }))
        .then_some(focus)
    }

    pub fn draw(&mut self, ctx: &Context, m: &mut Model, role: Role, r: Rect, t: f64) {
        // Retire stale cover requests even on screens without cover art.
        self.art.begin_pass(ctx);
        self.hits.clear();
        self.hit_layout = Some(
            self.drawing_layout
                .take()
                .unwrap_or_else(|| PanelLayout::current(m)),
        );
        if self.serial != m.serial {
            self.first_row = 0;
        }
        self.serial = m.serial;
        let p = ctx.layer_painter(LayerId::background());
        let rows = m.window(
            self.first_row,
            m.cursor,
            if role == Role::Hero {
                1
            } else if m.route == Route::Game {
                4
            } else {
                5
            },
        );
        if !m.editing() {
            m.cursor = m.cursor.min(rows.total.saturating_sub(1))
        }
        self.focused_row = rows
            .get(m.cursor)
            .map(|row| (m.cursor, row.action, m.row_identity(row.action)));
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
                self.carousel(&p, m, &rows.items, r, time, slide);
            } else if m.editing() {
                self.keyboard(&p, m, r);
            } else {
                self.list(&p, m, r, &rows, time, slide);
            }
        }
    }
    fn header(&mut self, p: &Painter, m: &Model, r: Rect, role: Role) {
        let w = r.width();
        let home = m.route == Route::Home;
        if !home {
            band(
                p,
                Rect::from_min_max(r.min, pos2(w, 69.)),
                rgb(255, 253, 242),
                rgb(241, 225, 182),
            );
        }
        let menu = Rect::from_min_max(pos2(-23., -21.), pos2(162., 60.));
        tab(p, menu);
        if home {
            symbol(p, 7, box_at(35., 29., 39., 39.), WHITE);
        } else {
            arrow(p, pos2(37., 30.), -1., WHITE);
        }
        label(
            p,
            pos2(98., 29.),
            MIDDLE,
            if home { "Menu" } else { "Back" },
            24.,
            WHITE,
            94.,
        );
        self.hit(
            menu.expand(6.),
            if home {
                Action::Go(Route::Settings)
            } else {
                Action::Back
            },
        );
        if !home {
            label(p, pos2(w * 0.5, 33.), MIDDLE, m.title(), 25., INK, w - 350.);
        } else if let Some(notice) = m.update_notice() {
            let update = box_at(w * 0.5, 31., (w - 358.).min(303.), 45.);
            panel(p, update, 14, WHITE);
            symbol(p, 2, box_at(update.left() + 26., 31., 26., 26.), TEAL);
            label(
                p,
                update.center() + vec2(17., 0.),
                MIDDLE,
                notice,
                19.,
                TEAL,
                update.width() - 63.,
            );
            self.hit(update, Action::Go(Route::Updates));
        } else if role == Role::Solo {
            label(
                p,
                pos2(w * 0.5, 36.),
                MIDDLE,
                "Romgi3Ds",
                32.,
                INK,
                w - 358.,
            );
        }
        let tray = box_at(w - 78., 31., 126., 47.);
        panel(p, tray, 14, WHITE);
        p.vline(
            tray.center().x,
            tray.y_range().shrink(5.),
            Stroke::new(1.2_f32, dark(57)),
        );
        for (i, (ic, action)) in [
            (
                if home { 6 } else { 8 },
                if home { Action::Toggle } else { Action::Home },
            ),
            (2, Action::Go(Route::Downloads)),
        ]
        .into_iter()
        .enumerate()
        {
            let q = box_at(w - 46.5 - i as f32 * 63., 31., 31., 31.);
            symbol(
                p,
                ic,
                q,
                if ic == 6 && m.prefs.muted {
                    SOFT
                } else {
                    PRINT
                },
            );
            if ic == 6 && m.prefs.muted {
                p.line_segment([q.left_bottom(), q.right_top()], Stroke::new(3.0_f32, INK));
            }
            self.hit(q.expand2(vec2(15., 14.)), action);
        }
    }
    fn carousel(&mut self, p: &Painter, m: &Model, rows: &[Row], r: Rect, time: f32, slide: f32) {
        let (w, h) = (r.width(), r.height());
        let x = w * 0.5;
        let y = h * 0.376;
        let step = (w * 0.39).min(333.);
        let width = (w * 0.342).min(h * 0.468);
        let height = width * 0.742;
        let pulse = if m.prefs.reduce {
            0.
        } else {
            (time * 3.1).sin()
        };
        let frame = box_at(x, y, width + 26., height + 26.);
        shadow(
            p,
            frame.expand(6. + pulse * 1.5),
            36,
            2.,
            19.,
            amber((130. + pulse * 30.) as u8),
        );
        shadow(p, frame, 30, 4., 7., dark(100));
        enamel(p, frame, 30., rgb(255, 180, 18), rgb(249, 106, 0));
        rim(p, frame, 30, 2., rgb(255, 142, 8));
        rim(p, frame.shrink(2.), 28, 1.5, wash(125));
        let inner = frame.shrink(9.);
        enamel(p, inner, 23., rgb(255, 215, 119), rgb(255, 188, 60));
        rim(p, inner, 23, 4., rgb(230, 99, 5));
        for j in -5i32..=5 {
            let i = (m.cursor as i32 + j).rem_euclid(HOME.len() as i32) as usize;
            let d = j as f32 + slide;
            let power = (1. - d.abs()).max(0.);
            let scale = 0.86 + power * 0.14;
            let tile = box_at(x + step * d, y, width * scale, height * scale);
            if !tile.intersects(r) {
                continue;
            }
            keycap(p, tile, i, power);
            if power < 1. {
                let f = (1. - power).min(1.);
                let center = pos2(tile.center().x, h * 0.636);
                let name = HOME[i].0;
                label(
                    p,
                    center,
                    MIDDLE,
                    name,
                    24.,
                    dark((f * 148.) as u8),
                    step - 33.,
                );
            }
            self.hit(
                tile.expand(10.),
                if j == 0 {
                    rows[i].action
                } else {
                    Action::Select(i)
                },
            );
        }
        let cap_y = h * 0.636;
        let caption = if m.cursor == 7 {
            "Settings / Other"
        } else {
            HOME[m.cursor].0
        };
        let cap = box_at(
            x,
            cap_y,
            (caption.chars().count() as f32 * 14.4 + 54.).max(156.),
            48.,
        );
        let tip = frame.bottom() + 1.;
        p.add(Shape::convex_polygon(
            vec![
                pos2(x - 12., tip - 2.),
                pos2(x + 12., tip - 2.),
                pos2(x, tip + 10. + pulse),
            ],
            rgb(249, 111, 3),
            Stroke::NONE,
        ));
        panel(p, cap, 13, WHITE);
        label(
            p,
            cap.center(),
            MIDDLE,
            caption,
            25.,
            INK,
            cap.width() - 17.,
        );
        self.hit(cap, rows[m.cursor].action);
        let nav_y = (cap.bottom() + h - 137.) * 0.5;
        if nav_y - cap.bottom() > 12. {
            for i in 0..HOME.len() {
                let c = pos2(x + (i as f32 - 3.5) * 25., nav_y);
                let hit = Rect::from_center_size(c, vec2(25., (nav_y - cap.bottom()) * 1.9));
                if i == m.cursor {
                    p.rect_filled(box_at(c.x, c.y, 15., 7.), 4, ORANGE);
                } else {
                    p.circle_filled(c + vec2(0., 1.), 3.8, wash(200));
                    p.circle_filled(c, 3.8, dark(87));
                }
                self.hit(hit, Action::Select(i));
            }
        }
        let width = (w - 60.).min(854.);
        let bar = box_at(x, h - 104., width, 54.);
        let button = Rect::from_min_max(pos2(bar.right() - 155., bar.top()), bar.max);
        let entry = Rect::from_min_max(bar.min, pos2(button.left() - 7., bar.bottom()));
        p.rect_filled(entry.translate(vec2(0., 2.)), 9, wash(214));
        enamel(p, entry, 9., rgb(173, 146, 101), rgb(220, 201, 156));
        enamel(p, entry.shrink(2.5), 7., rgb(238, 235, 224), WHITE);
        p.hline(
            entry.x_range().shrink(6.),
            entry.top() + 4.,
            Stroke::new(2.0_f32, dark(36)),
        );
        label(
            p,
            entry.left_center() + vec2(18., 0.),
            LEFT,
            if m.query.is_empty() {
                "Enter a title"
            } else {
                &m.query
            },
            21.,
            SOFT,
            entry.width() - 34.,
        );
        panel(p, button, 13, WHITE);
        lens(p, button.left_center() + vec2(23., 0.), PRINT);
        label(
            p,
            button.center() - vec2(2., 0.),
            MIDDLE,
            "Search",
            21.,
            INK,
            80.,
        );
        badge(p, button.right_center() - vec2(22., 0.), "X");
        self.hit(bar.expand(4.), Action::Go(Route::Search));
        let base = Rect::from_min_max(pos2(0., h - 62.), r.max);
        enamel(p, base, 0., rgb(115, 111, 102), rgb(54, 52, 48));
        p.hline(
            base.x_range(),
            base.top(),
            Stroke::new(3.0_f32, rgb(243, 145, 38)),
        );
        p.hline(
            base.x_range(),
            base.top() + 2.3,
            Stroke::new(1.5_f32, wash(170)),
        );
        let gap = (w * 0.313).min(260.);
        for (i, (s, a, id)) in [
            ("Favorites", Route::Favorite, 4),
            ("Library", Route::Library, 3),
            ("Catalog", Route::Source, 5),
        ]
        .into_iter()
        .enumerate()
        {
            let q = box_at(x + (i as f32 - 1.) * gap, h - 30., gap - 13., 41.);
            enamel(
                p,
                q.translate(vec2(0., 2.)),
                20.,
                rgb(102, 96, 79),
                rgb(37, 34, 32),
            );
            enamel(p, q, 20., rgb(255, 255, 249), rgb(216, 212, 190));
            rim(p, q, 20, 1., wash(180));
            let sz = 21.;
            let text = p.layout_no_wrap(s.to_owned(), FontId::proportional(sz), INK);
            let start = q.center().x - (text.size().x + 33.) * 0.5;
            symbol(p, id, box_at(start + 12., q.center().y, 24., 24.), INK);
            p.galley(
                pos2(start + 33., q.center().y - text.size().y * 0.5),
                text,
                INK,
            );
            self.hit(q.expand2(vec2(4., 8.)), Action::Go(a));
        }
    }
    fn cover(
        &mut self,
        m: &Model,
        index: usize,
        action: Action,
        url: &str,
    ) -> Option<(TextureId, f32)> {
        let loaded = self.art.get(url);
        if loaded.is_some() || url.is_empty() || !self.art.failed(url) {
            return loaded;
        }
        let original = m.original_cover(index, action)?;
        if original == url {
            return None;
        }
        self.art.get(original)
    }

    fn hero(&mut self, p: &Painter, m: &Model, r: Rect, rows: &RowWindow, t: f32, slide: f32) {
        let w = r.width();
        let h = r.height();
        let row = rows.get(m.cursor);
        let mut title = row.map(|i| i.label.as_str()).unwrap_or(m.title());
        let mut subtitle = row
            .map(|i| i.hint.as_str())
            .unwrap_or("Use the on-screen keyboard");
        let mut i = row.map(|i| i.icon).unwrap_or(m.icon());
        let mut art = row.map(|i| i.art.as_str()).unwrap_or_default();
        let game_hint;
        if m.route == Route::Game {
            title = &m.game.title;
            subtitle = &m.game.platform;
            if let Some(data) = m.metadata(&m.game) {
                title = &data.name;
                if let Some(year) = data.year {
                    game_hint = format!("{}   •   {year}", m.game.platform);
                    subtitle = &game_hint;
                }
            }
            art = m.cover(&m.game);
            i = 20;
        }
        if m.private_input() {
            subtitle = if !m.hint.is_empty() {
                &m.hint
            } else if m.route == Route::GridKey {
                "Paste your SteamGridDB API key"
            } else {
                "Paste the API key from your TorBox settings"
            };
            i = 26;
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
        subtitle = m.cancel_notice().unwrap_or(subtitle);
        let screen = self.cover(m, m.cursor, row.map_or(Action::Nothing, |r| r.action), art);
        let tools = m.route == Route::Home && m.cursor == 7;
        let slide = slide.clamp(-1., 1.);
        let x = w * 0.066 + slide * 12.;
        let col = w * 0.48;
        let center = r.center();
        let float = (t * 1.52).sin();
        let drift = (t * 0.79).sin();
        let hero_size = (w * 0.34).min(h * 0.585);
        let stage = p.with_clip_rect(Rect::from_min_max(pos2(0., 60.), pos2(w, h - 52.)));
        // A separate composition for Settings / Other, like a shop banner.
        // Each spanner floats on its own phase and the counter remains open.
        if tools {
            let size = hero_size * 1.045;
            let bag = box_at(w * 0.81 + slide * 33., h * 0.576 + float * 5., size, size);
            let front = box_at(
                w * 0.535 + drift * 9.,
                h * 0.641 + (t * 1.9).cos() * 8.,
                size * 0.69,
                size * 0.69,
            );
            let far = box_at(
                w * 0.128 + drift * 11.,
                h * 0.40 + (t * 1.12).sin() * 13.,
                size * 0.56,
                size * 0.56,
            );
            embossed(&stage, 10, bag, rgb(255, 182, 68));
            embossed(&stage, 9, front, rgb(255, 184, 68));
            symbol(&stage, 12, far, rgb(255, 220, 157));
        } else {
            let c = pos2(w * 0.758 + slide * 36., center.y + float * 6.);
            let side = hero_size * (0.94 - slide.abs().min(1.) * 0.08);
            if let Some(texture) = screen {
                stage.add(Shape::ellipse_filled(
                    pos2(w * 0.76, center.y + side * 0.602),
                    vec2(side * 0.41, side * 0.033),
                    dark(36),
                ));
                floating_tile(
                    &stage,
                    c,
                    side,
                    t,
                    texture,
                    Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                );
            } else {
                let decoration = match i {
                    0 => 11,
                    1 => 4,
                    2 => 0,
                    3 => 11,
                    4 => 0,
                    5 => 2,
                    6 => 6,
                    7 => 9,
                    _ => 0,
                };
                let paper = rgb(255, 218, 156);
                if m.route == Route::Home {
                    let a = hero_size * 0.23;
                    symbol(
                        &stage,
                        decoration,
                        box_at(w * 0.534 + drift * 9., h * 0.256 + float * 5., a, a),
                        paper,
                    );
                    let a = a * 0.80;
                    symbol(
                        &stage,
                        if i == 6 { 6 } else { 4 },
                        box_at(w * 0.94 - drift * 4., h * 0.678 - float * 10., a, a),
                        paper,
                    );
                }
                let art = Rect::from_center_size(c, Vec2::splat(side));
                embossed(&stage, i, art, rgb(255, 165, 48));
                for (j, (u, v)) in [(-0.49, 0.22), (0.46, -0.39), (-0.55, 0.32)]
                    .into_iter()
                    .enumerate()
                {
                    let size = if j == 2 { 7. } else { 13. };
                    let pt = c + vec2(u * side, v * side);
                    shine(&stage, pt, size + (t * 2.7 + j as f32 * 1.8).sin() * 3.);
                }
            }
            let font = (col * 1.9 / title.chars().count().max(1) as f32).clamp(34., 82.);
            let title_color = if m.route == Route::Home {
                rgb(203, 85, 12)
            } else {
                INK
            };
            label(
                &stage,
                pos2(x, center.y - 22.),
                LEFT,
                title,
                font,
                WHITE,
                col,
            );
            label(
                &stage,
                pos2(x, center.y - 25.),
                LEFT,
                title,
                font,
                title_color,
                col,
            );
            let recovery = row
                .filter(|r| r.action == Action::Reconnect)
                .and_then(|_| subtitle.rsplit_once('\n'));
            let mut job = text::LayoutJob::simple_singleline(
                recovery.map_or(subtitle, |(status, _)| status).to_owned(),
                FontId::proportional(24.),
                SOFT,
            );
            job.wrap.max_width = col;
            job.wrap.max_rows = 3;
            job.wrap.break_anywhere = false;
            let g = stage.layout_job(job);
            let start = pos2(x + 2., center.y + 33.);
            if let Some((_, hint)) = recovery {
                label(
                    &stage,
                    start + vec2(0., g.size().y + 17.),
                    LEFT,
                    hint,
                    18.,
                    TEAL,
                    col,
                );
            }
            stage.galley(start, g, SOFT);
        }
        // Thin rails reserve the centre for the artwork, even when swapped.
        let rail = Rect::from_min_max(r.min, pos2(w, 60.));
        band(p, rail, rgb(255, 255, 255), rgb(235, 232, 218));
        symbol(p, 0, box_at(35., 29., 35., 35.), PRINT);
        label(p, pos2(61., 29.), LEFT, "Romgi3Ds", 26., PRINT, 134.);
        p.vline(203., 14.0..=45.0, Stroke::new(1.3_f32, dark(79)));
        label(p, pos2(221., 30.), LEFT, m.title(), 22.5, INK, w - 420.);
        let audio = if m.prefs.muted { "Muted" } else { "Tide Pool" };
        let bars = pos2(w - 145., 30.);
        for j in 0..4 {
            let height = if m.prefs.muted {
                4.
            } else {
                14. + (t * 4. + j as f32 * 1.7).sin() * 8.
            };
            p.rect_filled(
                box_at(bars.x + j as f32 * 5.8, bars.y, 3.8, height),
                2,
                TEAL,
            );
        }
        label(p, pos2(w - 25., 30.), RIGHT, audio, 20., TEAL, 99.);
        self.hit(box_at(w - 87., 30., 170., 60.), Action::Toggle);
        let b = Rect::from_min_max(pos2(0., h - 52.), r.max);
        band(p, b, rgb(255, 254, 242), rgb(233, 226, 205));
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
        // A system dashboard can cover the controls while EGL still swaps.
        // Keep recovery available without relying on the hidden Settings row.
        let swap = Rect::from_min_max(b.min, pos2(185., h));
        let reconnect = Rect::from_min_max(pos2(w - 160., b.top()), b.max);
        let solo = reconnect.translate(vec2(-160., 0.));
        let catalog = Rect::from_min_max(swap.right_top(), solo.left_bottom());
        symbol(p, 14, box_at(28., h - 26., 28., 28.), TEAL);
        label(p, pos2(50., h - 26.), LEFT, "Swap screens", 18., TEAL, 127.);
        p.vline(
            swap.right(),
            h - 41.0..=h - 11.0,
            Stroke::new(1.3_f32, dark(79)),
        );
        self.hit(swap, Action::Swap);
        let title = if catalog.width() < 370. {
            "Catalog"
        } else {
            &status
        };
        let max = catalog.width() - 90.;
        label(p, catalog.center(), MIDDLE, title, 21., INK, max);
        arrow(p, catalog.right_center() - vec2(23., 0.), 1., PRINT);
        self.hit(catalog, Action::Go(Route::Source));
        for x in [solo.left(), reconnect.left()] {
            p.vline(x, h - 41.0..=h - 11.0, Stroke::new(1.3_f32, dark(79)));
        }
        rim(p, box_at(w - 293., h - 26., 24., 17.), 4, 2., TEAL);
        let text = pos2(w - 271., h - 26.);
        label(p, text, LEFT, "One screen", 18., TEAL, 106.);
        self.hit(solo, Action::OneScreen);
        symbol(p, 13, box_at(w - 133., h - 26., 28., 28.), TEAL);
        label(
            p,
            pos2(w - 110., h - 26.),
            LEFT,
            "Reconnect",
            18.,
            TEAL,
            103.,
        );
        self.hit(reconnect, Action::Reconnect);
    }
    fn list(&mut self, p: &Painter, m: &Model, r: Rect, rows: &RowWindow, t: f32, slide: f32) {
        let (w, h) = (r.width(), r.height());
        let switch_files = m.switch_file_screen();
        let hide_inactive = switch_files
            || matches!(
                m.route,
                Route::Settings | Route::Transfer | Route::ReviewCatalog
            );
        let x = w / 2.;
        let width = (w - 80.).min(892.);
        let has_info = matches!(
            m.route,
            Route::Game
                | Route::Updates
                | Route::GridSettings
                | Route::GridDisconnect
                | Route::TorBox
                | Route::TorBoxFiles
                | Route::TorBoxReview
                | Route::TorBoxDisconnect
                | Route::Transfer
                | Route::Source
                | Route::Music
                | Route::Confirm
                | Route::CatalogOptions
                | Route::RemoveCatalog
                | Route::ReviewCatalog
                | Route::LocalGuide
        );
        let y = if has_info { 185. } else { 125. };
        let count: usize = if has_info { 4 } else { 5 };
        if has_info {
            let heading = m.catalog_heading();
            let detail = match m.route {
                Route::Game => m
                    .metadata(&m.game)
                    .map_or(m.game.title.as_str(), |data| data.name.as_str()),
                Route::GridSettings | Route::GridDisconnect => m.grid_status(),
                Route::Updates => m.update_status(),
                Route::TorBox
                | Route::TorBoxFiles
                | Route::TorBoxReview
                | Route::TorBoxDisconnect => m.torbox_heading(),
                Route::Transfer | Route::Confirm => m
                    .backend
                    .jobs
                    .iter()
                    .find(|j| j.id == m.job)
                    .map(|j| j.game.title.as_str())
                    .unwrap_or("File details"),
                Route::Source
                | Route::CatalogOptions
                | Route::RemoveCatalog
                | Route::ReviewCatalog
                | Route::LocalGuide => &heading,
                Route::Music => "Tide Pool   •   1:20   •   Stereo",
                _ => "",
            };
            label(p, pos2(x, 111.), MIDDLE, detail, 23., TEAL, width);
        }
        // Preserve the touched row's position when toggling a setting.
        // Scroll on crossing the edge or tapping the rail.
        let start = self
            .first_row
            .min(m.cursor)
            .max((m.cursor + 1).saturating_sub(count))
            .min(rows.total.saturating_sub(count));
        self.first_row = start;
        let offset = if rows.total < count {
            (count - rows.total) as f32 * 25.
        } else {
            0.
        };
        // A quick focus reversal can shift rows by 16 points across
        // a 14-point gap. Keep download and confirmation rows stationary.
        let fixed = m.route.is_confirmation()
            || m.route == Route::Transfer
            || (m.route == Route::Game && !m.backend.links.is_empty());
        let shift = if fixed { 0. } else { slide * 8. };
        for (i, row) in rows
            .items
            .iter()
            .enumerate()
            .skip(start.saturating_sub(rows.start))
            .take(count)
        {
            let i = rows.start + i;
            let focused = i == m.cursor;
            let y = y + (i - start) as f32 * 80. + offset + shift;
            let q = box_at(x, y, width - if focused || fixed { 0. } else { 14. }, 66.);
            panel(p, q, 13, if focused { WHITE } else { rgb(255, 253, 244) });
            if focused {
                focus(p, q, 13)
            }
            let cover = box_at(q.left() + 36., y, 50., 50.);
            if let Some((id, aspect)) = self.cover(m, i, row.action, &row.art) {
                let cover = Rect::from_center_size(
                    cover.center(),
                    cover.size() * vec2(aspect.min(1.), (1. / aspect).min(1.)),
                );
                p.add(
                    RectShape::filled(cover, 11, WHITE)
                        .with_texture(id, Rect::from_min_max(Pos2::ZERO, pos2(1., 1.))),
                );
            } else {
                symbol(
                    p,
                    row.icon,
                    cover.shrink(5.),
                    if focused { PRINT } else { rgb(182, 109, 45) },
                );
            }
            let left = q.left() + 78.;
            let line = q.width() - 145.;
            let info = !row.hint.is_empty();
            let recovery = (row.action == Action::Reconnect)
                .then(|| row.hint.rsplit_once('\n'))
                .flatten();
            label(
                p,
                pos2(
                    left,
                    y - if recovery.is_some() {
                        17.
                    } else if info {
                        11.
                    } else {
                        0.
                    },
                ),
                LEFT,
                &row.label,
                21.,
                INK,
                line,
            );
            if let Some((status, hint)) = recovery {
                label(p, pos2(left, y + 3.), LEFT, status, 16.5, SOFT, line);
                label(p, pos2(left, y + 19.), LEFT, hint, 15., TEAL, line);
            } else if info {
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
                if let Some(job) = m.visible_job(i).filter(|j| j.id == id && j.total > 0) {
                    let f = (job.done as f32 / job.total as f32).min(1.);
                    p.rect_filled(
                        Rect::from_min_size(pos2(left, q.bottom() - 6.), vec2(line * f, 3.)),
                        2,
                        TEAL,
                    );
                }
            }
            if row.action != Action::Nothing || !(hide_inactive || m.route == Route::Updates) {
                arrow(
                    p,
                    q.right_center() - vec2(26., 0.),
                    1.,
                    if focused { ORANGE } else { dark(110) },
                );
            }
            self.hits
                .push((q, TapTarget::Row(i, row.action, m.row_identity(row.action))));
        }
        if rows.total > count {
            let track = box_at(
                x + width / 2. + 18.,
                y + 40. * (count - 1) as f32,
                6.,
                count as f32 * 80. - 20.,
            );
            p.rect_filled(track, 3, dark(22));
            let dy = track.height() / rows.total as f32;
            self.hits.push((
                track.expand2(vec2(15., 0.)),
                TapTarget::Scrollbar(rows.total),
            ));
            p.rect_filled(
                Rect::from_min_size(
                    track.min + vec2(0., start as f32 * dy),
                    vec2(6., dy * count as f32),
                ),
                3,
                TEAL,
            );
        }
        let selected = rows.get(m.cursor).map(|row| row.action);
        let msg = if let Some(notice) = m.cancel_notice() {
            notice.into()
        } else if !m.hint.is_empty() {
            m.hint.clone()
        } else if selected == Some(Action::ChooseFolder) {
            if m.route == Route::Transfer {
                "Then choose Copy to ROMs folder here.".into()
            } else {
                "Copy older games from file details.".into()
            }
        } else if selected == Some(Action::DisconnectFolder) {
            "Disconnect before changing folders.".into()
        } else if matches!(selected, Some(Action::CopyToFolder(_))) {
            "Copy this game into its system subfolder.".into()
        } else if !m.backend.queue_loaded && matches!(m.route, Route::Library | Route::Downloads) {
            if m.backend.queue_error {
                "Queue unavailable. Check storage and restart.".into()
            } else {
                "Loading downloads…".into()
            }
        } else if m.backend.busy && m.route == Route::Browse {
            "Loading…".into()
        } else if m.backend.details_busy && m.route == Route::Game {
            "Finding files…".into()
        } else if m.route == Route::Browse && m.backend.available {
            format!("Page {}   •   L / R to change page", m.offset / PAGE + 1)
        } else if m.route == Route::Source {
            if m.backend.loading {
                "You can keep browsing the menu.".into()
            } else {
                "Use a catalog you trust.".into()
            }
        } else if m.route == Route::CatalogSources && switch_files {
            "Matches use the title ID in each filename.".into()
        } else if m.route == Route::CatalogSources {
            "Status comes from the saved catalog.".into()
        } else if m.route == Route::ReviewCatalog {
            "The previous copy stays until checks pass.".into()
        } else if matches!(m.route, Route::Settings | Route::Updates) {
            let version = env!("CARGO_PKG_VERSION")
                .strip_suffix(".0")
                .unwrap_or(env!("CARGO_PKG_VERSION"));
            if m.route == Route::Updates {
                format!("Installed   •   Beta {version}")
            } else if let Some(notice) = m.update_notice() {
                format!("Beta {version}   •   {notice}")
            } else {
                format!("Romgi3Ds   •   Beta {version}")
            }
        } else if m.route == Route::GridSettings {
            "Sends opened game titles for matching.".into()
        } else if m.route == Route::TorBox {
            "The key is encrypted on this device.".into()
        } else if m.route == Route::TorBoxReview {
            "Only download files you have rights to use.".into()
        } else if rows.total > count {
            format!("{}  /  {}", m.cursor + 1, rows.total)
        } else {
            String::new()
        };
        label(p, pos2(x, h - 31.), MIDDLE, &msg, 17., SOFT, width - 185.);
        for (sign, key, value, target) in [
            (-1., "B", "Back", TapTarget::Button(Action::Back)),
            (
                1.,
                "A",
                "Select",
                TapTarget::Select(
                    m.cursor,
                    rows.get(m.cursor)
                        .map(|r| r.action)
                        .unwrap_or(Action::Nothing),
                    selected.and_then(|action| m.row_identity(action)),
                ),
            ),
        ] {
            if hide_inactive && matches!(target, TapTarget::Select(_, Action::Nothing, _)) {
                continue;
            }
            let q = box_at(x + sign * (width / 2. - 45.), h - 31., 106., 45.);
            badge(p, q.center() - vec2(32., 0.), key);
            label(p, q.center() + vec2(13., 0.), MIDDLE, value, 18., INK, 65.);
            self.hits.push((q, target));
        }
    }
    fn keyboard(&mut self, p: &Painter, m: &Model, r: Rect) {
        let w = (r.width() - 55.).min(910.);
        let x = r.center().x;
        let mut field = box_at(x, 121., w, 66.);
        if let Some(provider) = m.key_provider() {
            let button = box_at(field.right() - 96., 121., 192., 66.);
            field.max.x = button.left() - 14.;
            panel(p, button, 13, WHITE);
            if m.key_button_focused {
                focus(p, button, 13);
            }
            label(
                p,
                button.center() - vec2(0., 11.),
                MIDDLE,
                "Get API keys",
                21.,
                TEAL,
                button.width() - 16.,
            );
            label(
                p,
                button.center() + vec2(0., 14.),
                MIDDLE,
                if m.key_button_focused {
                    "A to open browser"
                } else {
                    "L to focus"
                },
                16.,
                SOFT,
                button.width() - 16.,
            );
            self.hit(button, Action::GetKeys(provider));
            if !m.hint.is_empty() {
                // The keyboard replaces the list and its usual status footer.
                let footer = box_at(x, r.height() - 24., w, 34.);
                panel(p, footer, 11, WHITE);
                label(p, footer.center(), MIDDLE, &m.hint, 17., INK, w - 24.);
            }
        }
        panel(p, field, 13, WHITE);
        if m.private_input() {
            symbol(
                p,
                26,
                Rect::from_center_size(field.left_center() + vec2(32., 0.), Vec2::splat(35.)),
                PRINT,
            );
        } else {
            lens(p, field.left_center() + vec2(32., 0.), PRINT);
        }
        let text = if m.private_input() {
            m.masked_key()
        } else if m.edit.is_empty() {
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
            if done {
                tab(p, q);
            } else {
                panel(p, q, 10, WHITE);
            }
            if !m.key_button_focused && m.cursor == i {
                focus(p, q, 10)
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

#[cfg(test)]
mod focus_tests {
    use super::*;
    use crate::backend::{Link, Target, SWITCH_CATALOGS, SWITCH_HOMEBREW};

    fn game(source: &str, slug: &str) -> Model {
        let root = std::env::temp_dir().join(format!("romgi-focus-{}-{slug}", std::process::id()));
        let mut m = Model::new(root);
        m.backend.available = true;
        m.backend.source = source.into();
        m.game.slug = slug.into();
        m.game.platform = "Nintendo Switch".into();
        m.act(Action::Go(Route::Game));
        m
    }

    fn assert_replacement_requires_redraw(
        mut m: Model,
        replace: impl FnOnce(&mut Model),
        expected: Action,
        destination: Route,
    ) {
        let ctx = Context::default();
        let mut view = View::new(&ctx);
        let draw = |view: &mut View, m: &mut Model| {
            let _ = ctx.run(RawInput::default(), |ctx| {
                let rect = Rect::from_min_size(Pos2::ZERO, vec2(900., 600.));
                view.draw(ctx, m, Role::Solo, rect, 1.);
            });
        };
        draw(&mut view, &mut m);
        let before = m.rows()[m.cursor].action;
        assert!(m.row_identity(before).is_none());
        replace(&mut m);
        assert_eq!(m.rows()[m.cursor].action, expected);
        for key in [Key::Ok, Key::Submit] {
            view.input(&mut m, &[key], 1., 1.);
            assert_eq!(m.route, Route::Game);
        }
        draw(&mut view, &mut m);
        view.input(&mut m, &[Key::Ok], 1., 1.1);
        assert_eq!(m.route, destination);
        let root = m.root.clone();
        drop(m);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn catalog_review_select_prompt_tracks_actionable_focus() {
        let root = std::env::temp_dir().join(format!("romgi-review-focus-{}", std::process::id()));
        let mut m = Model::new(root.clone());
        m.backend.loading = false;
        m.act(Action::Go(Route::Source));
        m.cursor = m
            .rows()
            .iter()
            .position(|row| row.label == SWITCH_CATALOGS[0].1)
            .unwrap();
        m.input(Key::Ok);
        assert_eq!((m.route, m.cursor), (Route::ReviewCatalog, 0));
        assert_eq!(m.rows()[0].action, Action::Nothing);

        let ctx = Context::default();
        let mut view = View::new(&ctx);
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(900., 600.));
        for (index, actionable) in [(0, false), (1, true), (2, true)] {
            assert_eq!(m.cursor, index);
            let frame = ctx.run(RawInput::default(), |ctx| {
                view.draw(ctx, &mut m, Role::Solo, rect, 1.);
            });
            let prompt = frame.shapes.iter().any(
                |shape| matches!(&shape.shape, Shape::Text(text) if text.galley.text() == "Select"),
            );
            let target = view.hits.iter().any(|(rect, target)| {
                rect.contains(pos2(815., 569.)) && matches!(target, TapTarget::Select(..))
            });
            assert_eq!((prompt, target), (actionable, actionable), "row {index}");
            view.input(&mut m, &[Key::Down], 1., 1.);
        }
        drop(m);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn switch_file_information_has_no_select_prompt() {
        let mut m = game(SWITCH_CATALOGS[0].0, "0100ABCDEF124000");
        m.folder_ready = true;
        m.set_switch_files(Some(Ok(
            vec!["Example [0100abcdef124000].xci".into()].into()
        )));
        let ctx = Context::default();
        let mut view = View::new(&ctx);
        for (index, actionable) in [(1, false), (2, false), (3, true)] {
            m.cursor = index;
            let _ = ctx.run(RawInput::default(), |ctx| {
                let rect = Rect::from_min_size(Pos2::ZERO, vec2(900., 600.));
                view.draw(ctx, &mut m, Role::Solo, rect, 1.);
            });
            let select = view.hits.iter().any(|(rect, target)| {
                rect.contains(pos2(815., 569.)) && matches!(target, TapTarget::Select(..))
            });
            assert_eq!(select, actionable, "row {index}");
        }
    }

    #[test]
    fn held_save_tap_cannot_download_an_already_visible_link_after_scroll() {
        let mut m = game(SWITCH_HOMEBREW, "held-save-scroll");
        m.set_input_origin(Some(0));
        m.backend.details_busy = false;
        m.backend.links = (1..=3)
            .map(|i| Link {
                name: format!("Download sample-{i}.zip"),
                ..Link::default()
            })
            .collect();
        m.cursor = 3;
        let ctx = Context::default();
        let mut view = View::new(&ctx);
        let draw = |v: &mut View, m: &mut Model, t| {
            v.input(m, &[], 1., t);
            let _ = ctx.run(RawInput::default(), |ctx| {
                let rect = Rect::from_min_size(Pos2::ZERO, vec2(900., 600.));
                v.draw(ctx, m, Role::Controls, rect, t);
            });
        };
        m.linked = true;
        draw(&mut view, &mut m, 1.);
        draw(&mut view, &mut m, 1.1);
        let p = view
            .hits
            .iter()
            .find(|(_, hit)| matches!(hit, TapTarget::Row(0, Action::Save, ..)))
            .unwrap()
            .0
            .center();
        assert_eq!(p, pos2(450., 185.));
        let tap = Key::Tap(p.x, p.y);
        view.input(&mut m, &[Key::Down], 1., 1.3);
        draw(&mut view, &mut m, 1.4);
        draw(&mut view, &mut m, 1.7);
        assert!(view
            .hits
            .iter()
            .any(|(r, h)| r.contains(p) && matches!(h, TapTarget::Row(1, Action::Link(0), ..))));
        view.input(&mut m, &[tap.pressed_at(1_200_000_000)], 1., 1.8);
        assert_eq!(m.route, Route::Game);
        view.input(&mut m, &[tap.pressed_at(1_820_000_000)], 1., 1.9);
        assert_eq!(m.route, Route::Downloads);

        // Without scrolling, a held Select or controller press must not
        // follow focus to a different file which was already on screen.
        view.input(&mut m, &[Key::Back], 1., 2.);
        draw(&mut view, &mut m, 2.1);
        draw(&mut view, &mut m, 2.2);
        view.input(&mut m, &[Key::Down], 1., 2.3);
        draw(&mut view, &mut m, 2.4);
        draw(&mut view, &mut m, 2.5);
        assert_eq!(m.rows()[m.cursor].action, Action::Link(1));
        for key in [Key::Tap(815., 569.), Key::Ok, Key::Submit] {
            view.input(&mut m, &[key.pressed_at(2_250_000_000)], 1., 2.6);
            assert_eq!(m.route, Route::Game, "{key:?}");
        }
        view.input(&mut m, &[Key::TimedOk(2_650_000_000)], 1., 2.7);
        assert_eq!(m.route, Route::Downloads);
        let root = m.root.clone();
        drop(m);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn held_metadata_tap_cannot_start_new_download_after_redraw() {
        let mut m = game(SWITCH_HOMEBREW, "held-metadata");
        m.set_input_origin(Some(0));
        m.backend.details_busy = true;
        m.cursor = 1;
        let ctx = Context::default();
        let mut view = View::new(&ctx);
        let draw = |v: &mut View, m: &mut Model, t| {
            v.input(m, &[], 1., t);
            let _ = ctx.run(RawInput::default(), |ctx| {
                let rect = Rect::from_min_size(Pos2::ZERO, vec2(900., 600.));
                v.draw(ctx, m, Role::Solo, rect, t);
            });
        };
        draw(&mut view, &mut m, 1.);
        let (r, _) = view
            .hits
            .iter()
            .find(|(_, hit)| matches!(hit, TapTarget::Row(1, ..)))
            .unwrap();
        let p = r.center();
        assert_eq!(p, pos2(450., 315.));
        let tap = Key::Tap(p.x, p.y);
        m.backend.details_busy = false;
        // An empty URL exercises selection without issuing a download request.
        m.backend.links.push(Link {
            name: "Download sample.zip".into(),
            ..Link::default()
        });
        draw(&mut view, &mut m, 1.2);
        draw(&mut view, &mut m, 1.3);
        assert_eq!(m.rows()[1].action, Action::Link(0));
        for key in [Key::Ok, Key::Submit, tap, Key::Tap(815., 569.)] {
            view.input(&mut m, &[key.pressed_at(1_100_000_000)], 1., 1.4);
            assert_eq!(m.route, Route::Game, "{key:?}");
        }
        view.input(&mut m, &[tap.pressed_at(1_450_000_000)], 1., 1.5);
        assert_eq!(m.route, Route::Downloads);

        // The same positional action can now refer to a different file.
        view.input(&mut m, &[Key::Back], 1., 1.6);
        draw(&mut view, &mut m, 1.7);
        draw(&mut view, &mut m, 1.8);
        let held = Key::TimedOk(1_850_000_000);
        m.backend.links[0].filename = "replacement.zip".into();
        draw(&mut view, &mut m, 1.9);
        draw(&mut view, &mut m, 2.);
        view.input(&mut m, &[held], 1., 2.1);
        assert_eq!(m.route, Route::Game);
        view.input(&mut m, &[Key::TimedOk(2_150_000_000)], 1., 2.2);
        assert_eq!(m.route, Route::Downloads);
        let root = m.root.clone();
        drop(m);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn homebrew_download_replacing_metadata_requires_redraw() {
        let mut m = game(SWITCH_HOMEBREW, "sample");
        m.backend.details_busy = true;
        m.cursor = 1;
        assert_replacement_requires_redraw(
            m,
            |m| {
                m.backend.details_busy = false;
                // No URL: even an accepted selection cannot issue a request.
                m.backend.links.push(Link {
                    name: "Download sample.zip".into(),
                    ..Link::default()
                });
            },
            Action::Link(0),
            Route::Downloads,
        );
    }

    #[test]
    fn switch_match_replacing_busy_torbox_shortcut_requires_redraw() {
        let mut m = game(SWITCH_CATALOGS[0].0, "0100ABCDEF123000");
        m.backend.account.connected = true;
        m.backend.account.busy = true;
        m.cursor = m
            .rows()
            .iter()
            .position(|row| row.action == Action::Go(Route::TorBox))
            .unwrap();
        assert_replacement_requires_redraw(
            m,
            |m| {
                let name = format!("Sample [{}].xci", m.game.slug);
                m.backend.account.busy = false;
                m.backend.account.files.push(Link {
                    name: name.clone(),
                    filename: name.clone(),
                    size: 12,
                    target: Some(Target::Cloud {
                        torrent: 1,
                        file: 2,
                        remote_name: Some(name),
                    }),
                    ..Link::default()
                });
            },
            Action::SwitchCloud(0),
            Route::TorBoxReview,
        );
    }
}

#[cfg(test)]
mod scrollbar_tests {
    use super::scrollbar_index;

    #[test]
    fn edges_and_shared_boundaries_pick_the_correct_row() {
        assert_eq!(scrollbar_index(0., 380., 10), 0);
        assert_eq!(scrollbar_index(37.99, 380., 10), 0);
        assert_eq!(scrollbar_index(38., 380., 10), 1);
        assert_eq!(scrollbar_index(380., 380., 10), 9);
    }

    #[test]
    fn row_centers_map_back_to_their_indices_even_on_long_lists() {
        for (height, rows) in [(300., 5), (380., 17), (300., 65_536)] {
            let step = height / rows as f32;
            for i in 0..rows {
                assert_eq!(scrollbar_index(step * (i as f32 + 0.5), height, rows), i);
            }
        }
    }
}
