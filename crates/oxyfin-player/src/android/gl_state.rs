//! mpv expects the default OpenGL state and Skia leaves its own, while Slint never tells Skia that
//! the rendering notifier changed it: mpv gets the defaults, then Skia gets its state back.

use std::num::NonZeroU32;

use glow::{Context, HasContext};

const UNITS: u32 = 16;
const CAPS: [u32; 6] = [
    glow::BLEND,
    glow::SCISSOR_TEST,
    glow::DEPTH_TEST,
    glow::STENCIL_TEST,
    glow::CULL_FACE,
    glow::DITHER,
];
const STORES: [u32; 8] = [
    glow::UNPACK_ALIGNMENT,
    glow::UNPACK_ROW_LENGTH,
    glow::UNPACK_SKIP_ROWS,
    glow::UNPACK_SKIP_PIXELS,
    glow::PACK_ALIGNMENT,
    glow::PACK_ROW_LENGTH,
    glow::PACK_SKIP_ROWS,
    glow::PACK_SKIP_PIXELS,
];
const BUFFERS: [(u32, u32); 4] = [
    (glow::ARRAY_BUFFER, glow::ARRAY_BUFFER_BINDING),
    (glow::PIXEL_UNPACK_BUFFER, glow::PIXEL_UNPACK_BUFFER_BINDING),
    (glow::PIXEL_PACK_BUFFER, glow::PIXEL_PACK_BUFFER_BINDING),
    (glow::UNIFORM_BUFFER, glow::UNIFORM_BUFFER_BINDING),
];

/// Gives an OpenGL context its default state, and puts the previous one back when dropped.
pub(crate) struct GlGuard<'a> {
    gl: &'a Context,
    state: GlState,
}

impl<'a> GlGuard<'a> {
    /// The context of `gl` must be current here and when the guard is dropped.
    pub(crate) fn new(gl: &'a Context) -> Self {
        let state = GlState::save(gl);
        state.defaults().apply(gl);
        Self { gl, state }
    }
}

impl Drop for GlGuard<'_> {
    fn drop(&mut self) {
        self.state.apply(self.gl);
    }
}

struct GlState {
    vertex_array: Option<NonZeroU32>,
    program: Option<NonZeroU32>,
    draw: Option<NonZeroU32>,
    read: Option<NonZeroU32>,
    render: Option<NonZeroU32>,
    buffers: [Option<NonZeroU32>; 4],
    active: u32,
    units: Vec<(Option<NonZeroU32>, Option<NonZeroU32>)>,
    caps: [bool; 6],
    stores: [i32; 8],
    viewport: [i32; 4],
    scissor: [i32; 4],
    blend: [u32; 6],
    clear: [f32; 4],
    color_mask: [bool; 4],
}

impl GlState {
    fn save(gl: &Context) -> Self {
        // SAFETY: only reads the state of the current context, and selects texture units.
        unsafe {
            let name = |parameter| NonZeroU32::new(gl.get_parameter_i32(parameter) as u32);
            let four = |parameter| {
                let mut values = [0; 4];
                gl.get_parameter_i32_slice(parameter, &mut values);
                values
            };
            let active = gl.get_parameter_i32(glow::ACTIVE_TEXTURE) as u32;
            let units = (0..UNITS)
                .map(|unit| {
                    gl.active_texture(glow::TEXTURE0 + unit);
                    (name(glow::TEXTURE_BINDING_2D), name(glow::SAMPLER_BINDING))
                })
                .collect();
            gl.active_texture(active);
            let mut clear = [0.0; 4];
            gl.get_parameter_f32_slice(glow::COLOR_CLEAR_VALUE, &mut clear);
            Self {
                vertex_array: name(glow::VERTEX_ARRAY_BINDING),
                program: name(glow::CURRENT_PROGRAM),
                draw: name(glow::DRAW_FRAMEBUFFER_BINDING),
                read: name(glow::READ_FRAMEBUFFER_BINDING),
                render: name(glow::RENDERBUFFER_BINDING),
                buffers: BUFFERS.map(|(_, binding)| name(binding)),
                active,
                units,
                caps: CAPS.map(|cap| gl.is_enabled(cap)),
                stores: STORES.map(|store| gl.get_parameter_i32(store)),
                viewport: four(glow::VIEWPORT),
                scissor: four(glow::SCISSOR_BOX),
                blend: [
                    glow::BLEND_SRC_RGB,
                    glow::BLEND_DST_RGB,
                    glow::BLEND_SRC_ALPHA,
                    glow::BLEND_DST_ALPHA,
                    glow::BLEND_EQUATION_RGB,
                    glow::BLEND_EQUATION_ALPHA,
                ]
                .map(|parameter| gl.get_parameter_i32(parameter) as u32),
                clear,
                color_mask: four(glow::COLOR_WRITEMASK).map(|value| value != 0),
            }
        }
    }

    /// The default state, but for what mpv sets itself and the framebuffers, which name the target.
    fn defaults(&self) -> Self {
        Self {
            vertex_array: None,
            program: None,
            render: None,
            buffers: [None; 4],
            active: glow::TEXTURE0,
            units: vec![(None, None); UNITS as usize],
            caps: [false; 6],
            stores: [4, 0, 0, 0, 4, 0, 0, 0],
            color_mask: [true; 4],
            ..*self
        }
    }

    fn apply(&self, gl: &Context) {
        // SAFETY: only sets default values, or names and values read from the same current context.
        unsafe {
            for (unit, (texture, sampler)) in (0..UNITS).zip(&self.units) {
                gl.active_texture(glow::TEXTURE0 + unit);
                gl.bind_texture(glow::TEXTURE_2D, texture.map(glow::NativeTexture));
                gl.bind_sampler(unit, sampler.map(glow::NativeSampler));
            }
            gl.active_texture(self.active);
            gl.bind_vertex_array(self.vertex_array.map(glow::NativeVertexArray));
            for ((target, _), buffer) in BUFFERS.iter().zip(self.buffers) {
                gl.bind_buffer(*target, buffer.map(glow::NativeBuffer));
            }
            gl.use_program(self.program.map(glow::NativeProgram));
            gl.bind_framebuffer(
                glow::DRAW_FRAMEBUFFER,
                self.draw.map(glow::NativeFramebuffer),
            );
            gl.bind_framebuffer(
                glow::READ_FRAMEBUFFER,
                self.read.map(glow::NativeFramebuffer),
            );
            gl.bind_renderbuffer(
                glow::RENDERBUFFER,
                self.render.map(glow::NativeRenderbuffer),
            );
            for (cap, enabled) in CAPS.into_iter().zip(self.caps) {
                if enabled {
                    gl.enable(cap)
                } else {
                    gl.disable(cap)
                }
            }
            for (store, value) in STORES.into_iter().zip(self.stores) {
                gl.pixel_store_i32(store, value);
            }
            let [x, y, width, height] = self.viewport;
            gl.viewport(x, y, width, height);
            let [x, y, width, height] = self.scissor;
            gl.scissor(x, y, width, height);
            let [src_rgb, dst_rgb, src_alpha, dst_alpha, rgb, alpha] = self.blend;
            gl.blend_func_separate(src_rgb, dst_rgb, src_alpha, dst_alpha);
            gl.blend_equation_separate(rgb, alpha);
            let [red, green, blue, alpha] = self.clear;
            gl.clear_color(red, green, blue, alpha);
            let [red, green, blue, alpha] = self.color_mask;
            gl.color_mask(red, green, blue, alpha);
        }
    }
}
