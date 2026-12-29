use crate::{
    model::{Key, Model, Role},
    view::View,
};
use egui::{epaint::ClippedShape, vec2, Context, Pos2, RawInput, Rect};
use glow::HasContext;
use khronos_egl as egl;
use std::{ffi::c_void, sync::Arc};

type Api = egl::DynamicInstance<egl::EGL1_4>;
pub struct Surface {
    egl: Api,
    display: egl::Display,
    surface: egl::Surface,
    context: egl::Context,
    _gles: libloading::Library,
    gl: Arc<glow::Context>,
    program: glow::Program,
    pattern: glow::Texture,
    tint: [f32; 3],
    tick: f64,
    painter: egui_glow::Painter,
    ctx: Context,
    view: View,
    last: Vec<ClippedShape>,
    outgoing: Vec<ClippedShape>,
    stamp: (u64, Role),
    start: f64,
    layout_size: [u32; 2],
    pub size: [u32; 2],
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
        egl.make_current(display, Some(surface), Some(surface), Some(context))
            .map_err(err)?;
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
        Ok(Self {
            egl,
            display,
            surface,
            context,
            _gles: gles,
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
            stamp: (0, Role::Solo),
            start: 0.,
            layout_size: size,
            size,
        })
    }
    // Render-thread state must stay local. Don't hold the shared model while waiting for vsync.
    pub fn layout(&mut self, model: &mut Model, role: Role, t: f64, keys: &[Key]) -> Frame {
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
        self.view.input(model, keys, ppp, t);
        let animate = !model.prefs.reduce;
        let stamp = (model.serial, role);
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
            self.outgoing = std::mem::take(&mut self.last);
            self.stamp = stamp;
            self.start = t;
        }
        let mut out = self
            .ctx
            .run(input, |ctx| self.view.draw(ctx, model, role, rect, t));
        let p = if animate {
            ((t - self.start) as f32 / 0.285).clamp(0., 1.)
        } else {
            1.
        };
        if p < 1. {
            let ease = 1. - (1. - p).powi(3);
            let dir = if model.reverse { -1. } else { 1. };
            let mut older = self.outgoing.clone();
            transform(&mut older, -dir * rect.width() * 0.10 * ease, 1. - ease);
            transform(
                &mut out.shapes,
                dir * rect.width() * 0.15 * (1. - ease),
                ease,
            );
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
        self.last.extend_from_slice(&out.shapes[first..]);
        let strength = if animate {
            1. - (-15. * (t - self.tick).max(0.) as f32).exp()
        } else {
            1.
        };
        self.tick = t;
        for (now, next) in self.tint.iter_mut().zip(model.tint()) {
            *now += strength * (next - *now);
        }
        Frame {
            out,
            clock: if animate { t as f32 } else { 0. },
            tint: self.tint,
            hero: role == Role::Hero,
        }
    }
    pub fn render(&mut self, f: Frame) {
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
                gl.get_uniform_location(self.program, "frame").as_ref(),
                size[0] as f32,
                size[1] as f32,
                f.clock,
                if f.hero { 1. } else { 0. },
            );
            gl.uniform_3_f32(
                gl.get_uniform_location(self.program, "accent").as_ref(),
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
    }
    pub fn swap(&self) -> Result<(), String> {
        self.egl
            .swap_buffers(self.display, self.surface)
            .map_err(err)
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
    vec2 pos=gl_FragCoord.xy/frame.y;
    float t=frame.z*0.32;
    vec3 pearl=vec3(1.,0.965,0.843);
    float y=uv.y+0.08*sin(4.0*pos.x+t)+0.036*cos(7.0*pos.x-t);
    vec3 c=mix(pearl,vec3(1.,0.885,0.635),smoothstep(0.3,1.3,uv.y));
    c=mix(c,mix(accent,vec3(0.97,0.997,1.),0.07+0.65*uv.y),frame.w);
    vec2 cell=fract(pos*54.)-0.5;
    float dotAlpha=1.-smoothstep(.056,.118,length(cell));
    c=mix(c,vec3(1.),.21*dotAlpha);
    float detail=texture(wallpaper,vec2(pos.x*0.5625+t*0.013,1.-pos.y)).r;
    c=mix(c,vec3(1.),detail*mix(0.29,0.26,frame.w));
    c=mix(c,vec3(1.),.22*(1.-smoothstep(.27,.274,y)));
    c=mix(c,vec3(1.),.36*(1.-smoothstep(.15,.154,y+.09*sin(pos.x*5.-t))));
    c+=.035*exp(-abs(y-.30)*70.);
    color=vec4(c,1.);
}"#;
