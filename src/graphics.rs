use crate::{
    model::{Key, Model, Role},
    view::View,
};
use egui::{epaint::ClippedShape, vec2, Context, Pos2, RawInput, Rect};
use glow::HasContext;
use khronos_egl as egl;
use std::{ffi::c_void, sync::Arc};

type Api = egl::DynamicInstance<egl::EGL1_4>;
// Surface::drop only runs after construction succeeds. A disconnected panel
// can fail repeatedly during initialization, after EGL allocated its context.
struct PendingEgl<'a> {
    egl: &'a Api,
    display: egl::Display,
    context: egl::Context,
    surface: Option<egl::Surface>,
    current: bool,
}

impl Drop for PendingEgl<'_> {
    fn drop(&mut self) {
        if self.current {
            let _ = self.egl.make_current(self.display, None, None, None);
        }
        if let Some(surface) = self.surface {
            let _ = self.egl.destroy_surface(self.display, surface);
        }
        let _ = self.egl.destroy_context(self.display, self.context);
    }
}

// Collect CPU wall times for one linked sample per EGL surface. A resize or
// role change must not mix solo startup or another layout into the sample.
#[cfg(any(test, all(target_os = "android", feature = "device-smoke")))]
#[derive(Default)]
struct PanelTiming {
    panel: Option<(Role, [u32; 2])>,
    frames: u32,
    totals: [u128; 3],
}

#[cfg(any(test, all(target_os = "android", feature = "device-smoke")))]
impl PanelTiming {
    const LIMIT: u32 = 20;

    fn record(&mut self, role: Role, size: [u32; 2], us: [u128; 3]) -> Option<[u128; 3]> {
        if self.frames == Self::LIMIT {
            return None;
        }
        if self.panel != Some((role, size)) {
            self.panel = Some((role, size));
            self.frames = 0;
            self.totals = [0; 3];
        }
        if role == Role::Solo {
            return None;
        }
        for (total, sample) in self.totals.iter_mut().zip(us) {
            *total += sample;
        }
        self.frames += 1;
        (self.frames == Self::LIMIT).then(|| self.totals.map(|v| v / u128::from(Self::LIMIT)))
    }
}

pub struct Surface {
    egl: Api,
    display: egl::Display,
    surface: egl::Surface,
    context: egl::Context,
    _gles: libloading::Library,
    gl: Arc<glow::Context>,
    program: glow::Program,
    frame_uniform: Option<glow::UniformLocation>,
    accent_uniform: Option<glow::UniformLocation>,
    pattern: glow::Texture,
    tint: [f32; 3],
    tick: f64,
    painter: egui_glow::Painter,
    ctx: Context,
    view: View,
    last: Vec<ClippedShape>,
    outgoing: Vec<ClippedShape>,
    stamp: (u64, Role, usize),
    start: f64,
    banner_change: bool,
    layout_size: [u32; 2],
    pub size: [u32; 2],
    #[cfg(all(target_os = "android", feature = "device-smoke"))]
    timing: PanelTiming,
    #[cfg(all(target_os = "android", feature = "device-smoke"))]
    stage_us: [u128; 3],
}

pub fn scale([w, h]: [u32; 2]) -> f32 {
    (h as f32 / 540.).min(w as f32 / 686.).max(0.1)
}

impl Surface {
    /// The caller holds the ANativeWindow until this Surface is dropped.
    /// A null pointer selects a pbuffer for offscreen rendering and tests.
    pub unsafe fn new(window: *mut c_void, size: [u32; 2]) -> Result<Self, String> {
        let egl = Api::load_required_from_filename(if cfg!(target_os = "android") {
            "libEGL.so"
        } else {
            "libEGL.so.1"
        })
        .map_err(|e| e.to_string())?;
        let display = egl
            .get_display(egl::DEFAULT_DISPLAY)
            .ok_or("No EGL display")?;
        egl.initialize(display).map_err(err)?;
        egl.bind_api(egl::OPENGL_ES_API).map_err(err)?;
        let ty = if window.is_null() {
            egl::PBUFFER_BIT
        } else {
            egl::WINDOW_BIT
        };
        let config = egl
            .choose_first_config(
                display,
                &[
                    egl::SURFACE_TYPE,
                    ty,
                    egl::RED_SIZE,
                    8,
                    egl::GREEN_SIZE,
                    8,
                    egl::BLUE_SIZE,
                    8,
                    egl::ALPHA_SIZE,
                    8,
                    egl::RENDERABLE_TYPE,
                    egl::OPENGL_ES3_BIT,
                    egl::NONE,
                ],
            )
            .map_err(err)?
            .ok_or("No ES3 config")?;
        let context = egl
            .create_context(
                display,
                config,
                None,
                &[egl::CONTEXT_CLIENT_VERSION, 3, egl::NONE],
            )
            .map_err(err)?;
        let mut pending = PendingEgl {
            egl: &egl,
            display,
            context,
            surface: None,
            current: false,
        };
        let surface = if window.is_null() {
            egl.create_pbuffer_surface(
                display,
                config,
                &[
                    egl::WIDTH,
                    size[0] as i32,
                    egl::HEIGHT,
                    size[1] as i32,
                    egl::NONE,
                ],
            )
        } else {
            egl.create_window_surface(display, config, window, None)
        }
        .map_err(err)?;
        pending.surface = Some(surface);
        egl.make_current(display, Some(surface), Some(surface), Some(context))
            .map_err(err)?;
        pending.current = true;
        if !window.is_null() {
            let _ = egl.swap_interval(display, 1);
        }
        let gles = libloading::Library::new(if cfg!(target_os = "android") {
            "libGLESv3.so"
        } else {
            "libGLESv2.so.2"
        })
        .map_err(|e| e.to_string())?;
        let gl = Arc::new(glow::Context::from_loader_function(|s| {
            gles.get::<*const c_void>(s.as_bytes())
                .map(|p| *p)
                .unwrap_or_else(|_| {
                    egl.get_proc_address(s)
                        .map_or(std::ptr::null(), |p| p as *const c_void)
                })
        }));
        let program = gl.create_program()?;
        for (kind, src) in [(glow::VERTEX_SHADER, VERT), (glow::FRAGMENT_SHADER, FRAG)] {
            let shader = gl.create_shader(kind)?;
            gl.shader_source(shader, src);
            gl.compile_shader(shader);
            if !gl.get_shader_compile_status(shader) {
                return Err(gl.get_shader_info_log(shader));
            }
            gl.attach_shader(program, shader);
            gl.delete_shader(shader);
        }
        gl.link_program(program);
        if !gl.get_program_link_status(program) {
            return Err(gl.get_program_info_log(program));
        }
        let pattern = gl.create_texture()?;
        let wallpaper = image::load_from_memory(include_bytes!("../assets/pattern.png"))
            .map_err(err)?
            .into_luma8();
        let limit = gl.get_parameter_i32(glow::MAX_TEXTURE_SIZE) as u32;
        let wallpaper = if limit < 3840 {
            image::imageops::resize(
                &wallpaper,
                1920,
                1080,
                image::imageops::FilterType::Triangle,
            )
        } else {
            wallpaper
        };
        gl.active_texture(glow::TEXTURE0);
        gl.bind_texture(glow::TEXTURE_2D, Some(pattern));
        gl.tex_image_2d(
            glow::TEXTURE_2D,
            0,
            glow::R8 as i32,
            wallpaper.width() as i32,
            wallpaper.height() as i32,
            0,
            glow::RED,
            glow::UNSIGNED_BYTE,
            glow::PixelUnpackData::Slice(Some(wallpaper.as_raw())),
        );
        gl.tex_parameter_i32(
            glow::TEXTURE_2D,
            glow::TEXTURE_MIN_FILTER,
            glow::LINEAR_MIPMAP_LINEAR as i32,
        );
        gl.tex_parameter_i32(
            glow::TEXTURE_2D,
            glow::TEXTURE_MAG_FILTER,
            glow::LINEAR as i32,
        );
        gl.generate_mipmap(glow::TEXTURE_2D);
        let painter = egui_glow::Painter::new(gl.clone(), "", None, false).map_err(err)?;
        let ctx = Context::default();
        let view = View::new(&ctx);
        // Transfer these raw handles to Surface, which owns normal teardown.
        std::mem::forget(pending);
        Ok(Self {
            egl,
            display,
            surface,
            context,
            _gles: gles,
            frame_uniform: gl.get_uniform_location(program, "frame"),
            accent_uniform: gl.get_uniform_location(program, "accent"),
            gl,
            program,
            pattern,
            tint: [0.1, 0.78, 0.94],
            tick: 0.,
            painter,
            ctx,
            view,
            last: vec![],
            outgoing: vec![],
            stamp: (0, Role::Solo, 0),
            start: 0.,
            banner_change: false,
            layout_size: size,
            size,
            #[cfg(all(target_os = "android", feature = "device-smoke"))]
            timing: PanelTiming::default(),
            #[cfg(all(target_os = "android", feature = "device-smoke"))]
            stage_us: [0; 3],
        })
    }
    // Render-thread state must stay local. Don't hold the shared model while waiting for vsync.
    pub fn layout(&mut self, model: &mut Model, role: Role, t: f64, keys: &[Key]) -> Frame {
        #[cfg(all(target_os = "android", feature = "device-smoke"))]
        let started = std::time::Instant::now();
        let ppp = scale(self.size);
        let rect = Rect::from_min_size(
            Pos2::ZERO,
            vec2(self.size[0] as f32, self.size[1] as f32) / ppp,
        );
        let mut input = RawInput {
            screen_rect: Some(rect),
            time: Some(t),
            ..Default::default()
        };
        input
            .viewports
            .get_mut(&egui::ViewportId::ROOT)
            .unwrap()
            .native_pixels_per_point = Some(ppp);
        model.poll();
        // A live EGL surface can resize without a new View. Never map a tap
        // at the new scale onto the previous frame's rows or buttons.
        self.view.clear_resized_hits(self.layout_size, self.size, t);
        self.view.input(model, keys, ppp, t);
        let animate = !model.prefs.reduce;
        let selection = if role == Role::Hero && !model.editing() {
            model.cursor
        } else {
            0
        };
        let stamp = (model.serial, role, selection);
        if self.layout_size != self.size {
            // Text in a cached page references the previous DPI's glyph atlas.
            // Resizing also invalidates the old clip rectangles. Draw the new
            // page in full immediately, even halfway through a role change.
            self.last.clear();
            self.outgoing.clear();
            self.layout_size = self.size;
            self.stamp = stamp;
            self.start = t - 1.;
        } else if stamp != self.stamp {
            let banner_change = self.stamp.0 == model.serial && self.stamp.1 == role;
            self.outgoing = std::mem::take(&mut self.last);
            self.banner_change = banner_change;
            self.stamp = stamp;
            self.start = t;
        }
        let mut out = self
            .ctx
            .run(input, |ctx| self.view.draw(ctx, model, role, rect, t));
        let duration = if self.banner_change { 0.20 } else { 0.285 };
        let p = if animate {
            ((t - self.start) as f32 / duration).clamp(0., 1.)
        } else {
            1.
        };
        if p < 1. {
            let ease = 1. - (1. - p).powi(3);
            // Fade the upper picture in place while the lower carousel
            // scrolls. Keep both of the status rails still.
            let dir = if self.banner_change {
                0.
            } else if model.reverse {
                -1.
            } else {
                1.
            };
            let mut older = self.outgoing.clone();
            transform(&mut older, -dir * rect.width() * 0.10 * ease, 1. - ease);
            let offset = dir * rect.width() * 0.15 * (1. - ease);
            self.view.move_targets(offset, ease);
            transform(&mut out.shapes, offset, ease);
            older.append(&mut out.shapes);
            out.shapes = older;
        } else {
            self.outgoing.clear();
        }
        // Snapshot what was actually visible, including a partial transition.
        // On repeated reversals retain the most recent layers, never an
        // unbounded history of composited pages.
        const HISTORY_LIMIT: usize = 1400;
        let first = out.shapes.len().saturating_sub(HISTORY_LIMIT);
        self.last.clear();
        if animate {
            self.last.extend_from_slice(&out.shapes[first..]);
        }
        let strength = if animate {
            1. - (-15. * (t - self.tick).max(0.) as f32).exp()
        } else {
            1.
        };
        self.tick = t;
        for (now, next) in self.tint.iter_mut().zip(model.tint()) {
            *now += strength * (next - *now);
        }
        #[cfg(all(target_os = "android", feature = "device-smoke"))]
        {
            self.stage_us[0] = started.elapsed().as_micros();
        }
        Frame {
            cloud_focus: self.view.cloud_focus(model),
            out,
            clock: if animate { t as f32 } else { 0. },
            tint: self.tint,
            hero: role == Role::Hero,
        }
    }
    pub fn render(&mut self, f: Frame) {
        #[cfg(all(target_os = "android", feature = "device-smoke"))]
        let started = std::time::Instant::now();
        let size = self.size;
        unsafe {
            let gl = &self.gl;
            gl.viewport(0, 0, size[0] as i32, size[1] as i32);
            gl.disable(glow::SCISSOR_TEST);
            gl.disable(glow::BLEND);
            gl.disable(glow::DEPTH_TEST);
            gl.disable(glow::CULL_FACE);
            gl.use_program(Some(self.program));
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(self.pattern));
            gl.uniform_4_f32(
                self.frame_uniform.as_ref(),
                size[0] as f32,
                size[1] as f32,
                f.clock,
                if f.hero { 1. } else { 0. },
            );
            gl.uniform_3_f32(
                self.accent_uniform.as_ref(),
                f.tint[0],
                f.tint[1],
                f.tint[2],
            );
            gl.draw_arrays(glow::TRIANGLES, 0, 3);
            gl.use_program(None);
        }
        let shapes = self.ctx.tessellate(f.out.shapes, f.out.pixels_per_point);
        self.painter.paint_and_update_textures(
            size,
            f.out.pixels_per_point,
            &shapes,
            &f.out.textures_delta,
        );
        #[cfg(all(target_os = "android", feature = "device-smoke"))]
        {
            self.stage_us[1] = started.elapsed().as_micros();
        }
    }
    pub fn swap(&mut self) -> Result<(), String> {
        #[cfg(all(target_os = "android", feature = "device-smoke"))]
        let started = std::time::Instant::now();
        self.egl
            .swap_buffers(self.display, self.surface)
            .map_err(err)?;
        #[cfg(all(target_os = "android", feature = "device-smoke"))]
        {
            self.stage_us[2] = started.elapsed().as_micros();
            let role = self.stamp.1;
            let [w, h] = self.size;
            let sample = self.timing.record(role, self.size, self.stage_us);
            if let Some([layout, render, swap]) = sample {
                log::info!(
                    "Panel timing role={role:?} size={w}x{h} frames={} layout_us={layout} render_us={render} swap_us={swap}",
                    PanelTiming::LIMIT
                );
            }
        }
        Ok(())
    }
    #[cfg(not(target_os = "android"))]
    pub fn raw(&self) -> image::RgbaImage {
        let [w, h] = self.size;
        let mut result = image::RgbaImage::new(w, h);
        unsafe {
            self.gl.read_pixels(
                0,
                0,
                w as i32,
                h as i32,
                glow::RGBA,
                glow::UNSIGNED_BYTE,
                glow::PixelPackData::Slice(Some(result.as_mut())),
            );
            assert_eq!(self.gl.get_error(), glow::NO_ERROR);
        }
        result
    }
    #[cfg(not(target_os = "android"))]
    pub fn pixels(&self) -> image::RgbaImage {
        let mut result = self.raw();
        image::imageops::flip_vertical_in_place(&mut result);
        result
    }
}
fn err<T: std::fmt::Debug>(e: T) -> String {
    format!("{e:?}")
}
pub struct Frame {
    pub(crate) cloud_focus: Option<crate::model::CloudFocus>,
    out: egui::FullOutput,
    clock: f32,
    tint: [f32; 3],
    hero: bool,
}
fn transform(shapes: &mut [ClippedShape], x: f32, a: f32) {
    for s in shapes {
        s.shape.translate(vec2(x, 0.));
        s.clip_rect = s.clip_rect.translate(vec2(x, 0.));
        egui::epaint::shape_transform::adjust_colors(&mut s.shape, move |c| {
            if *c != egui::Color32::PLACEHOLDER {
                *c = c.gamma_multiply(a)
            }
        });
    }
}
impl Drop for Surface {
    fn drop(&mut self) {
        self.painter.destroy();
        unsafe {
            self.gl.delete_program(self.program);
            self.gl.delete_texture(self.pattern);
        }
        let _ = self.egl.make_current(self.display, None, None, None);
        let _ = self.egl.destroy_surface(self.display, self.surface);
        let _ = self.egl.destroy_context(self.display, self.context);
        // No eglTerminate here: both native windows share EGL_DEFAULT_DISPLAY.
    }
}
const VERT: &str = r#"#version 300 es
void main(){
    gl_Position=vec4((gl_VertexID==1)?3.0:-1.0,(gl_VertexID==2)?3.0:-1.0,0.,1.);
}"#;
// The wave contours and microprint are evaluated in actual framebuffer pixels,
// including on 3840 x 2160 external displays. No fullscreen sprite upscaling.
const FRAG: &str = r#"#version 300 es
precision highp float;
out vec4 color;
uniform vec4 frame;
uniform vec3 accent;
uniform sampler2D wallpaper;
void main(){
    vec2 uv=gl_FragCoord.xy/frame.xy;
    float x=gl_FragCoord.x/frame.y;
    float t=frame.z*0.18;
    // Keep the fine print still. The R8 mip chain filters it on smaller panels.
    float dots=texture(wallpaper,vec2(x*0.5625,uv.y)).r;
    vec2 p=uv-vec2(0.48,0.54);
    float light=max(0.0,1.0-dot(p,p)*2.65);
    vec3 c;
    if(frame.w>0.5){
        // The upper display opens into white, with a warm reflection at its base.
        c=mix(vec3(1.,0.921,0.778),vec3(1.,1.,0.997),smoothstep(-0.15,0.77,uv.y));
        c=mix(c,accent,0.009*(1.0-uv.y));
        c-=dots*vec3(0.004,0.012,0.022);
    }else{
        c=mix(vec3(1.,0.895,0.545),vec3(1.,0.966,0.822),uv.y);
        c+=light*light*vec3(0.,0.024,0.077);
        c+=dots*vec3(0.,0.017,0.036);
    }
    // Slightly offset translucent bands, with one narrow pearl edge.
    float front=uv.y-0.20-0.058*sin(x*3.35+t);
    float back=uv.y-0.27-0.064*cos(x*2.9-t*0.76);
    float ribbon=0.105*(1.-smoothstep(-0.018,0.026,front))
                +0.084*(1.-smoothstep(-0.043,0.015,back))
                +0.108*(1.-smoothstep(0.,0.009,abs(front)));
    c=mix(c,vec3(1.,0.996,0.955),ribbon);
    color=vec4(c,1.);
}"#;

#[test]
fn panel_timing_reports_only_one_stable_linked_sample() {
    let mut t = PanelTiming::default();
    let size = [1240, 1080];
    for (role, dims) in [
        (Role::Solo, size),
        (Role::Controls, size),
        (Role::Hero, [1080, 1240]),
    ] {
        for _ in 1..PanelTiming::LIMIT {
            assert_eq!(t.record(role, dims, [100; 3]), None);
        }
    }
    for _ in 1..PanelTiming::LIMIT {
        assert_eq!(t.record(Role::Hero, size, [1, 2, 3]), None);
    }
    let sample = t.record(Role::Hero, size, [21, 42, 63]);
    assert_eq!(sample, Some([2, 4, 6]));
    for _ in 0..PanelTiming::LIMIT {
        assert_eq!(t.record(Role::Controls, size, [10; 3]), None);
    }
}

#[test]
fn resize_retires_taps_until_redraw_but_keeps_navigation() {
    use crate::model::{Action, Route};
    for (role, next) in [(Role::Controls, [640, 320]), (Role::Solo, [400, 800])] {
        let path =
            std::env::temp_dir().join(format!("romgi-resize-{}-{role:?}", std::process::id()));
        let mut model = Model::new(path.clone());
        model.linked = role == Role::Controls;
        model.act(Action::Go(Route::Settings));
        let ctx = Context::default();
        let mut view = View::new(&ctx);
        let draw = |view: &mut View, model: &mut Model, size: [u32; 2]| {
            let rect = Rect::from_min_size(
                Pos2::ZERO,
                vec2(size[0] as f32, size[1] as f32) / scale(size),
            );
            let _ = ctx.run(RawInput::default(), |ctx| {
                view.draw(ctx, model, role, rect, 1.);
            });
        };
        let old = [960, 540];
        draw(&mut view, &mut model, old);
        // Dual screen on the old panel, Swap screens at the new scale.
        let tap = Key::Tap(276., 125.);
        view.clear_resized_hits(old, next, 1.1);
        view.input(&mut model, &[tap, Key::Down], scale(next), 1.1);
        assert!(model.prefs.dual && !model.prefs.swap);
        assert_eq!(model.cursor, 1);
        draw(&mut view, &mut model, next);
        view.clear_resized_hits(next, next, 1.2);
        view.input(
            &mut model,
            &[Key::Tap(276., 205. * scale(next))],
            scale(next),
            1.2,
        );
        assert!(model.prefs.swap);
        view.clear_resized_hits(next, old, 1.3);
        view.input(&mut model, &[Key::Reconnect], scale(old), 1.3);
        assert!(model.reconnect);
        view.input(&mut model, &[Key::Back], scale(old), 1.4);
        assert_eq!(model.route, Route::Home);
        drop(model);
        let _ = std::fs::remove_dir_all(path);
    }
}

#[test]
fn held_tap_cannot_cross_a_resize_even_after_multiple_redraws() {
    use crate::model::{Action, Route};
    const ORIGIN: i64 = 20_000_000_000;
    let tap = Key::Tap(276., 125.);
    let old = [960, 540];
    for (role, next) in [(Role::Controls, [640, 320]), (Role::Solo, [400, 800])] {
        let path = std::env::temp_dir().join(format!("romgi-held-{}-{role:?}", std::process::id()));
        let mut model = Model::new(path.clone());
        model.set_input_origin(Some(ORIGIN));
        model.linked = role == Role::Controls;
        model.act(Action::Go(Route::Settings));
        let ctx = Context::default();
        let mut view = View::new(&ctx);
        let mut previous = old;
        let mut frame = |model: &mut Model, size: [u32; 2], t, keys: &[Key]| {
            let ppp = scale(size);
            let rect = Rect::from_min_size(Pos2::ZERO, vec2(size[0] as f32, size[1] as f32) / ppp);
            view.clear_resized_hits(previous, size, t);
            previous = size;
            view.input(model, keys, ppp, t);
            let _ = ctx.run(RawInput::default(), |ctx| {
                view.draw(ctx, model, role, rect, t)
            });
        };
        frame(&mut model, old, 1., &[]);
        // Down on Dual screen, release at the same pixels over Swap screens.
        let held = tap.pressed_at(ORIGIN + 1_050_000_000);
        frame(&mut model, next, 1.1, &[]);
        frame(&mut model, next, 1.2, &[]);
        frame(&mut model, next, 1.3, &[held]);
        assert!(!model.prefs.swap, "{role:?}: held tap swapped panels");
        assert_eq!(model.cursor, 0);
        // Only taps depend on geometry. A held controller button can still
        // change Refresh rate in the same batch as directional navigation.
        let high = model.prefs.high;
        let ok = Key::Ok.pressed_at(ORIGIN + 1_050_000_000);
        frame(&mut model, next, 1.4, &[Key::Down, Key::Down, ok]);
        assert_ne!(model.prefs.high, high);
        // A fresh tap can span ordinary redraws without losing its target.
        let fresh = tap.pressed_at(ORIGIN + 1_450_000_000);
        frame(&mut model, next, 1.5, &[]);
        frame(&mut model, next, 1.6, &[fresh]);
        assert!(model.prefs.swap);

        // A second resize retires a press on a button as well as row taps.
        let back = Key::Tap(50., 25.);
        frame(&mut model, old, 1.7, &[]);
        frame(
            &mut model,
            old,
            1.8,
            &[back.pressed_at(ORIGIN + 1_650_000_000)],
        );
        assert_eq!(model.route, Route::Settings);
        frame(
            &mut model,
            old,
            1.9,
            &[back.pressed_at(ORIGIN + 1_850_000_000)],
        );
        assert_eq!(model.route, Route::Home);
        drop(model);
        let _ = std::fs::remove_dir_all(path);
    }
}
