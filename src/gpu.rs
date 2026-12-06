use crate::desktop_cap::{DesktopCapturer, PendingDx12Sync};
use crate::settings::{
    GarlandStyle, PhysicsDetail, RenderQuality, Settings, SnowGlassLayer, WireMaterial, WireStyle,
};
use crate::sim::{
    build_initial_gpu_states, layer_counts_for_amount, EvaluatedBulb, Simulation,
    TreeRect, WireSegment, CASCADE_CAP, MAX_GARLAND_PLUCKS, MAX_GLASS_DROPS, MAX_GPU_SNOW,
    MAX_LEDGES, MAX_SHOCKWAVES, MAX_VORTICES, MAX_WAKE_NODES, TOTAL_GPU_SNOW,
};
use crate::tree_assets::TreeImageData;
use std::collections::{HashSet, VecDeque};
use std::future::Future;
use std::sync::{Arc, Mutex, OnceLock};
use std::task::{Context, Wake, Waker};
use std::time::Instant;
use wgpu::util::DeviceExt;
use winit::window::Window;

fn block_on<F: Future>(fut: F) -> F::Output {
    struct ThreadWaker(std::thread::Thread);
    impl Wake for ThreadWaker {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }
    }
    let waker = Waker::from(Arc::new(ThreadWaker(std::thread::current())));
    let mut cx = Context::from_waker(&waker);
    let mut fut = std::pin::pin!(fut);
    loop {
        match fut.as_mut().poll(&mut cx) {
            std::task::Poll::Ready(out) => return out,
            std::task::Poll::Pending => std::thread::park(),
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct FrameUniforms {
    pub u0: [f32; 4],   // screen_size.xy, time, dt
    pub u1: [f32; 4],   // tree_rect (x, y, w, h)
    pub u2: [f32; 4],   // tree_opacity, tree_enabled, edit_mode, accumulate_enabled
    pub u3: [f32; 4],   // depth_scale, depth_blur, motion_blur, snow_opacity
    pub u4: [f32; 4],   // custom_light_color.rgb, scene_tint_strength
    pub u5: [f32; 4],   // scene_glow, halo_opacity, snow_light_reactivity, glow_scale
    pub u6: [f32; 4],   // frost_width, frost_opacity, frost_detail, frost_light_response
    pub u7: [f32; 4],   // mouse_pos.xy, prev_mouse_pos.xy
    pub u8: [f32; 4],   // frost_brush_radius, wipe_active, frost_regrow_speed, garland_style_f
    pub u9_u: [u32; 4], // blend_mode, frost_mode, frost_reset_action, custom_light_enabled | desktop_ready | screen_light | shadow | light_reset
    pub u10: [f32; 4],            // frost_blur, frost_refract, desktop_w, desktop_h
    pub u11: [f32; 4],            // screen_light_strength, screen_light_threshold, shadow_darken, shadow_fade
    pub u12: [f32; 4],            // frost_prism_strength, frost_drips_amount, window_ledges_on_f, frost_drips_on_f
    pub u13_u: [u32; 4], // drop_count, ledge_count, 0, 0
    pub u14: [f32; 4],   // cond_width, cond_opacity, cond_blur, cond_refract
    pub u15: [f32; 4],   // cond_beads, cond_light_response, garland_wind_sway, wind
    pub u16: [f32; 4],   // drift_x0, drift_y0, drift_x1, drift_floor_y
    pub u17: [f32; 4],   // bulb_scale, lens_flare_strength, lens_flare_scale, lens_flare_angle_rad
    pub u18: [f32; 4],   // wire_thickness_mult, cursor_light_radius, cursor_light_strength, lens_flare_style_f
    pub u19: [f32; 4],   // wire_material_f, wire_twist_density, bokeh_ring_strength, bokeh_chromatic_fringe
    pub u20: [f32; 4],   // bokeh_shape_f, focus_plane_f, motion_blur_style_f, snow_ice_core
    pub u21: [f32; 4],   // snow_crystal_twinkle, garland_wave_phase, garland_gust_phase, audio_sparkle_boost
    pub u22: [f32; 4],   // wire_custom_color.rgb, wire_custom_color_enabled_f
    pub u23: [f32; 4],   // frost_pattern_f, frost_crystal_scale, cond_style_f, cond_drop_scale
    pub u24: [f32; 4],   // lens_flare_sharpness, lens_flare_chroma, lens_flare_ghosts, lens_flare_shimmer
    pub u25: [f32; 4],   // lens_flare_threshold, cond_glare_strength, frost_blend_mode_f, desktop_blit_rotation_f
    pub drops: [[f32; 4]; MAX_GLASS_DROPS],
    pub drop_prev: [[f32; 4]; MAX_GLASS_DROPS],
    pub ledges: [[f32; 4]; MAX_LEDGES],
    pub garland_pluck_pos: [[f32; 4]; MAX_GARLAND_PLUCKS], // origin_x, origin_y, age_sec, freq_rad
    pub garland_pluck_imp: [[f32; 4]; MAX_GARLAND_PLUCKS], // imp_x, imp_y, active_f, 0.0
}

#[derive(Debug, Clone, Copy, Default)]
pub struct OverlayRenderStats {
    /// False when the frame was skipped because the surface had nothing to draw into.
    pub rendered: bool,
    /// True while one or more pipelines required by the active effects are still compiling in the background.
    pub compiling: bool,
    pub desktop_cap_ms: f32,
    pub gpu_submit_ms: f32,
    pub blur_active: bool,
    pub drops_active: u32,
    pub active_particles: u32,
    pub active_bulbs: u32,
    pub glow_w: u32,
    pub glow_h: u32,
    pub desktop_w: u32,
    pub desktop_h: u32,
}

pub(crate) fn needs_backdrop_blur(settings: &Settings) -> bool {
    (settings.frost_mode.has_frost() && settings.frost_blur > 0.005)
        || (settings.frost_mode.has_condensation() && settings.cond_blur > 0.005)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct SnowPassSlices {
    /// Drawn in scene_pass BEFORE tree/drifts/garland (behind both scene and glass).
    pub pre_scene_start: u32,
    pub pre_scene_end: u32,
    /// Drawn in scene_pass AFTER bulbs (in front of garland, BEHIND frosted glass).
    pub post_scene_start: u32,
    pub post_scene_end: u32,
    pub cascade_behind_glass: bool,
    /// Drawn in final pass AFTER frost_render_pipeline (IN FRONT OF frosted glass).
    pub front_start: u32,
    pub front_end: u32,
    pub cascade_in_front: bool,
}

/// Splits contiguous snow depth layers `[c0, c1, c2, c3]` cleanly around the frosted glass
/// pane so every snowflake is drawn exactly once in strict back-to-front painter order.
pub(crate) fn snow_glass_slices(
    layer_counts: [u32; 4],
    snow_enabled: bool,
    cascade_any: bool,
    mode: SnowGlassLayer,
) -> SnowPassSlices {
    if !snow_enabled {
        return SnowPassSlices {
            pre_scene_start: 0,
            pre_scene_end: 0,
            post_scene_start: 0,
            post_scene_end: 0,
            cascade_behind_glass: false,
            front_start: 0,
            front_end: 0,
            cascade_in_front: false,
        };
    }
    let c0 = layer_counts[0];
    let c01 = c0 + layer_counts[1];
    let tot = c01 + layer_counts[2] + layer_counts[3];
    match mode {
        SnowGlassLayer::BehindGlass => SnowPassSlices {
            pre_scene_start: 0,
            pre_scene_end: c0,
            post_scene_start: c0,
            post_scene_end: tot,
            cascade_behind_glass: cascade_any,
            front_start: 0,
            front_end: 0,
            cascade_in_front: false,
        },
        SnowGlassLayer::SplitByDepth => SnowPassSlices {
            pre_scene_start: 0,
            pre_scene_end: c0,
            post_scene_start: c0,
            post_scene_end: c01,
            cascade_behind_glass: false,
            front_start: c01,
            front_end: tot,
            cascade_in_front: cascade_any,
        },
        SnowGlassLayer::InFrontOfGlass => SnowPassSlices {
            pre_scene_start: 0,
            pre_scene_end: 0,
            post_scene_start: 0,
            post_scene_end: 0,
            cascade_behind_glass: false,
            front_start: 0,
            front_end: tot,
            cascade_in_front: cascade_any,
        },
    }
}

pub(crate) fn estimate_stage_vram_bytes(
    w: u32,
    h: u32,
    glow_w: u32,
    glow_h: u32,
    desktop_w: u32,
    desktop_h: u32,
    wire_cap: usize,
    bulb_cap: usize,
    has_bg_and_comp: bool,
) -> u64 {
    let px_full = (w.max(1) as u64) * (h.max(1) as u64);
    let px_half = ((w / 2).max(1) as u64) * ((h / 2).max(1) as u64);
    let px_qtr = ((w / 4).max(1) as u64) * ((h / 4).max(1) as u64);
    let px_8 = ((w / 8).max(1) as u64) * ((h / 8).max(1) as u64);
    let px_16 = ((w / 16).max(1) as u64) * ((h / 16).max(1) as u64);

    // Swapchain double-buffer + scene_tex (Rgba8Unorm)
    let mut bytes = px_full * 4 * 3;
    if has_bg_and_comp {
        // Preview bg_tex + comp_tex
        bytes += px_full * 4 * 2;
    }
    // Glow target (Rgba16Float) + Desktop capture tex (Bgra8Unorm)
    bytes += (glow_w.max(1) as u64) * (glow_h.max(1) as u64) * 8;
    bytes += (desktop_w.max(1) as u64) * (desktop_h.max(1) as u64) * 4;
    // BlurPyramid (half + quarter + eighth, Rgba8Unorm)
    bytes += (px_half + px_qtr + px_8) * 4;
    // Frost ping-pong masks (2 x half-res Rgba16Float)
    bytes += 2 * px_half * 8;
    // Baked frost noise (full-res Rgba16Float + Rgba8Unorm)
    bytes += px_full * 12;
    // LightField pyramid (qtr + 2x field pingpong + eighth + sixteenth, Rgba16Float)
    bytes += (px_qtr * 3 + px_8 + px_16) * 8;
    // Compute particle buffers + instanced snow + wire/bulb vertex buffers
    bytes += (MAX_GPU_SNOW * 64 + TOTAL_GPU_SNOW * 96) as u64;
    bytes += (wire_cap * std::mem::size_of::<WireVert>()
        + bulb_cap * std::mem::size_of::<BulbInst>()) as u64;
    bytes
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct WireVert {
    pub pos: [f32; 2],
    pub edge: f32,
    pub sway: f32,
    pub kind_f: f32, // 0.0 = main carrier / strip / tube, 1.0 = thin drop lead to bulb
    pub arc_px: f32, // cumulative distance along connected wire in px (drives helical braiding)
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct BulbInst {
    pub pos_int: [f32; 4], // x, y, intensity, style_f
    pub rgb_pad: [f32; 4], // r, g, b, pad
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct SnowInst {
    pub pos_vel: [f32; 4],   // x, y, vx, vy
    pub geom: [f32; 4],      // base_size, z, angle, alpha_var
    pub tint: [f32; 4],      // r, g, b, reserved
    pub meta: [u32; 4],      // shape_id, layer, light_cached (0=VS, 1=CS), 0
    pub light_col: [f32; 4], // pre-sampled light RGB + A energy
    pub light_dir: [f32; 4], // xy = dir toward light, z = directional strength, w = 0
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct SimUniforms {
    pub s0: [f32; 4],   // width, height, time, dt
    pub s1: [f32; 4],   // wind, turbulence, snow_speed, mouse_radius
    pub s2: [f32; 4],   // cursor_x, cursor_y, prev_cursor_x, prev_cursor_y
    pub s3: [f32; 4],   // bins_width_f, bin_width, depth_scale, wake_count_f
    pub s4_u: [u32; 4], // active_l0, active_l1, active_l2, active_l3
    pub s5_u: [u32; 4], // reserved, flake_shape_id, flags, ledge_count
    pub s6: [f32; 4],   // cursor_vx, cursor_vy, window_gust_mult, cascade_active_f
    pub s7: [f32; 4],   // ledge_min_y, ledge_max_y, clear_ledge_slots_f, 0.0
    pub s8: [f32; 4],   // wind_gust_strength, wind_updraft_strength, wind_depth_shear, snow_thermal_strength
    pub s9: [f32; 4],   // drift_x0, drift_y0, drift_x1, drift_floor_y
    pub wake_pos: [[f32; 4]; MAX_WAKE_NODES],
    pub wake_vel: [[f32; 4]; MAX_WAKE_NODES],
    pub ledge_rect: [[f32; 4]; MAX_LEDGES],
    pub ledge_motion: [[f32; 4]; MAX_LEDGES],
    pub s10: [f32; 4],  // squall: front_x, band_w, dir_sign, strength_env
    pub s11: [f32; 4],  // cursor_snow_mode_f, snow_vortex_strength, vortex_count_f, shockwave_count_f
    pub vortex_pos: [[f32; 4]; MAX_VORTICES],   // x, y, radius, strength_env
    pub vortex_meta: [[f32; 4]; MAX_VORTICES],  // vx, vy, spin_sign, dispersal_burst
    pub shockwave: [[f32; 4]; MAX_SHOCKWAVES],  // x, y, ring_radius, strength_env
    pub s12: [f32; 4],                          // wind_adv_x, gust_adv_x, smooth_gust_dir, audio_bounce
    pub s13: [f32; 4],                          // wind_z_eff, wind_z_radial, wind_z_center_x, wind_z_center_y
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FrostAction {
    None = 0,
    RefreezeAll = 1,
    ClearAll = 2,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DesktopBackdropMode {
    Disabled,
    LiveCapture,
    FrozenForScreenshot,
}

pub struct GpuContext {
    pub(crate) instance: wgpu::Instance,
    pub(crate) adapter: wgpu::Adapter,
    pub(crate) adapter_info_cache: wgpu::AdapterInfo,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub overlay: OverlayGpu,
    pub ui: UiGpu,
}

pub(crate) struct BlurLevel {
    pub(crate) _tex: wgpu::Texture,
    pub(crate) view: wgpu::TextureView,
    pub(crate) bg: wgpu::BindGroup,
}

pub(crate) struct BlurPyramid {
    pub(crate) half: BlurLevel,
    pub(crate) quarter: BlurLevel,
    pub(crate) eighth: BlurLevel,
}

impl BlurPyramid {
    pub(crate) fn new(
        device: &wgpu::Device,
        tex_samp_bgl: &wgpu::BindGroupLayout,
        samp: &wgpu::Sampler,
        w: u32,
        h: u32,
    ) -> Self {
        let make_lvl = |label: &str, bw: u32, bh: u32| {
            let (tex, view) = create_target_tex(
                device,
                label,
                bw.max(1),
                bh.max(1),
                wgpu::TextureFormat::Rgba8Unorm,
            );
            let bg = make_tex_bind_group(device, tex_samp_bgl, &format!("{label}_bg"), &view, samp);
            BlurLevel { _tex: tex, view, bg }
        };
        Self {
            half: make_lvl("blur_half", (w / 2).max(1), (h / 2).max(1)),
            quarter: make_lvl("blur_quarter", (w / 4).max(1), (h / 4).max(1)),
            eighth: make_lvl("blur_eighth", (w / 8).max(1), (h / 8).max(1)),
        }
    }
}

pub(crate) struct LightField {
    _qtr_tex: wgpu::Texture,
    qtr_view: wgpu::TextureView,
    qtr_bg: wgpu::BindGroup,
    _eighth_tex: wgpu::Texture,
    eighth_view: wgpu::TextureView,
    eighth_bg: wgpu::BindGroup,
    _sixteenth_tex: wgpu::Texture,
    sixteenth_view: wgpu::TextureView,
    _field_texs: [wgpu::Texture; 2],
    field_views: [wgpu::TextureView; 2],
    pub(crate) field_snow_bgs: [wgpu::BindGroup; 2],
    extract_bg: wgpu::BindGroup,
    combine_bgs: [wgpu::BindGroup; 2],
    pub(crate) ping: usize,
    pub(crate) needs_init: bool,
}

impl LightField {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        device: &wgpu::Device,
        tex_samp_bgl: &wgpu::BindGroupLayout,
        extract_bgl: &wgpu::BindGroupLayout,
        combine_bgl: &wgpu::BindGroupLayout,
        samp: &wgpu::Sampler,
        glow_view: &wgpu::TextureView,
        desktop_view: &wgpu::TextureView,
        w: u32,
        h: u32,
    ) -> Self {
        let fmt = wgpu::TextureFormat::Rgba16Float;
        let qw = (w / 4).max(1);
        let qh = (h / 4).max(1);
        let ew = (w / 8).max(1);
        let eh = (h / 8).max(1);
        let sw = (w / 16).max(1);
        let sh = (h / 16).max(1);

        let (qtr_tex, qtr_view) = create_target_tex(device, "lf_qtr", qw, qh, fmt);
        let qtr_bg = make_tex_bind_group(device, tex_samp_bgl, "lf_qtr_bg", &qtr_view, samp);
        let (eighth_tex, eighth_view) = create_target_tex(device, "lf_eighth", ew, eh, fmt);
        let eighth_bg = make_tex_bind_group(device, tex_samp_bgl, "lf_eighth_bg", &eighth_view, samp);
        let (sixteenth_tex, sixteenth_view) = create_target_tex(device, "lf_sixteenth", sw, sh, fmt);

        let (ft0, fv0) = create_target_tex(device, "lf_field_0", qw, qh, fmt);
        let (ft1, fv1) = create_target_tex(device, "lf_field_1", qw, qh, fmt);
        let field_snow_bgs = [
            make_tex_bind_group(device, tex_samp_bgl, "lf_snow_bg_0", &fv0, samp),
            make_tex_bind_group(device, tex_samp_bgl, "lf_snow_bg_1", &fv1, samp),
        ];

        let extract_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("lf_extract_bg"),
            layout: extract_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(glow_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(desktop_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(samp),
                },
            ],
        });

        let make_comb = |label: &str, prev_view: &wgpu::TextureView| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some(label),
                layout: combine_bgl,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&qtr_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(&eighth_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::TextureView(&sixteenth_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::TextureView(prev_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 4,
                        resource: wgpu::BindingResource::Sampler(samp),
                    },
                ],
            })
        };
        let combine_bgs = [make_comb("lf_comb_0", &fv0), make_comb("lf_comb_1", &fv1)];

        Self {
            _qtr_tex: qtr_tex,
            qtr_view,
            qtr_bg,
            _eighth_tex: eighth_tex,
            eighth_view,
            eighth_bg,
            _sixteenth_tex: sixteenth_tex,
            sixteenth_view,
            _field_texs: [ft0, ft1],
            field_views: [fv0, fv1],
            field_snow_bgs,
            extract_bg,
            combine_bgs,
            ping: 0,
            needs_init: true,
        }
    }

    pub(crate) fn update(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        uniform_bg: &wgpu::BindGroup,
        extract_pipe: &wgpu::RenderPipeline,
        down_pipe: &wgpu::RenderPipeline,
        combine_pipe: &wgpu::RenderPipeline,
    ) -> usize {
        let src_idx = self.ping;
        let dst_idx = 1 - src_idx;
        self.needs_init = false;

        run_fullscreen_pass(encoder, "lf_extract", &self.qtr_view, extract_pipe, uniform_bg, Some(&self.extract_bg));
        run_fullscreen_pass(encoder, "lf_down_8", &self.eighth_view, down_pipe, uniform_bg, Some(&self.qtr_bg));
        run_fullscreen_pass(encoder, "lf_down_16", &self.sixteenth_view, down_pipe, uniform_bg, Some(&self.eighth_bg));
        run_fullscreen_pass(encoder, "lf_combine", &self.field_views[dst_idx], combine_pipe, uniform_bg, Some(&self.combine_bgs[src_idx]));

        self.ping = dst_idx;
        dst_idx
    }

    pub(crate) fn rebuild_extract_bg(
        &mut self,
        device: &wgpu::Device,
        extract_bgl: &wgpu::BindGroupLayout,
        samp: &wgpu::Sampler,
        glow_view: &wgpu::TextureView,
        desktop_view: &wgpu::TextureView,
    ) {
        self.extract_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("lf_extract_bg"),
            layout: extract_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(glow_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(desktop_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(samp),
                },
            ],
        });
    }
}

/// Static frost and condensation noise baked into textures. The pattern depends only on
/// the pixel position and the crystal-detail setting, and recomputing it every frame was
/// most of the glass shader's cost.
/// Number of `FrostPattern` variants; the crystal bake pipeline is specialised per pattern.
pub(crate) const FROST_BAKE_PATTERNS: usize = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum PipelineTaskId {
    FrostRender,
    FrostBakeCrystals(u8),
    SnowStep,
    DriftsCompute,
    SnowScene,
    Garland,
    Preview,
    Kawase,
    LightField,
    Composite,
    FrostSim,
    FrostBakeFields,
    DriftsRender,
    WindowDriftsRender,
    Tree,
    DesktopBlit,
    SnowOverlay,
}

impl PipelineTaskId {
    fn label_ru(self) -> &'static str {
        match self {
            Self::SnowStep | Self::SnowScene | Self::SnowOverlay => "снег",
            Self::DriftsCompute | Self::DriftsRender | Self::WindowDriftsRender => "сугробы",
            Self::Garland => "гирлянда",
            Self::Tree => "ёлка",
            Self::FrostRender | Self::FrostSim | Self::FrostBakeFields | Self::FrostBakeCrystals(_) => {
                "морозное стекло"
            }
            Self::Kawase => "размытие стекла",
            Self::Preview => "превью",
            Self::LightField | Self::Composite | Self::DesktopBlit => "свет и фон",
        }
    }
}

#[derive(Default)]
struct BgCompilerState {
    queue: VecDeque<PipelineTaskId>,
    in_flight: HashSet<PipelineTaskId>,
    active_workers: usize,
    current_label: &'static str,
}

pub(crate) struct FrostNoise {
    _crystal_tex: wgpu::Texture,
    crystal_view: wgpu::TextureView,
    _field_tex: wgpu::Texture,
    field_view: wgpu::TextureView,
    /// (detail_q, scale_q, pattern_u) the textures were baked with; `None` until the first bake.
    baked_key: Option<(i32, i32, u32)>,
}

impl FrostNoise {
    /// `w` x `h` must be the size the glass shader renders at, so texels map 1:1 to pixels.
    pub(crate) fn new(device: &wgpu::Device, w: u32, h: u32) -> Self {
        let (crystal_tex, crystal_view) = create_target_tex(
            device,
            "frost_noise_crystals",
            w,
            h,
            wgpu::TextureFormat::Rgba16Float,
        );
        let (field_tex, field_view) = create_target_tex(
            device,
            "frost_noise_fields",
            w,
            h,
            wgpu::TextureFormat::Rgba8Unorm,
        );
        Self {
            _crystal_tex: crystal_tex,
            crystal_view,
            _field_tex: field_tex,
            field_view,
            baked_key: None,
        }
    }

    /// Records the bake passes if the textures are new or any crystal bake parameter changed,
    /// returning true when the noise textures are ready for `frost_render_pipeline`.
    pub(crate) fn bake_if_stale(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        shared: &OverlayShared,
        uniform_bg: &wgpu::BindGroup,
        detail: f32,
        scale: f32,
        pattern: u32,
    ) -> bool {
        let key = (
            (detail * 200.0).round() as i32,
            (scale * 200.0).round() as i32,
            pattern,
        );
        if self.baked_key == Some(key) {
            return true;
        }
        let (Some(crystals_pipe), Some(fields_pipe)) = (
            shared.frost_bake_crystals_pipeline_ready(pattern as usize),
            shared.frost_bake_fields_pipeline_ready(),
        ) else {
            return false;
        };
        run_fullscreen_pass(
            encoder,
            "frost_bake_crystals",
            &self.crystal_view,
            crystals_pipe,
            uniform_bg,
            None,
        );
        run_fullscreen_pass(
            encoder,
            "frost_bake_fields",
            &self.field_view,
            fields_pipe,
            uniform_bg,
            None,
        );
        self.baked_key = Some(key);
        true
    }
}

pub(crate) struct PreviewPipelines {
    pub(crate) preview_bg_pipeline: wgpu::RenderPipeline,
    pub(crate) preview_blit_pipeline: wgpu::RenderPipeline,
    pub(crate) preview_present_pipeline: wgpu::RenderPipeline,
    pub(crate) composite_premul_pipeline: wgpu::RenderPipeline,
}

pub(crate) struct GarlandPipelines {
    pub(crate) wire_pipeline: wgpu::RenderPipeline,
    pub(crate) bulb_pipeline: wgpu::RenderPipeline,
    pub(crate) glow_pipeline: wgpu::RenderPipeline,
}

pub(crate) struct KawasePipelines {
    pub(crate) seed_pipeline: wgpu::RenderPipeline,
    pub(crate) down_pipeline: wgpu::RenderPipeline,
    pub(crate) up_pipeline: wgpu::RenderPipeline,
}

pub(crate) struct LightFieldPipelines {
    pub(crate) extract_pipeline: wgpu::RenderPipeline,
    pub(crate) down_pipeline: wgpu::RenderPipeline,
    pub(crate) combine_pipeline: wgpu::RenderPipeline,
}

pub(crate) struct DriftComputePipelines {
    pub(crate) bins_clear_pipeline: wgpu::ComputePipeline,
    pub(crate) bins_smooth_pipeline: wgpu::ComputePipeline,
    pub(crate) ledge_update_pipeline: wgpu::ComputePipeline,
}

pub struct OverlayShared {
    device: wgpu::Device,
    trace_init: bool,
    pub format: wgpu::TextureFormat,
    pub alpha_mode: wgpu::CompositeAlphaMode,

    shader: OnceLock<wgpu::ShaderModule>,
    sim_shader: OnceLock<wgpu::ShaderModule>,

    pub(crate) uniform_bgl: wgpu::BindGroupLayout,
    pub(crate) linear_samp: wgpu::Sampler,
    pub(crate) tex_samp_bgl: wgpu::BindGroupLayout,
    pub(crate) comp_bgl: wgpu::BindGroupLayout,
    pub(crate) frost_render_bgl: wgpu::BindGroupLayout,
    pub(crate) light_extract_bgl: wgpu::BindGroupLayout,
    pub(crate) light_combine_bgl: wgpu::BindGroupLayout,
    pub(crate) sim_bgl: wgpu::BindGroupLayout,

    tex_layout: wgpu::PipelineLayout,
    tex2_layout: wgpu::PipelineLayout,
    u_only_layout: wgpu::PipelineLayout,
    comp_layout: wgpu::PipelineLayout,
    frost_render_layout: wgpu::PipelineLayout,
    light_extract_layout: wgpu::PipelineLayout,
    light_combine_layout: wgpu::PipelineLayout,
    sim_pipe_layout: wgpu::PipelineLayout,
    snow_step_pipe_layout: wgpu::PipelineLayout,

    tree_pipeline: OnceLock<wgpu::RenderPipeline>,
    drifts_pipeline: OnceLock<wgpu::RenderPipeline>,
    window_drifts_pipeline: OnceLock<wgpu::RenderPipeline>,
    garland_pipes: OnceLock<GarlandPipelines>,
    snow_scene_pipeline: OnceLock<wgpu::RenderPipeline>,
    snow_overlay_pipeline: OnceLock<wgpu::RenderPipeline>,
    composite_pipeline: OnceLock<wgpu::RenderPipeline>,
    desktop_blit_pipeline: OnceLock<wgpu::RenderPipeline>,
    kawase_pipes: OnceLock<KawasePipelines>,
    light_pipes: OnceLock<LightFieldPipelines>,
    frost_sim_pipeline: OnceLock<wgpu::RenderPipeline>,
    frost_render_pipeline: OnceLock<wgpu::RenderPipeline>,
    /// One per `FrostPattern`, indexed by `pattern as usize`, compiled lazily on first use.
    frost_bake_crystals_pipelines: [OnceLock<wgpu::RenderPipeline>; FROST_BAKE_PATTERNS],
    frost_bake_fields_pipeline: OnceLock<wgpu::RenderPipeline>,
    preview_pipes: OnceLock<PreviewPipelines>,

    snow_step_pipeline: OnceLock<wgpu::ComputePipeline>,
    drift_compute_pipes: OnceLock<DriftComputePipelines>,
    bg_compiler: Mutex<BgCompilerState>,
    pub(crate) quad_ibuf: wgpu::Buffer,
}

pub struct OverlayGpu {
    pub(crate) shared: Arc<OverlayShared>,
    pub surface: wgpu::Surface<'static>,
    pub config: wgpu::SurfaceConfiguration,

    uniform_buf: wgpu::Buffer,
    uniform_bg: wgpu::BindGroup,

    quality_div: u32,
    glow_w: u32,
    glow_h: u32,
    desktop_w: u32,
    desktop_h: u32,

    scene_tex: wgpu::Texture,
    scene_view: wgpu::TextureView,
    glow_tex: wgpu::Texture,
    glow_view: wgpu::TextureView,
    glow_read_bg: wgpu::BindGroup,
    desktop_tex: wgpu::Texture,
    desktop_view: wgpu::TextureView,
    blur_pyramid: BlurPyramid,
    light_field: LightField,
    frost_noise: FrostNoise,
    pub desktop_cap: DesktopCapturer,
    frost_masks: [wgpu::Texture; 2],
    frost_views: [wgpu::TextureView; 2],
    frost_mask_bgs: [wgpu::BindGroup; 2],
    frost_ping: usize,
    pub frost_needs_init: bool,

    bins_tex: wgpu::Texture,
    bins_view: wgpu::TextureView,
    bins_bg: wgpu::BindGroup,
    bins_width: u32,
    ledge_bins_tex: wgpu::Texture,
    ledge_bins_view: wgpu::TextureView,
    ledge_bins_bg: wgpu::BindGroup,

    tree_tex: wgpu::Texture,
    tree_view: wgpu::TextureView,
    pub(crate) tree_bg: wgpu::BindGroup,

    comp_bg: wgpu::BindGroup,
    frost_render_bgs: [wgpu::BindGroup; 2],

    // Unified WGSL Compute Physics & Bins Simulation
    sim_arena: SimGpuArena,

    wire_buf: wgpu::Buffer,
    wire_cap: usize,
    wire_count: u32,
    bulb_buf: wgpu::Buffer,
    bulb_cap: usize,
    snow_buf: wgpu::Buffer,

    // Persistent zero-allocation per-frame CPU scratch buffers
    wire_scratch: Vec<WireVert>,
    bulbs_scratch: Vec<EvaluatedBulb>,
    bulb_inst_scratch: Vec<BulbInst>,
    palette_scratch: Vec<[f32; 3]>,
}

impl std::ops::Deref for OverlayGpu {
    type Target = OverlayShared;
    fn deref(&self) -> &Self::Target {
        &self.shared
    }
}

pub struct UiGpu {
    pub surface: wgpu::Surface<'static>,
    pub config: wgpu::SurfaceConfiguration,
    pub format: wgpu::TextureFormat,
    pub renderer: egui_wgpu::Renderer,
}

fn pick_non_srgb_format(formats: &[wgpu::TextureFormat]) -> wgpu::TextureFormat {
    for &f in formats {
        if f == wgpu::TextureFormat::Bgra8Unorm || f == wgpu::TextureFormat::Rgba8Unorm {
            return f;
        }
    }
    formats.first().copied().unwrap_or(wgpu::TextureFormat::Bgra8Unorm)
}

pub(crate) fn create_target_tex(
    device: &wgpu::Device,
    label: &str,
    w: u32,
    h: u32,
    format: wgpu::TextureFormat,
) -> (wgpu::Texture, wgpu::TextureView) {
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width: w.max(1),
            height: h.max(1),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT
            | wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
    (tex, view)
}

pub(crate) fn create_1d_bins_tex(device: &wgpu::Device, bins: u32) -> (wgpu::Texture, wgpu::TextureView) {
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("snow_bins_tex"),
        size: wgpu::Extent3d {
            width: bins.max(1),
            height: 1,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_DST
            | wgpu::TextureUsages::STORAGE_BINDING,
        view_formats: &[],
    });
    let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
    (tex, view)
}

pub(crate) fn create_ledge_bins_tex(
    device: &wgpu::Device,
    bins: u32,
) -> (wgpu::Texture, wgpu::TextureView) {
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("ledge_bins_tex"),
        size: wgpu::Extent3d {
            width: bins.max(1),
            height: MAX_LEDGES as u32,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_DST
            | wgpu::TextureUsages::STORAGE_BINDING,
        view_formats: &[],
    });
    let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
    (tex, view)
}

fn create_desktop_tex(device: &wgpu::Device, w: u32, h: u32) -> (wgpu::Texture, wgpu::TextureView) {
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("desktop_cap_tex"),
        size: wgpu::Extent3d {
            width: w.max(1),
            height: h.max(1),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Bgra8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_DST
            | wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
    (tex, view)
}

fn tex_bgl_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::VERTEX_FRAGMENT | wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

fn samp_bgl_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::VERTEX_FRAGMENT | wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
        count: None,
    }
}

pub(crate) fn make_tex_bind_group(
    device: &wgpu::Device,
    bgl: &wgpu::BindGroupLayout,
    label: &str,
    view: &wgpu::TextureView,
    samp: &wgpu::Sampler,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some(label),
        layout: bgl,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(samp),
            },
        ],
    })
}

pub(crate) fn make_comp_bind_group(
    device: &wgpu::Device,
    bgl: &wgpu::BindGroupLayout,
    scene_view: &wgpu::TextureView,
    glow_view: &wgpu::TextureView,
    samp: &wgpu::Sampler,
    desktop_view: &wgpu::TextureView,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("comp_bg"),
        layout: bgl,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(scene_view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(glow_view),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::Sampler(samp),
            },
            wgpu::BindGroupEntry {
                binding: 3,
                resource: wgpu::BindingResource::TextureView(desktop_view),
            },
        ],
    })
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn make_frost_render_bgs(
    device: &wgpu::Device,
    bgl: &wgpu::BindGroupLayout,
    samp: &wgpu::Sampler,
    mask_views: [&wgpu::TextureView; 2],
    glow_view: &wgpu::TextureView,
    desktop_view: &wgpu::TextureView,
    blur_view: &wgpu::TextureView,
    scene_view: &wgpu::TextureView,
    noise: &FrostNoise,
) -> [wgpu::BindGroup; 2] {
    let build = |idx: usize, mask_v: &wgpu::TextureView| {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some(if idx == 0 {
                "frost_render_bg_0"
            } else {
                "frost_render_bg_1"
            }),
            layout: bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(mask_v),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(glow_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(samp),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(desktop_view),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::TextureView(blur_view),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: wgpu::BindingResource::TextureView(scene_view),
                },
                wgpu::BindGroupEntry {
                    binding: 6,
                    resource: wgpu::BindingResource::TextureView(&noise.crystal_view),
                },
                wgpu::BindGroupEntry {
                    binding: 7,
                    resource: wgpu::BindingResource::TextureView(&noise.field_view),
                },
            ],
        })
    };
    [build(0, mask_views[0]), build(1, mask_views[1])]
}

pub(crate) fn run_fullscreen_pass(
    encoder: &mut wgpu::CommandEncoder,
    label: &str,
    target_view: &wgpu::TextureView,
    pipeline: &wgpu::RenderPipeline,
    uniform_bg: &wgpu::BindGroup,
    group1_bg: Option<&wgpu::BindGroup>,
) {
    let mut rp = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some(label),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: target_view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                store: wgpu::StoreOp::Store,
            },
        })],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    });
    rp.set_pipeline(pipeline);
    rp.set_bind_group(0, uniform_bg, &[]);
    if let Some(bg) = group1_bg {
        rp.set_bind_group(1, bg, &[]);
    }
    rp.draw(0..3, 0..1);
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn build_frame_uniforms(
    screen_size: [f32; 2],
    time: f32,
    dt: f32,
    tree_rect: TreeRect,
    tree_enabled: bool,
    edit_mode: bool,
    accumulate: bool,
    cursor: [f32; 4],
    wipe_active: bool,
    frost_action: FrostAction,
    desktop_ready: bool,
    extra_flags: u32,
    extra_u10: [f32; 2],
    extra_u13: [u32; 2],
    drops: &[[f32; 4]; MAX_GLASS_DROPS],
    drop_prev: &[[f32; 4]; MAX_GLASS_DROPS],
    drop_count: u32,
    ledges: &[[f32; 4]; MAX_LEDGES],
    ledge_count: u32,
    drift_bounds: [f32; 4],
    garland_wind_state: [f32; 4], // [garland_wind_smooth + audio_sway, garland_wave_phase, garland_gust_phase, audio_sparkle_boost]
    settings: &Settings,
) -> FrameUniforms {
    let light_tint = settings.effective_light_tint();
    let style_f = settings.garland_style as u32 as f32;
    let blend_u = settings.glow_blend_mode as u32;
    let frost_u = settings.frost_mode as u32;
    FrameUniforms {
        u0: [screen_size[0], screen_size[1], time, dt],
        u1: [tree_rect.x, tree_rect.y, tree_rect.w, tree_rect.h],
        u2: [
            settings.tree_opacity,
            if tree_enabled { 1.0 } else { 0.0 },
            if edit_mode { 1.0 } else { 0.0 },
            if accumulate { 1.0 } else { 0.0 },
        ],
        u3: [
            settings.depth_scale,
            settings.depth_blur,
            settings.motion_blur,
            settings.snow_opacity,
        ],
        u4: [
            light_tint[0],
            light_tint[1],
            light_tint[2],
            if settings.custom_light_enabled {
                settings.scene_tint_strength
            } else {
                0.0
            },
        ],
        u5: [
            settings.scene_glow,
            settings.halo_opacity,
            settings.snow_light_reactivity,
            settings.glow_scale,
        ],
        u6: [
            settings.frost_width,
            settings.frost_opacity,
            settings.frost_crystal_detail,
            settings.frost_light_response,
        ],
        u7: cursor,
        u8: [
            settings.frost_brush_radius,
            if wipe_active { 1.0 } else { 0.0 },
            settings.frost_regrow_speed,
            style_f,
        ],
        u9_u: [
            blend_u,
            frost_u,
            frost_action as u32,
            (if settings.custom_light_enabled { 1u32 } else { 0u32 })
                | (if desktop_ready { 2u32 } else { 0u32 })
                | (if settings.snow_screen_light_enabled { 4u32 } else { 0u32 })
                | (if settings.snow_shadow_enabled { 8u32 } else { 0u32 })
                | (if settings.garland_bulb_3d_volume { 32u32 } else { 0u32 })
                | (if settings.garland_pendulum_tilt { 64u32 } else { 0u32 })
                | (if settings.garland_cursor_react { 128u32 } else { 0u32 })
                | (if settings.cursor_light_enabled { 256u32 } else { 0u32 })
                | (if settings.garland_wire_braided { 1024u32 } else { 0u32 })
                | (if settings.bokeh_cats_eye { 2048u32 } else { 0u32 })
                | (if settings.snow_3d_volume { 4096u32 } else { 0u32 })
                | (if settings.snow_natural_mix { 8192u32 } else { 0u32 })
                | (if settings.snow_air_perspective { 16384u32 } else { 0u32 })
                | extra_flags,
        ],
        u10: [settings.frost_blur, settings.frost_refract, extra_u10[0], extra_u10[1]],
        u11: [
            settings.snow_screen_light_strength,
            settings.snow_screen_light_threshold,
            settings.snow_shadow_darken,
            settings.snow_shadow_fade,
        ],
        u12: [
            settings.frost_prism_strength,
            settings.frost_drips_amount,
            if settings.snow_window_ledges { 1.0 } else { 0.0 },
            if settings.frost_drips_enabled { 1.0 } else { 0.0 },
        ],
        u13_u: [drop_count, ledge_count, extra_u13[0], extra_u13[1]],
        u14: [
            settings.cond_width,
            settings.cond_opacity,
            settings.cond_blur,
            settings.cond_refract,
        ],
        u15: [
            settings.cond_beads,
            settings.cond_light_response,
            settings.garland_wind_sway,
            garland_wind_state[0],
        ],
        u16: drift_bounds,
        u17: [
            settings.garland_bulb_scale,
            settings.lens_flare_strength,
            settings.lens_flare_scale,
            settings.lens_flare_angle.to_radians(),
        ],
        u18: [
            match settings.garland_wire_style {
                WireStyle::Normal => 1.0,
                WireStyle::Thin => 0.58,
                WireStyle::Hidden => {
                    if matches!(
                        settings.garland_style,
                        GarlandStyle::LedStrip | GarlandStyle::NeonTube
                    ) {
                        0.72
                    } else {
                        0.0
                    }
                }
            },
            settings.cursor_light_radius,
            settings.cursor_light_strength,
            settings.lens_flare_style as u32 as f32,
        ],
        u19: [
            settings.garland_wire_material as u32 as f32,
            settings.garland_wire_twist_density,
            settings.bokeh_ring_strength,
            settings.bokeh_chromatic_fringe,
        ],
        u20: [
            settings.bokeh_shape as u32 as f32,
            settings.focus_plane as u32 as f32,
            settings.motion_blur_style as u32 as f32,
            settings.snow_ice_core,
        ],
        u21: [
            settings.snow_crystal_twinkle,
            garland_wind_state[1],
            garland_wind_state[2],
            garland_wind_state[3],
        ],
        u22: [
            settings.garland_wire_color[0],
            settings.garland_wire_color[1],
            settings.garland_wire_color[2],
            if settings.garland_wire_custom_color_enabled {
                1.0
            } else {
                0.0
            },
        ],
        u23: [
            settings.frost_pattern as u32 as f32,
            settings.frost_crystal_scale,
            settings.cond_style as u32 as f32,
            settings.cond_drop_scale,
        ],
        u24: [
            settings.lens_flare_sharpness,
            settings.lens_flare_chroma,
            settings.lens_flare_ghosts,
            settings.lens_flare_shimmer,
        ],
        u25: [
            settings.lens_flare_threshold,
            settings.cond_glare_strength,
            settings.frost_blend_mode as u32 as f32,
            0.0,
        ],
        drops: *drops,
        drop_prev: *drop_prev,
        ledges: *ledges,
        garland_pluck_pos: [[0.0; 4]; MAX_GARLAND_PLUCKS],
        garland_pluck_imp: [[0.0; 4]; MAX_GARLAND_PLUCKS],
    }
}

pub(crate) fn encode_wire_verts_into(
    segments: &[WireSegment],
    settings: &Settings,
    out: &mut Vec<WireVert>,
) {
    out.clear();
    out.reserve(segments.len() * 6);
    let bulb_s = settings.garland_bulb_scale.clamp(0.55, 2.0);
    let thick_k = match settings.garland_wire_style {
        WireStyle::Normal => 1.0,
        WireStyle::Thin => 0.68,
        WireStyle::Hidden => 0.78,
    };
    let is_ribbon = matches!(
        settings.garland_style,
        GarlandStyle::LedStrip | GarlandStyle::NeonTube
    );
    let braided_cable = settings.garland_wire_braided && !is_ribbon;
    let main_half_w = match settings.garland_style {
        GarlandStyle::NeonTube => 5.6 * bulb_s.clamp(0.70, 1.75) * thick_k,
        GarlandStyle::LedStrip => 3.7 * bulb_s.clamp(0.70, 1.75) * thick_k,
        _ => {
            let base = match settings.garland_wire_material {
                WireMaterial::MicroLeads | WireMaterial::Copper => 1.25 * thick_k,
                WireMaterial::Translucent => 1.75 * thick_k,
                _ => 1.70 * thick_k,
            };
            if braided_cable {
                base * 1.34
            } else {
                base
            }
        }
    };
    let drop_half_w = {
        let base = match settings.garland_wire_material {
            WireMaterial::MicroLeads | WireMaterial::Copper => 0.90 * thick_k,
            _ => 1.15 * thick_k,
        };
        if braided_cable {
            base * 1.10
        } else {
            base
        }
    };

    let seg_normal = |s: &WireSegment| -> Option<(f32, f32)> {
        let dx = s.x1 - s.x0;
        let dy = s.y1 - s.y0;
        let len = (dx * dx + dy * dy).sqrt();
        if len < 0.2 {
            None
        } else {
            Some((-dy / len, dx / len))
        }
    };
    let connected = |a: &WireSegment, b: &WireSegment| -> bool {
        !a.is_drop
            && !b.is_drop
            && (a.x1 - b.x0).abs() < 0.05
            && (a.y1 - b.y0).abs() < 0.05
    };
    let miter = |n_a: (f32, f32), n_b: (f32, f32), hw: f32| -> (f32, f32) {
        let mx = n_a.0 + n_b.0;
        let my = n_a.1 + n_b.1;
        let mlen = (mx * mx + my * my).sqrt();
        if mlen < 0.05 {
            return (n_a.0 * hw, n_a.1 * hw);
        }
        let ux = mx / mlen;
        let uy = my / mlen;
        let dot = (ux * n_a.0 + uy * n_a.1).max(0.65);
        let scale = (hw / dot).min(hw * 1.45);
        (ux * scale, uy * scale)
    };

    let mut cur_arc = 0.0f32;
    for (i, seg) in segments.iter().enumerate() {
        let Some(n_cur) = seg_normal(seg) else {
            continue;
        };
        let prev_connected = i > 0 && connected(&segments[i - 1], seg);
        if !prev_connected {
            cur_arc = 0.0;
        }
        let seg_len = (seg.x1 - seg.x0).hypot(seg.y1 - seg.y0);
        let arc0 = cur_arc;
        let arc1 = cur_arc + seg_len;
        cur_arc = arc1;

        let hw = if seg.is_drop { drop_half_w } else { main_half_w };
        let (nx0, ny0) = if prev_connected {
            if let Some(n_prev) = seg_normal(&segments[i - 1]) {
                miter(n_prev, n_cur, hw)
            } else {
                (n_cur.0 * hw, n_cur.1 * hw)
            }
        } else {
            (n_cur.0 * hw, n_cur.1 * hw)
        };
        let (nx1, ny1) = if i + 1 < segments.len() && connected(seg, &segments[i + 1]) {
            if let Some(n_next) = seg_normal(&segments[i + 1]) {
                miter(n_cur, n_next, hw)
            } else {
                (n_cur.0 * hw, n_cur.1 * hw)
            }
        } else {
            (n_cur.0 * hw, n_cur.1 * hw)
        };

        let kf = if seg.is_drop { 1.0 } else { 0.0 };
        let v00 = WireVert {
            pos: [seg.x0 - nx0, seg.y0 - ny0],
            edge: -1.0,
            sway: seg.w0,
            kind_f: kf,
            arc_px: arc0,
        };
        let v01 = WireVert {
            pos: [seg.x0 + nx0, seg.y0 + ny0],
            edge: 1.0,
            sway: seg.w0,
            kind_f: kf,
            arc_px: arc0,
        };
        let v10 = WireVert {
            pos: [seg.x1 - nx1, seg.y1 - ny1],
            edge: -1.0,
            sway: seg.w1,
            kind_f: kf,
            arc_px: arc1,
        };
        let v11 = WireVert {
            pos: [seg.x1 + nx1, seg.y1 + ny1],
            edge: 1.0,
            sway: seg.w1,
            kind_f: kf,
            arc_px: arc1,
        };
        out.extend_from_slice(&[v00, v01, v10, v01, v11, v10]);
    }
}

pub(crate) fn upload_vertex_slice<T: bytemuck::Pod>(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    label: &str,
    buf: &mut wgpu::Buffer,
    cap: &mut usize,
    data: &[T],
) {
    if data.len() > *cap {
        *cap = data.len().next_power_of_two();
        *buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(label),
            size: (*cap * std::mem::size_of::<T>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
    }
    if !data.is_empty() {
        queue.write_buffer(buf, 0, bytemuck::cast_slice(data));
    }
}

pub(crate) fn upload_snow_bins(
    queue: &wgpu::Queue,
    bins_tex: &wgpu::Texture,
    bins_width: u32,
    bins: &[f32],
) {
    if bins.is_empty() || bins_width == 0 {
        return;
    }
    let mut rgba_bins = vec![0u8; (bins_width as usize) * 4];
    let copy_len = (bins_width as usize).min(bins.len());
    for i in 0..copy_len {
        let norm = (bins[i] / 120.0).clamp(0.0, 1.0);
        let byte = (norm * 255.0).round() as u8;
        rgba_bins[i * 4] = byte;
        rgba_bins[i * 4 + 3] = 255;
    }
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: bins_tex,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        &rgba_bins,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(bins_width * 4),
            rows_per_image: Some(1),
        },
        wgpu::Extent3d {
            width: bins_width,
            height: 1,
            depth_or_array_layers: 1,
        },
    );
}

pub(crate) fn upload_ledge_bins_row(
    queue: &wgpu::Queue,
    ledge_bins_tex: &wgpu::Texture,
    bins_width: u32,
    row: u32,
    bins: &[f32],
) {
    if bins_width == 0 || (row as usize) >= MAX_LEDGES {
        return;
    }
    let mut rgba_bins = vec![0u8; (bins_width as usize) * 4];
    let copy_len = (bins_width as usize).min(bins.len());
    for i in 0..copy_len {
        let norm = (bins[i] / 32.0).clamp(0.0, 1.0);
        let byte = (norm * 255.0).round() as u8;
        rgba_bins[i * 4] = byte;
        rgba_bins[i * 4 + 3] = 255;
    }
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: ledge_bins_tex,
            mip_level: 0,
            origin: wgpu::Origin3d { x: 0, y: row, z: 0 },
            aspect: wgpu::TextureAspect::All,
        },
        &rgba_bins,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(bins_width * 4),
            rows_per_image: Some(1),
        },
        wgpu::Extent3d {
            width: bins_width,
            height: 1,
            depth_or_array_layers: 1,
        },
    );
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn run_frost_sim_step(
    encoder: &mut wgpu::CommandEncoder,
    frost_views: &[wgpu::TextureView; 2],
    frost_mask_bgs: &[wgpu::BindGroup; 2],
    frost_ping: &mut usize,
    sim_pipe: &wgpu::RenderPipeline,
    uniform_bg: &wgpu::BindGroup,
    run: bool,
) -> usize {
    if !run {
        return *frost_ping;
    }
    let src_idx = *frost_ping;
    let dst_idx = 1 - src_idx;
    {
        let mut rp = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("frost_sim_pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &frost_views[dst_idx],
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        rp.set_pipeline(sim_pipe);
        rp.set_bind_group(0, uniform_bg, &[]);
        rp.set_bind_group(1, &frost_mask_bgs[src_idx], &[]);
        rp.draw(0..3, 0..1);
    }
    *frost_ping = dst_idx;
    dst_idx
}

pub(crate) fn run_blur_pyramid(
    encoder: &mut wgpu::CommandEncoder,
    pyramid: &BlurPyramid,
    uniform_bg: &wgpu::BindGroup,
    comp_bg: &wgpu::BindGroup,
    seed_pipe: &wgpu::RenderPipeline,
    down_pipe: &wgpu::RenderPipeline,
    up_pipe: &wgpu::RenderPipeline,
) {
    run_fullscreen_pass(encoder, "kawase_seed", &pyramid.half.view, seed_pipe, uniform_bg, Some(comp_bg));
    run_fullscreen_pass(encoder, "kawase_down_1", &pyramid.quarter.view, down_pipe, uniform_bg, Some(&pyramid.half.bg));
    run_fullscreen_pass(encoder, "kawase_down_2", &pyramid.eighth.view, down_pipe, uniform_bg, Some(&pyramid.quarter.bg));
    run_fullscreen_pass(encoder, "kawase_up_1", &pyramid.quarter.view, up_pipe, uniform_bg, Some(&pyramid.eighth.bg));
    run_fullscreen_pass(encoder, "kawase_up_2", &pyramid.half.view, up_pipe, uniform_bg, Some(&pyramid.quarter.bg));
}

#[allow(clippy::too_many_arguments)]
fn create_sim_bind_groups(
    device: &wgpu::Device,
    sim_bgl: &wgpu::BindGroupLayout,
    uniform_buf: &wgpu::Buffer,
    state_buf: &wgpu::Buffer,
    snow_buf: &wgpu::Buffer,
    bins_accum_buf: &wgpu::Buffer,
    bins_state_bufs: [&wgpu::Buffer; 2],
    bins_view: &wgpu::TextureView,
    ledge_bins_accum_buf: &wgpu::Buffer,
    ledge_bins_state_bufs: [&wgpu::Buffer; 2],
    ledge_bins_view: &wgpu::TextureView,
) -> [wgpu::BindGroup; 2] {
    let make_bg = |label: &str,
                   in_buf: &wgpu::Buffer,
                   out_buf: &wgpu::Buffer,
                   l_in_buf: &wgpu::Buffer,
                   l_out_buf: &wgpu::Buffer| {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some(label),
            layout: sim_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniform_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: state_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: snow_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: bins_accum_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: in_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: out_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 6,
                    resource: wgpu::BindingResource::TextureView(bins_view),
                },
                wgpu::BindGroupEntry {
                    binding: 7,
                    resource: ledge_bins_accum_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 8,
                    resource: l_in_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 9,
                    resource: l_out_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 10,
                    resource: wgpu::BindingResource::TextureView(ledge_bins_view),
                },
            ],
        })
    };
    [
        make_bg(
            "sim_bg_0",
            bins_state_bufs[0],
            bins_state_bufs[1],
            ledge_bins_state_bufs[0],
            ledge_bins_state_bufs[1],
        ),
        make_bg(
            "sim_bg_1",
            bins_state_bufs[1],
            bins_state_bufs[0],
            ledge_bins_state_bufs[1],
            ledge_bins_state_bufs[0],
        ),
    ]
}

pub(crate) struct SimStepOutput {
    pub layer_counts: [u32; 4],
    pub cascade_any: bool,
}

pub(crate) struct SimGpuArena {
    pub bins_width: u32,
    sim_uniform_buf: wgpu::Buffer,
    sim_state_buf: wgpu::Buffer,
    bins_accum_buf: wgpu::Buffer,
    bins_state_bufs: [wgpu::Buffer; 2],
    ledge_bins_accum_buf: wgpu::Buffer,
    ledge_bins_state_bufs: [wgpu::Buffer; 2],
    sim_bgs: [wgpu::BindGroup; 2],
    sim_ping: usize,
    cascade_timer: f32,
    prev_ledge_count: u32,
    last_sim_size: (u32, u32),
}

impl SimGpuArena {
    fn alloc_bins_buffers(
        device: &wgpu::Device,
        bins_width: u32,
    ) -> (
        wgpu::Buffer,
        [wgpu::Buffer; 2],
        wgpu::Buffer,
        [wgpu::Buffer; 2],
    ) {
        let bins_buf_size = ((bins_width as usize) * std::mem::size_of::<f32>()).max(16) as u64;
        let bins_accum_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("bins_accum_buf"),
            size: bins_buf_size,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bins_state_bufs = [
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("bins_state_0"),
                size: bins_buf_size,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("bins_state_1"),
                size: bins_buf_size,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
        ];

        let ledge_accum_size =
            ((MAX_LEDGES * (bins_width as usize) + 1) * std::mem::size_of::<u32>()).max(16) as u64;
        let ledge_bins_size =
            ((MAX_LEDGES * (bins_width as usize)) * std::mem::size_of::<f32>()).max(16) as u64;
        let ledge_bins_accum_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("ledge_bins_accum_buf"),
            size: ledge_accum_size,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let ledge_bins_state_bufs = [
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("ledge_bins_state_0"),
                size: ledge_bins_size,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("ledge_bins_state_1"),
                size: ledge_bins_size,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
        ];
        (
            bins_accum_buf,
            bins_state_bufs,
            ledge_bins_accum_buf,
            ledge_bins_state_bufs,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn new(
        device: &wgpu::Device,
        sim_bgl: &wgpu::BindGroupLayout,
        snow_buf: &wgpu::Buffer,
        bins_view: &wgpu::TextureView,
        ledge_bins_view: &wgpu::TextureView,
        bins_width: u32,
        w: u32,
        h: u32,
    ) -> Self {
        let zero_sim_u = SimUniforms {
            s0: [w as f32, h as f32, 0.0, 0.016],
            s2: [-5000.0; 4],
            s3: [bins_width as f32, (w as f32) / (bins_width.max(1) as f32), 1.0, 0.0],
            s6: [0.0, 0.0, 1.0, 0.0],
            s7: [1e9, -1e9, 0.0, 0.0],
            s9: [0.0, 0.0, w as f32, h as f32],
            ..bytemuck::Zeroable::zeroed()
        };
        let sim_uniform_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("sim_uniform_buf"),
            contents: bytemuck::bytes_of(&zero_sim_u),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let initial_states = build_initial_gpu_states(w as f32, h as f32);
        let sim_state_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("sim_state_buf"),
            contents: bytemuck::cast_slice(&initial_states),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        });
        let (bins_accum_buf, bins_state_bufs, ledge_bins_accum_buf, ledge_bins_state_bufs) =
            Self::alloc_bins_buffers(device, bins_width);
        let sim_bgs = create_sim_bind_groups(
            device,
            sim_bgl,
            &sim_uniform_buf,
            &sim_state_buf,
            snow_buf,
            &bins_accum_buf,
            [&bins_state_bufs[0], &bins_state_bufs[1]],
            bins_view,
            &ledge_bins_accum_buf,
            [&ledge_bins_state_bufs[0], &ledge_bins_state_bufs[1]],
            ledge_bins_view,
        );
        Self {
            bins_width,
            sim_uniform_buf,
            sim_state_buf,
            bins_accum_buf,
            bins_state_bufs,
            ledge_bins_accum_buf,
            ledge_bins_state_bufs,
            sim_bgs,
            sim_ping: 0,
            cascade_timer: 0.0,
            prev_ledge_count: 0,
            last_sim_size: (w, h),
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn resize(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        sim_bgl: &wgpu::BindGroupLayout,
        snow_buf: &wgpu::Buffer,
        bins_view: &wgpu::TextureView,
        ledge_bins_view: &wgpu::TextureView,
        bins_width: u32,
        w: u32,
        h: u32,
    ) {
        let need_reseed_snow = (self.last_sim_size.0 as i32 - w as i32).abs() > 2
            || (self.last_sim_size.1 as i32 - h as i32).abs() > 2;
        if need_reseed_snow {
            self.last_sim_size = (w, h);
            let reseeded = build_initial_gpu_states(w as f32, h as f32);
            queue.write_buffer(&self.sim_state_buf, 0, bytemuck::cast_slice(&reseeded));
        }
        self.bins_width = bins_width.max(4);
        let (bins_accum_buf, bins_state_bufs, ledge_bins_accum_buf, ledge_bins_state_bufs) =
            Self::alloc_bins_buffers(device, self.bins_width);
        self.bins_accum_buf = bins_accum_buf;
        self.bins_state_bufs = bins_state_bufs;
        self.ledge_bins_accum_buf = ledge_bins_accum_buf;
        self.ledge_bins_state_bufs = ledge_bins_state_bufs;
        self.sim_bgs = create_sim_bind_groups(
            device,
            sim_bgl,
            &self.sim_uniform_buf,
            &self.sim_state_buf,
            snow_buf,
            &self.bins_accum_buf,
            [&self.bins_state_bufs[0], &self.bins_state_bufs[1]],
            bins_view,
            &self.ledge_bins_accum_buf,
            [&self.ledge_bins_state_bufs[0], &self.ledge_bins_state_bufs[1]],
            ledge_bins_view,
        );
        self.sim_ping = 0;
        self.cascade_timer = 0.0;
    }

    pub fn reseed_snow(&self, queue: &wgpu::Queue, w: u32, h: u32) {
        let reseeded = build_initial_gpu_states(w as f32, h as f32);
        queue.write_buffer(&self.sim_state_buf, 0, bytemuck::cast_slice(&reseeded));
    }

    pub fn seed_drifts(
        &self,
        queue: &wgpu::Queue,
        bins_tex: &wgpu::Texture,
        ledge_bins_tex: &wgpu::Texture,
        bottom_bins: &[f32],
        ledge0_bins: &[f32],
    ) {
        let n = (self.bins_width as usize).min(bottom_bins.len());
        if n > 0 {
            let slice = &bottom_bins[..n];
            queue.write_buffer(&self.bins_state_bufs[0], 0, bytemuck::cast_slice(slice));
            queue.write_buffer(&self.bins_state_bufs[1], 0, bytemuck::cast_slice(slice));
            upload_snow_bins(queue, bins_tex, self.bins_width, slice);
        }
        let ln = (self.bins_width as usize).min(ledge0_bins.len());
        if ln > 0 {
            let lslice = &ledge0_bins[..ln];
            queue.write_buffer(&self.ledge_bins_state_bufs[0], 0, bytemuck::cast_slice(lslice));
            queue.write_buffer(&self.ledge_bins_state_bufs[1], 0, bytemuck::cast_slice(lslice));
            upload_ledge_bins_row(queue, ledge_bins_tex, self.bins_width, 0, lslice);
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn step(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        queue: &wgpu::Queue,
        shared: &OverlayShared,
        active_light_bg: &wgpu::BindGroup,
        sim: &mut Simulation,
        settings: &Settings,
        time: f32,
        dt: f32,
        paused: bool,
        edit_mode: bool,
    ) -> SimStepOutput {
        let layer_counts = layer_counts_for_amount(settings.snow_amount, settings.snow_enabled);
        let total_active_snow: u32 = layer_counts.iter().sum();
        let melt_now = std::mem::take(&mut sim.melt_pending);
        let clear_ledges = std::mem::take(&mut sim.clear_ledges_pending);
        let (wake_pos, wake_vel, wake_count) = sim.pack_wake_arrays();
        let (vortex_pos, vortex_meta, vortex_count) = sim.pack_vortex_arrays();
        let squall_u = sim.pack_squall_uniform();
        let (shockwave, shockwave_count) = sim.pack_shockwave_arrays();
        let eff_wind = sim.effective_wind(settings);
        let (ledge_rect, ledge_motion, ledge_count) = sim.pack_ledge_compute_arrays();
        let mut ledge_min_y = 1e9f32;
        let mut ledge_max_y = -1e9f32;
        for lr in &ledge_rect[..(ledge_count as usize).min(MAX_LEDGES)] {
            if (lr[3] + 0.5) as u32 == 1 && lr[2] > lr[0] {
                ledge_min_y = ledge_min_y.min(lr[1] - 64.0);
                ledge_max_y = ledge_max_y.max(lr[1] + 26.0);
            }
        }
        let drift_bounds = sim.drift_bounds(settings);
        let cursor_speed_sq = sim.cursor_vx * sim.cursor_vx + sim.cursor_vy * sim.cursor_vy;
        let brush_spd_min = if settings.cursor_drift_brush { 22.0 } else { 140.0 };
        let fast_cursor_spray = settings.mouse_interaction
            && settings.cursor_drift_brush
            && !edit_mode
            && cursor_speed_sq > brush_spd_min * brush_spd_min
            && ((settings.accumulate
                && sim.cursor_x >= drift_bounds[0] - 80.0
                && sim.cursor_x <= drift_bounds[2] + 80.0
                && sim.cursor_y >= drift_bounds[3] - 160.0
                && sim.cursor_y <= drift_bounds[3] + 28.0)
                || (settings.snow_window_ledges
                    && ledge_count > 0
                    && sim.cursor_y >= ledge_min_y
                    && sim.cursor_y <= ledge_max_y));
        let drift_disturbed = sim.has_active_drift_disturbance()
            && (settings.accumulate || (settings.snow_window_ledges && ledge_count > 0));
        let has_shed_or_lost = (0..MAX_LEDGES)
            .any(|i| ledge_rect[i][3] >= 2.5 || ledge_motion[i][3] > 0.005);
        if !paused
            && settings.snow_enabled
            && (has_shed_or_lost || fast_cursor_spray || drift_disturbed)
        {
            self.cascade_timer = 6.6;
        } else if !paused && settings.snow_enabled {
            self.cascade_timer = (self.cascade_timer - dt).max(0.0);
        } else if !settings.snow_enabled {
            self.cascade_timer = 0.0;
        }

        let cascade_active = settings.snow_enabled && !paused && self.cascade_timer > 0.0;
        let cascade_any = settings.snow_enabled && self.cascade_timer > 0.0;
        let clear_ledge_slots = if clear_ledges || melt_now {
            MAX_LEDGES as u32
        } else {
            ledge_count.max(self.prev_ledge_count).min(MAX_LEDGES as u32)
        };
        let ledge_dispatch_y = if clear_ledges || melt_now {
            MAX_LEDGES as u32
        } else {
            clear_ledge_slots.max(1)
        };
        self.prev_ledge_count = ledge_count;

        let sim_flags = (if settings.snow_enabled { 1u32 } else { 0 })
            | (if settings.accumulate { 2u32 } else { 0 })
            | (if settings.mouse_interaction { 4u32 } else { 0 })
            | (if edit_mode { 8u32 } else { 0 })
            | (if settings.physics_detail == PhysicsDetail::Detailed { 16u32 } else { 0 })
            | (if melt_now { 32u32 } else { 0 })
            | (if paused { 64u32 } else { 0 })
            | (if settings.snow_window_ledges { 128u32 } else { 0 })
            | (if clear_ledges { 256u32 } else { 0 })
            | (if settings.wind_gusts_enabled { 512u32 } else { 0 })
            | (if settings.snow_vortices_enabled || vortex_count > 0 { 1024u32 } else { 0 })
            | (if settings.snow_squalls_enabled { 2048u32 } else { 0 })
            | (if settings.snow_calm_pockets_enabled { 4096u32 } else { 0 })
            | (if settings.snow_thermal_updraft_enabled { 8192u32 } else { 0 })
            | (if settings.cursor_drift_brush { 16384u32 } else { 0 });
        let audio_bounce = if settings.audio_react_enabled
            && settings.audio_react_snow
            && sim.audio.active
        {
            sim.audio_bounce_env.clamp(0.0, 1.5)
        } else {
            0.0
        };
        let eff_vortex_strength = if settings.snow_vortices_enabled {
            settings.snow_vortex_strength
        } else {
            settings.snow_vortex_strength.max(0.85)
        };
        let sim_uniforms = SimUniforms {
            s0: [sim.width, sim.height, time, if paused { 0.0 } else { dt }],
            s1: [eff_wind, settings.turbulence, settings.snow_speed, settings.mouse_radius],
            s2: [sim.cursor_x, sim.cursor_y, sim.prev_cursor_x, sim.prev_cursor_y],
            s3: [self.bins_width as f32, sim.bin_width, settings.depth_scale, wake_count as f32],
            s4_u: layer_counts,
            s5_u: [0, settings.flake_shape as u32, sim_flags, ledge_count],
            s6: [
                sim.cursor_vx,
                sim.cursor_vy,
                if settings.physics_detail == PhysicsDetail::Detailed { 1.0 } else { 0.65 },
                if cascade_any { 1.0 } else { 0.0 },
            ],
            s7: [ledge_min_y, ledge_max_y, clear_ledge_slots as f32, 0.0],
            s8: [
                settings.wind_gust_strength,
                settings.wind_updraft_strength,
                settings.wind_depth_shear,
                settings.snow_thermal_strength,
            ],
            s9: drift_bounds,
            wake_pos,
            wake_vel,
            ledge_rect,
            ledge_motion,
            s10: squall_u,
            s11: [
                settings.cursor_snow_mode as u32 as f32,
                eff_vortex_strength,
                vortex_count as f32,
                shockwave_count as f32,
            ],
            vortex_pos,
            vortex_meta,
            shockwave,
            s12: [
                sim.wind_adv_x,
                sim.gust_adv_x,
                (eff_wind / 18.0).clamp(-1.0, 1.0),
                audio_bounce,
            ],
            s13: [
                sim.wind_z_smooth,
                settings.wind_z_radial.clamp(0.0, 1.5),
                settings.wind_z_center_x.clamp(0.10, 0.90),
                settings.wind_z_center_y.clamp(0.10, 0.90),
            ],
        };
        queue.write_buffer(&self.sim_uniform_buf, 0, bytemuck::bytes_of(&sim_uniforms));

        let sim_bg = &self.sim_bgs[self.sim_ping];
        let run_bins = settings.accumulate || melt_now;
        let run_ledges =
            settings.snow_window_ledges || clear_ledges || melt_now || has_shed_or_lost;
        let run_snow =
            settings.snow_enabled && (total_active_snow > 0 || cascade_active || cascade_any);
        let drift_pipes_ready = if run_bins || run_ledges {
            shared.drift_compute_pipes_ready()
        } else {
            None
        };
        if let Some(drift_pipes) = drift_pipes_ready {
            let clear_count = clear_ledge_slots.max(1) * self.bins_width;
            let mut cp = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("bins_clear_pass"),
                timestamp_writes: None,
            });
            cp.set_pipeline(&drift_pipes.bins_clear_pipeline);
            cp.set_bind_group(0, sim_bg, &[]);
            cp.dispatch_workgroups(clear_count.div_ceil(64), 1, 1);
        }
        if run_snow {
            let dispatch_threads = if cascade_any {
                total_active_snow + (CASCADE_CAP as u32)
            } else {
                total_active_snow
            };
            if dispatch_threads > 0 {
                if let Some(snow_pipe) = shared.snow_step_pipeline_ready() {
                    let mut cp = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                        label: Some("snow_step_pass"),
                        timestamp_writes: None,
                    });
                    cp.set_pipeline(snow_pipe);
                    cp.set_bind_group(0, sim_bg, &[]);
                    cp.set_bind_group(1, active_light_bg, &[]);
                    cp.dispatch_workgroups(dispatch_threads.div_ceil(64), 1, 1);
                }
            }
        }
        if let Some(drift_pipes) = drift_pipes_ready {
            if run_bins {
                let mut cp = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("bins_smooth_pass"),
                    timestamp_writes: None,
                });
                cp.set_pipeline(&drift_pipes.bins_smooth_pipeline);
                cp.set_bind_group(0, sim_bg, &[]);
                cp.dispatch_workgroups(self.bins_width.div_ceil(64), 1, 1);
            }
            if run_ledges {
                let mut cp = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("ledge_update_pass"),
                    timestamp_writes: None,
                });
                cp.set_pipeline(&drift_pipes.ledge_update_pipeline);
                cp.set_bind_group(0, sim_bg, &[]);
                cp.dispatch_workgroups(self.bins_width.div_ceil(64), ledge_dispatch_y, 1);
                if !paused {
                    sim.consume_ledge_frame_deltas();
                }
            }
            self.sim_ping = 1 - self.sim_ping;
        }

        SimStepOutput {
            layer_counts,
            cascade_any,
        }
    }
}

impl GpuContext {
    pub fn new(
        overlay_window: Arc<Window>,
        ui_window: Arc<Window>,
        initial_tree: &TreeImageData,
        initial_bins: usize,
        initial_quality: RenderQuality,
        initial_monitor_rect: (i32, i32, u32, u32),
        trace_init: bool,
    ) -> Self {
        let t0 = Instant::now();
        let trace = |step: &str| {
            if trace_init {
                eprintln!("[verify] gpu: {} (+{} ms)", step, t0.elapsed().as_millis());
            }
        };

        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::DX12,
            flags: wgpu::InstanceFlags::from_build_config(),
            memory_budget_thresholds: wgpu::MemoryBudgetThresholds::default(),
            backend_options: wgpu::BackendOptions {
                dx12: wgpu::Dx12BackendOptions {
                    presentation_system: wgpu::Dx12SwapchainKind::DxgiFromVisual,
                    ..Default::default()
                },
                ..Default::default()
            },
            display: None,
        });
        trace("1/7 instance created (DX12 DxgiFromVisual)");

        let overlay_surface = instance
            .create_surface(overlay_window.clone())
            .expect("create overlay wgpu surface");
        trace("2/7 overlay surface created");

        let adapter = block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::LowPower,
            force_fallback_adapter: false,
            compatible_surface: Some(&overlay_surface),
            apply_limit_buckets: false,
        }))
        .expect("find DX12 GPU adapter");
        let adapter_info_cache = adapter.get_info();
        if trace_init {
            eprintln!(
                "[verify] gpu: 3/7 adapter ready: {} ({:?}, {:?}) (+{} ms)",
                adapter_info_cache.name,
                adapter_info_cache.backend,
                adapter_info_cache.device_type,
                t0.elapsed().as_millis()
            );
        }

        let (device, queue) = block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("winter_snow_device"),
            required_features: wgpu::Features::empty(),
            required_limits: wgpu::Limits::default(),
            experimental_features: wgpu::ExperimentalFeatures::default(),
            memory_hints: wgpu::MemoryHints::MemoryUsage,
            trace: wgpu::Trace::Off,
        }))
        .expect("request wgpu device");
        trace("4/7 device & queue created");

        let (ov_config, ov_format, ov_alpha, ov_present) = configure_transparent_surface_on(
            &adapter,
            &device,
            &overlay_surface,
            overlay_window.inner_size(),
            None,
        );
        if trace_init {
            eprintln!(
                "[verify] gpu: 5/7 overlay surface configured ({}x{}, {:?}, {:?}, {:?}) (+{} ms)",
                ov_config.width,
                ov_config.height,
                ov_format,
                ov_alpha,
                ov_present,
                t0.elapsed().as_millis()
            );
        }

        let ui = create_egui_surface(&instance, &adapter, &device, ui_window, ov_present);
        trace("6/7 ui surface & egui renderer ready");

        let shared = Arc::new(OverlayShared::new(&device, ov_format, ov_alpha, trace_init));
        let overlay = OverlayGpu::new_from_shared(
            &device,
            &queue,
            shared,
            overlay_surface,
            ov_config,
            initial_monitor_rect,
            initial_tree,
            initial_bins,
            initial_quality,
        );
        trace("7/7 overlay shared & textures ready (lazy pipelines)");

        Self {
            instance,
            adapter,
            adapter_info_cache,
            device,
            queue,
            overlay,
            ui,
        }
    }

    pub fn create_overlay_gpu(
        &self,
        window: Arc<Window>,
        initial_tree: &TreeImageData,
        initial_bins: usize,
        initial_quality: RenderQuality,
        monitor_rect: (i32, i32, u32, u32),
    ) -> OverlayGpu {
        let surface = self
            .instance
            .create_surface(window.clone())
            .expect("create secondary overlay surface");
        let (config, _, _, _) = configure_transparent_surface_on(
            &self.adapter,
            &self.device,
            &surface,
            window.inner_size(),
            Some(self.overlay.shared.format),
        );
        OverlayGpu::new_from_shared(
            &self.device,
            &self.queue,
            Arc::clone(&self.overlay.shared),
            surface,
            config,
            monitor_rect,
            initial_tree,
            initial_bins,
            initial_quality,
        )
    }

    pub fn create_preview_surface(
        &self,
        window: Arc<Window>,
    ) -> (wgpu::Surface<'static>, wgpu::SurfaceConfiguration) {
        configure_opaque_surface(
            &self.instance,
            &self.adapter,
            &self.device,
            window,
            Some(self.overlay.format),
            self.ui.config.present_mode,
        )
    }

    pub fn resize_ui(&mut self, w: u32, h: u32) {
        self.ui.resize(&self.device, w, h);
    }

    pub fn resize_overlay(&mut self, w: u32, h: u32, bins_count: usize) {
        if w == 0 || h == 0 {
            return;
        }
        self.overlay.resize(&self.device, &self.queue, w, h, bins_count);
    }

    pub fn set_render_quality(&mut self, quality: RenderQuality) {
        self.overlay.apply_quality(&self.device, quality);
    }

    pub fn adapter_info(&self) -> wgpu::AdapterInfo {
        self.adapter_info_cache.clone()
    }

    /// Queries the DXGI local video memory segment usage & budget (in MB) for the active DX12 adapter.
    pub fn query_vram_mb(&self) -> Option<(f32, f32)> {
        use windows::Win32::Graphics::Dxgi::{
            CreateDXGIFactory1, IDXGIAdapter3, IDXGIFactory4, DXGI_MEMORY_SEGMENT_GROUP_LOCAL,
            DXGI_QUERY_VIDEO_MEMORY_INFO,
        };
        let luid = unsafe {
            self.device
                .as_hal::<wgpu::hal::api::Dx12>()
                .map(|d| d.raw_device().GetAdapterLuid())
        }?;
        unsafe {
            let factory: IDXGIFactory4 = CreateDXGIFactory1().ok()?;
            let adapter: IDXGIAdapter3 = factory.EnumAdapterByLuid(luid).ok()?;
            let mut info = DXGI_QUERY_VIDEO_MEMORY_INFO::default();
            adapter
                .QueryVideoMemoryInfo(0, DXGI_MEMORY_SEGMENT_GROUP_LOCAL, &mut info)
                .ok()?;
            let mb = 1024.0 * 1024.0;
            Some((
                (info.CurrentUsage as f64 / mb) as f32,
                (info.Budget as f64 / mb) as f32,
            ))
        }
    }
}

fn pick_low_latency_present(
    caps: &wgpu::SurfaceCapabilities,
    preferred: Option<wgpu::PresentMode>,
) -> wgpu::PresentMode {
    if let Some(p) = preferred {
        if matches!(
            p,
            wgpu::PresentMode::Mailbox | wgpu::PresentMode::Immediate
        ) && caps.present_modes.contains(&p)
        {
            return p;
        }
    }
    [
        wgpu::PresentMode::Mailbox,
        wgpu::PresentMode::Immediate,
        wgpu::PresentMode::Fifo,
    ]
    .into_iter()
    .find(|m| caps.present_modes.contains(m))
    .unwrap_or(caps.present_modes[0])
}

fn configure_transparent_surface_on(
    adapter: &wgpu::Adapter,
    device: &wgpu::Device,
    surface: &wgpu::Surface<'static>,
    size: winit::dpi::PhysicalSize<u32>,
    preferred_format: Option<wgpu::TextureFormat>,
) -> (
    wgpu::SurfaceConfiguration,
    wgpu::TextureFormat,
    wgpu::CompositeAlphaMode,
    wgpu::PresentMode,
) {
    let ov_caps = surface.get_capabilities(adapter);
    let ov_format = preferred_format
        .filter(|f| ov_caps.formats.contains(f))
        .unwrap_or_else(|| pick_non_srgb_format(&ov_caps.formats));
    let ov_alpha = ov_caps
        .alpha_modes
        .iter()
        .copied()
        .find(|&m| m == wgpu::CompositeAlphaMode::PreMultiplied)
        .unwrap_or(ov_caps.alpha_modes[0]);
    let ov_present = pick_low_latency_present(&ov_caps, None);

    let ov_config = wgpu::SurfaceConfiguration {
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        format: ov_format,
        color_space: wgpu::SurfaceColorSpace::Auto,
        width: size.width.max(1),
        height: size.height.max(1),
        present_mode: ov_present,
        alpha_mode: ov_alpha,
        view_formats: vec![],
        desired_maximum_frame_latency: 1,
    };
    surface.configure(device, &ov_config);
    (ov_config, ov_format, ov_alpha, ov_present)
}

fn configure_opaque_surface(
    instance: &wgpu::Instance,
    adapter: &wgpu::Adapter,
    device: &wgpu::Device,
    window: Arc<Window>,
    preferred_format: Option<wgpu::TextureFormat>,
    preferred_present: wgpu::PresentMode,
) -> (wgpu::Surface<'static>, wgpu::SurfaceConfiguration) {
    let surface = instance
        .create_surface(window.clone())
        .expect("create window wgpu surface");
    let size = window.inner_size();
    let caps = surface.get_capabilities(adapter);
    let format = preferred_format
        .filter(|f| caps.formats.contains(f))
        .unwrap_or_else(|| pick_non_srgb_format(&caps.formats));
    let alpha = caps
        .alpha_modes
        .iter()
        .copied()
        .find(|&m| m == wgpu::CompositeAlphaMode::Opaque)
        .unwrap_or(caps.alpha_modes[0]);
    let present_mode = pick_low_latency_present(&caps, Some(preferred_present));
    let config = wgpu::SurfaceConfiguration {
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        format,
        color_space: wgpu::SurfaceColorSpace::Auto,
        width: size.width.max(1),
        height: size.height.max(1),
        present_mode,
        alpha_mode: alpha,
        view_formats: vec![],
        desired_maximum_frame_latency: 1,
    };
    surface.configure(device, &config);
    (surface, config)
}

fn create_egui_surface(
    instance: &wgpu::Instance,
    adapter: &wgpu::Adapter,
    device: &wgpu::Device,
    window: Arc<Window>,
    preferred_present: wgpu::PresentMode,
) -> UiGpu {
    let (surface, config) =
        configure_opaque_surface(instance, adapter, device, window, None, preferred_present);
    let format = config.format;
    let renderer = egui_wgpu::Renderer::new(
        device,
        format,
        egui_wgpu::RendererOptions {
            msaa_samples: 1,
            depth_stencil_format: None,
            dithering: true,
            predictable_texture_filtering: false,
        },
    );

    UiGpu {
        surface,
        config,
        format,
        renderer,
    }
}

fn wire_vertex_layout() -> wgpu::VertexBufferLayout<'static> {
    wgpu::VertexBufferLayout {
        array_stride: std::mem::size_of::<WireVert>() as u64,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &[
            wgpu::VertexAttribute {
                offset: 0,
                shader_location: 0,
                format: wgpu::VertexFormat::Float32x2,
            },
            wgpu::VertexAttribute {
                offset: 8,
                shader_location: 1,
                format: wgpu::VertexFormat::Float32,
            },
            wgpu::VertexAttribute {
                offset: 12,
                shader_location: 2,
                format: wgpu::VertexFormat::Float32,
            },
            wgpu::VertexAttribute {
                offset: 16,
                shader_location: 3,
                format: wgpu::VertexFormat::Float32,
            },
            wgpu::VertexAttribute {
                offset: 20,
                shader_location: 4,
                format: wgpu::VertexFormat::Float32,
            },
        ],
    }
}

fn bulb_vertex_layout() -> wgpu::VertexBufferLayout<'static> {
    wgpu::VertexBufferLayout {
        array_stride: std::mem::size_of::<BulbInst>() as u64,
        step_mode: wgpu::VertexStepMode::Instance,
        attributes: &[
            wgpu::VertexAttribute {
                offset: 0,
                shader_location: 0,
                format: wgpu::VertexFormat::Float32x4,
            },
            wgpu::VertexAttribute {
                offset: 16,
                shader_location: 1,
                format: wgpu::VertexFormat::Float32x4,
            },
        ],
    }
}

fn snow_vertex_layout() -> wgpu::VertexBufferLayout<'static> {
    wgpu::VertexBufferLayout {
        array_stride: std::mem::size_of::<SnowInst>() as u64,
        step_mode: wgpu::VertexStepMode::Instance,
        attributes: &[
            wgpu::VertexAttribute {
                offset: 0,
                shader_location: 0,
                format: wgpu::VertexFormat::Float32x4,
            },
            wgpu::VertexAttribute {
                offset: 16,
                shader_location: 1,
                format: wgpu::VertexFormat::Float32x4,
            },
            wgpu::VertexAttribute {
                offset: 32,
                shader_location: 2,
                format: wgpu::VertexFormat::Float32x4,
            },
            wgpu::VertexAttribute {
                offset: 48,
                shader_location: 3,
                format: wgpu::VertexFormat::Uint32x4,
            },
            wgpu::VertexAttribute {
                offset: 64,
                shader_location: 4,
                format: wgpu::VertexFormat::Float32x4,
            },
            wgpu::VertexAttribute {
                offset: 80,
                shader_location: 5,
                format: wgpu::VertexFormat::Float32x4,
            },
        ],
    }
}

fn premul_blend() -> Option<wgpu::BlendState> {
    Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING)
}

fn additive_blend() -> Option<wgpu::BlendState> {
    Some(wgpu::BlendState {
        color: wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::One,
            operation: wgpu::BlendOperation::Add,
        },
        alpha: wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::One,
            operation: wgpu::BlendOperation::Add,
        },
    })
}

impl OverlayShared {
    fn new(
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        alpha_mode: wgpu::CompositeAlphaMode,
        trace_init: bool,
    ) -> Self {
        let uniform_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("uniform_bgl"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });

        let tex_samp_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("tex_samp_bgl"),
            entries: &[tex_bgl_entry(0), samp_bgl_entry(1)],
        });

        let comp_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("comp_bgl"),
            entries: &[
                tex_bgl_entry(0),
                tex_bgl_entry(1),
                samp_bgl_entry(2),
                tex_bgl_entry(3),
            ],
        });
        let frost_render_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("frost_render_bgl"),
            entries: &[
                tex_bgl_entry(0),
                tex_bgl_entry(1),
                samp_bgl_entry(2),
                tex_bgl_entry(3),
                tex_bgl_entry(4),
                tex_bgl_entry(5),
                tex_bgl_entry(6),
                tex_bgl_entry(7),
            ],
        });
        let light_extract_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("light_extract_bgl"),
            entries: &[tex_bgl_entry(0), tex_bgl_entry(1), samp_bgl_entry(2)],
        });
        let light_combine_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("light_combine_bgl"),
            entries: &[
                tex_bgl_entry(0),
                tex_bgl_entry(1),
                tex_bgl_entry(2),
                tex_bgl_entry(3),
                samp_bgl_entry(4),
            ],
        });
        let sim_storage_entry = |binding: u32, read_only: bool| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::COMPUTE,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Storage { read_only },
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let sim_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("sim_bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                sim_storage_entry(1, false),
                sim_storage_entry(2, false),
                sim_storage_entry(3, false),
                sim_storage_entry(4, true),
                sim_storage_entry(5, false),
                wgpu::BindGroupLayoutEntry {
                    binding: 6,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::StorageTexture {
                        access: wgpu::StorageTextureAccess::WriteOnly,
                        format: wgpu::TextureFormat::Rgba8Unorm,
                        view_dimension: wgpu::TextureViewDimension::D2,
                    },
                    count: None,
                },
                sim_storage_entry(7, false),
                sim_storage_entry(8, true),
                sim_storage_entry(9, false),
                wgpu::BindGroupLayoutEntry {
                    binding: 10,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::StorageTexture {
                        access: wgpu::StorageTextureAccess::WriteOnly,
                        format: wgpu::TextureFormat::Rgba8Unorm,
                        view_dimension: wgpu::TextureViewDimension::D2,
                    },
                    count: None,
                },
            ],
        });

        let linear_samp = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("linear_clamp"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });

        let make_layout = |label: &str, extra: Option<&wgpu::BindGroupLayout>| {
            let mut bgls: Vec<Option<&wgpu::BindGroupLayout>> = vec![Some(&uniform_bgl)];
            if let Some(ex) = extra {
                bgls.push(Some(ex));
            }
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some(label),
                bind_group_layouts: &bgls,
                immediate_size: 0,
            })
        };

        let tex_layout = make_layout("tex_layout", Some(&tex_samp_bgl));
        let tex2_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("tex2_layout"),
            bind_group_layouts: &[
                Some(&uniform_bgl),
                Some(&tex_samp_bgl),
                Some(&tex_samp_bgl),
            ],
            immediate_size: 0,
        });
        let u_only_layout = make_layout("u_only_layout", None);
        let comp_layout = make_layout("comp_layout", Some(&comp_bgl));
        let frost_render_layout = make_layout("frost_render_layout", Some(&frost_render_bgl));
        let light_extract_layout = make_layout("light_extract_layout", Some(&light_extract_bgl));
        let light_combine_layout = make_layout("light_combine_layout", Some(&light_combine_bgl));
        let sim_pipe_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("sim_pipe_layout"),
            bind_group_layouts: &[Some(&sim_bgl)],
            immediate_size: 0,
        });
        let snow_step_pipe_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("snow_step_pipe_layout"),
                bind_group_layouts: &[Some(&sim_bgl), Some(&tex_samp_bgl)],
                immediate_size: 0,
            });

        let quad_indices: [u16; 6] = [0, 1, 2, 1, 3, 2];
        let quad_ibuf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("quad_ibuf"),
            contents: bytemuck::cast_slice(&quad_indices),
            usage: wgpu::BufferUsages::INDEX,
        });

        Self {
            device: device.clone(),
            trace_init,
            format,
            alpha_mode,
            shader: OnceLock::new(),
            sim_shader: OnceLock::new(),
            uniform_bgl,
            linear_samp,
            tex_samp_bgl,
            comp_bgl,
            frost_render_bgl,
            light_extract_bgl,
            light_combine_bgl,
            sim_bgl,
            tex_layout,
            tex2_layout,
            u_only_layout,
            comp_layout,
            frost_render_layout,
            light_extract_layout,
            light_combine_layout,
            sim_pipe_layout,
            snow_step_pipe_layout,
            tree_pipeline: OnceLock::new(),
            drifts_pipeline: OnceLock::new(),
            window_drifts_pipeline: OnceLock::new(),
            garland_pipes: OnceLock::new(),
            snow_scene_pipeline: OnceLock::new(),
            snow_overlay_pipeline: OnceLock::new(),
            composite_pipeline: OnceLock::new(),
            desktop_blit_pipeline: OnceLock::new(),
            kawase_pipes: OnceLock::new(),
            light_pipes: OnceLock::new(),
            frost_sim_pipeline: OnceLock::new(),
            frost_render_pipeline: OnceLock::new(),
            frost_bake_crystals_pipelines: std::array::from_fn(|_| OnceLock::new()),
            frost_bake_fields_pipeline: OnceLock::new(),
            preview_pipes: OnceLock::new(),
            snow_step_pipeline: OnceLock::new(),
            drift_compute_pipes: OnceLock::new(),
            bg_compiler: Mutex::new(BgCompilerState::default()),
            quad_ibuf,
        }
    }

    pub fn compiling_status(&self) -> Option<(usize, &'static str)> {
        let g = self.bg_compiler.lock().unwrap_or_else(|e| e.into_inner());
        let rem = g.in_flight.len();
        if rem == 0 {
            None
        } else {
            Some((rem, g.current_label))
        }
    }

    fn is_task_ready(&self, task: PipelineTaskId) -> bool {
        match task {
            PipelineTaskId::FrostRender => self.frost_render_pipeline.get().is_some(),
            PipelineTaskId::FrostBakeCrystals(p) => self.frost_bake_crystals_pipelines
                [(p as usize).min(FROST_BAKE_PATTERNS - 1)]
            .get()
            .is_some(),
            PipelineTaskId::SnowStep => self.snow_step_pipeline.get().is_some(),
            PipelineTaskId::DriftsCompute => self.drift_compute_pipes.get().is_some(),
            PipelineTaskId::SnowScene => self.snow_scene_pipeline.get().is_some(),
            PipelineTaskId::Garland => self.garland_pipes.get().is_some(),
            PipelineTaskId::Preview => self.preview_pipes.get().is_some(),
            PipelineTaskId::Kawase => self.kawase_pipes.get().is_some(),
            PipelineTaskId::LightField => self.light_pipes.get().is_some(),
            PipelineTaskId::Composite => self.composite_pipeline.get().is_some(),
            PipelineTaskId::FrostSim => self.frost_sim_pipeline.get().is_some(),
            PipelineTaskId::FrostBakeFields => self.frost_bake_fields_pipeline.get().is_some(),
            PipelineTaskId::DriftsRender => self.drifts_pipeline.get().is_some(),
            PipelineTaskId::WindowDriftsRender => self.window_drifts_pipeline.get().is_some(),
            PipelineTaskId::Tree => self.tree_pipeline.get().is_some(),
            PipelineTaskId::DesktopBlit => self.desktop_blit_pipeline.get().is_some(),
            PipelineTaskId::SnowOverlay => self.snow_overlay_pipeline.get().is_some(),
        }
    }

    fn compile_task(&self, task: PipelineTaskId) {
        match task {
            PipelineTaskId::FrostRender => {
                let _ = self.frost_render_pipeline();
            }
            PipelineTaskId::FrostBakeCrystals(p) => {
                let _ = self.frost_bake_crystals_pipeline(p as usize);
            }
            PipelineTaskId::SnowStep => {
                let _ = self.snow_step_pipeline();
            }
            PipelineTaskId::DriftsCompute => {
                let _ = self.drift_compute_pipes();
            }
            PipelineTaskId::SnowScene => {
                let _ = self.snow_scene_pipeline();
            }
            PipelineTaskId::Garland => {
                let _ = self.garland_pipes();
            }
            PipelineTaskId::Preview => {
                let _ = self.preview_pipes();
            }
            PipelineTaskId::Kawase => {
                let _ = self.kawase_pipes();
            }
            PipelineTaskId::LightField => {
                let _ = self.light_pipes();
            }
            PipelineTaskId::Composite => {
                let _ = self.composite_pipeline();
            }
            PipelineTaskId::FrostSim => {
                let _ = self.frost_sim_pipeline();
            }
            PipelineTaskId::FrostBakeFields => {
                let _ = self.frost_bake_fields_pipeline();
            }
            PipelineTaskId::DriftsRender => {
                let _ = self.drifts_pipeline();
            }
            PipelineTaskId::WindowDriftsRender => {
                let _ = self.window_drifts_pipeline();
            }
            PipelineTaskId::Tree => {
                let _ = self.tree_pipeline();
            }
            PipelineTaskId::DesktopBlit => {
                let _ = self.desktop_blit_pipeline();
            }
            PipelineTaskId::SnowOverlay => {
                let _ = self.snow_overlay_pipeline();
            }
        }
    }

    /// Checks whether every pipeline needed for the active layers is compiled. Any missing
    /// pipelines are scheduled asynchronously onto a bounded background worker pool
    /// (`available_parallelism().clamp(1, 4)`) in longest-first order so the UI thread never freezes.
    /// Returns `true` when all required pipelines are ready right now.
    pub(crate) fn ensure_needed_pipelines(
        self: &Arc<Self>,
        settings: &Settings,
        edit_mode: bool,
        desktop_capture_live: bool,
        preview_open: bool,
    ) -> bool {
        let frost_active = settings.frost_mode != crate::settings::FrostMode::Off;
        let any_visual = settings.snow_enabled
            || settings.garland_enabled
            || settings.tree_enabled
            || settings.accumulate
            || settings.snow_window_ledges
            || frost_active
            || edit_mode;

        if !any_visual && !preview_open {
            return true;
        }

        // Longest-processing-time-first ordering so heavy shaders start first on worker threads.
        let mut needed: Vec<PipelineTaskId> = Vec::with_capacity(16);
        if frost_active {
            needed.push(PipelineTaskId::FrostRender);
            needed.push(PipelineTaskId::FrostBakeCrystals(settings.frost_pattern as u8));
        }
        if settings.snow_enabled {
            needed.push(PipelineTaskId::SnowStep);
        }
        if settings.accumulate || settings.snow_window_ledges {
            needed.push(PipelineTaskId::DriftsCompute);
        }
        if settings.snow_enabled {
            needed.push(PipelineTaskId::SnowScene);
        }
        if settings.garland_enabled {
            needed.push(PipelineTaskId::Garland);
        }
        if preview_open {
            needed.push(PipelineTaskId::Preview);
        }
        if frost_active && (desktop_capture_live || (preview_open && settings.desktop_blend_enabled)) && needs_backdrop_blur(settings) {
            needed.push(PipelineTaskId::Kawase);
        }
        if any_visual || preview_open {
            needed.push(PipelineTaskId::LightField);
        }
        if any_visual {
            needed.push(PipelineTaskId::Composite);
        }
        if frost_active {
            needed.push(PipelineTaskId::FrostSim);
            needed.push(PipelineTaskId::FrostBakeFields);
        }
        if settings.accumulate {
            needed.push(PipelineTaskId::DriftsRender);
        }
        if settings.snow_window_ledges {
            needed.push(PipelineTaskId::WindowDriftsRender);
        }
        if settings.tree_enabled {
            needed.push(PipelineTaskId::Tree);
        }
        if desktop_capture_live {
            needed.push(PipelineTaskId::DesktopBlit);
        }
        if settings.snow_enabled && settings.snow_glass_layer != SnowGlassLayer::BehindGlass {
            needed.push(PipelineTaskId::SnowOverlay);
        }

        let mut missing: Vec<PipelineTaskId> = Vec::new();
        for task in needed {
            if !self.is_task_ready(task) {
                missing.push(task);
            }
        }
        if missing.is_empty() {
            return true;
        }

        let max_workers = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(2)
            .clamp(1, 4);

        let spawn_count = {
            let mut g = self.bg_compiler.lock().unwrap_or_else(|e| e.into_inner());
            for task in missing {
                if !self.is_task_ready(task) && g.in_flight.insert(task) {
                    if g.current_label.is_empty() {
                        g.current_label = task.label_ru();
                    }
                    g.queue.push_back(task);
                }
            }
            let want = max_workers.min(g.queue.len() + g.active_workers);
            let to_spawn = want.saturating_sub(g.active_workers);
            g.active_workers += to_spawn;
            to_spawn
        };

        for _ in 0..spawn_count {
            let shared = Arc::clone(self);
            std::thread::spawn(move || loop {
                let next_task = {
                    let mut g = shared.bg_compiler.lock().unwrap_or_else(|e| e.into_inner());
                    if let Some(t) = g.queue.pop_front() {
                        g.current_label = t.label_ru();
                        Some(t)
                    } else {
                        g.active_workers = g.active_workers.saturating_sub(1);
                        if g.in_flight.is_empty() {
                            g.current_label = "";
                        }
                        None
                    }
                };
                let Some(task) = next_task else {
                    break;
                };
                shared.compile_task(task);
                let mut g = shared.bg_compiler.lock().unwrap_or_else(|e| e.into_inner());
                g.in_flight.remove(&task);
                if g.in_flight.is_empty() {
                    g.current_label = "";
                } else if let Some(&head) = g.queue.front() {
                    g.current_label = head.label_ru();
                }
            });
        }

        false
    }

    pub(crate) fn tree_pipeline_ready(&self) -> Option<&wgpu::RenderPipeline> {
        self.tree_pipeline.get()
    }
    pub(crate) fn drifts_pipeline_ready(&self) -> Option<&wgpu::RenderPipeline> {
        self.drifts_pipeline.get()
    }
    pub(crate) fn window_drifts_pipeline_ready(&self) -> Option<&wgpu::RenderPipeline> {
        self.window_drifts_pipeline.get()
    }
    pub(crate) fn garland_pipes_ready(&self) -> Option<&GarlandPipelines> {
        self.garland_pipes.get()
    }
    pub(crate) fn snow_scene_pipeline_ready(&self) -> Option<&wgpu::RenderPipeline> {
        self.snow_scene_pipeline.get()
    }
    pub(crate) fn snow_overlay_pipeline_ready(&self) -> Option<&wgpu::RenderPipeline> {
        self.snow_overlay_pipeline.get()
    }
    pub(crate) fn composite_pipeline_ready(&self) -> Option<&wgpu::RenderPipeline> {
        self.composite_pipeline.get()
    }
    pub(crate) fn desktop_blit_pipeline_ready(&self) -> Option<&wgpu::RenderPipeline> {
        self.desktop_blit_pipeline.get()
    }
    pub(crate) fn kawase_pipes_ready(&self) -> Option<&KawasePipelines> {
        self.kawase_pipes.get()
    }
    pub(crate) fn light_pipes_ready(&self) -> Option<&LightFieldPipelines> {
        self.light_pipes.get()
    }
    pub(crate) fn frost_sim_pipeline_ready(&self) -> Option<&wgpu::RenderPipeline> {
        self.frost_sim_pipeline.get()
    }
    pub(crate) fn frost_render_pipeline_ready(&self) -> Option<&wgpu::RenderPipeline> {
        self.frost_render_pipeline.get()
    }
    pub(crate) fn frost_bake_crystals_pipeline_ready(&self, pattern: usize) -> Option<&wgpu::RenderPipeline> {
        self.frost_bake_crystals_pipelines[pattern.min(FROST_BAKE_PATTERNS - 1)].get()
    }
    pub(crate) fn frost_bake_fields_pipeline_ready(&self) -> Option<&wgpu::RenderPipeline> {
        self.frost_bake_fields_pipeline.get()
    }
    pub(crate) fn preview_pipes_ready(&self) -> Option<&PreviewPipelines> {
        self.preview_pipes.get()
    }
    pub(crate) fn snow_step_pipeline_ready(&self) -> Option<&wgpu::ComputePipeline> {
        self.snow_step_pipeline.get()
    }
    pub(crate) fn drift_compute_pipes_ready(&self) -> Option<&DriftComputePipelines> {
        self.drift_compute_pipes.get()
    }

    fn shader(&self) -> &wgpu::ShaderModule {
        self.shader.get_or_init(|| {
            let t0 = Instant::now();
            let module = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("winter_shaders"),
                source: wgpu::ShaderSource::Wgsl(include_str!("shaders.wgsl").into()),
            });
            if self.trace_init {
                eprintln!("[verify] shader module 'winter_shaders' parsed ({} ms)", t0.elapsed().as_millis());
            }
            module
        })
    }

    fn sim_shader(&self) -> &wgpu::ShaderModule {
        self.sim_shader.get_or_init(|| {
            let t0 = Instant::now();
            let module = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("sim_compute_shaders"),
                source: wgpu::ShaderSource::Wgsl(include_str!("sim_compute.wgsl").into()),
            });
            if self.trace_init {
                eprintln!("[verify] shader module 'sim_compute_shaders' parsed ({} ms)", t0.elapsed().as_millis());
            }
            module
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn build_render_pipe(
        device: &wgpu::Device,
        shader: &wgpu::ShaderModule,
        label: &'static str,
        layout: &wgpu::PipelineLayout,
        vs: &'static str,
        fs: &'static str,
        vb: &[wgpu::VertexBufferLayout<'static>],
        target_fmt: wgpu::TextureFormat,
        blend: Option<wgpu::BlendState>,
        constants: &[(&'static str, f64)],
    ) -> wgpu::RenderPipeline {
        let buffers: Vec<Option<wgpu::VertexBufferLayout<'static>>> =
            vb.iter().cloned().map(Some).collect();
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(label),
            layout: Some(layout),
            vertex: wgpu::VertexState {
                module: shader,
                entry_point: Some(vs),
                buffers: &buffers,
                compilation_options: Default::default(),
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: shader,
                entry_point: Some(fs),
                targets: &[Some(wgpu::ColorTargetState {
                    format: target_fmt,
                    blend,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions {
                    constants,
                    ..Default::default()
                },
            }),
            multiview_mask: None,
            cache: None,
        })
    }

    fn build_single_render(
        &self,
        label: &'static str,
        layout: &wgpu::PipelineLayout,
        vs: &'static str,
        fs: &'static str,
        vb: &[wgpu::VertexBufferLayout<'static>],
        target_fmt: wgpu::TextureFormat,
        blend: Option<wgpu::BlendState>,
        constants: &[(&'static str, f64)],
    ) -> wgpu::RenderPipeline {
        let shader = self.shader();
        let t0 = Instant::now();
        let pipe = Self::build_render_pipe(
            &self.device,
            shader,
            label,
            layout,
            vs,
            fs,
            vb,
            target_fmt,
            blend,
            constants,
        );
        if self.trace_init {
            eprintln!("[verify] compiled pipeline '{}' ({} ms)", label, t0.elapsed().as_millis());
        }
        pipe
    }

    pub(crate) fn tree_pipeline(&self) -> &wgpu::RenderPipeline {
        self.tree_pipeline.get_or_init(|| {
            self.build_single_render(
                "tree_pipe",
                &self.tex2_layout,
                "vs_tree",
                "fs_tree",
                &[],
                wgpu::TextureFormat::Rgba8Unorm,
                premul_blend(),
                &[],
            )
        })
    }

    pub(crate) fn drifts_pipeline(&self) -> &wgpu::RenderPipeline {
        self.drifts_pipeline.get_or_init(|| {
            self.build_single_render(
                "drifts_pipe",
                &self.tex2_layout,
                "vs_fullscreen",
                "fs_drifts",
                &[],
                wgpu::TextureFormat::Rgba8Unorm,
                premul_blend(),
                &[],
            )
        })
    }

    pub(crate) fn window_drifts_pipeline(&self) -> &wgpu::RenderPipeline {
        self.window_drifts_pipeline.get_or_init(|| {
            self.build_single_render(
                "window_drifts_pipe",
                &self.tex2_layout,
                "vs_window_drifts",
                "fs_window_drifts",
                &[],
                wgpu::TextureFormat::Rgba8Unorm,
                premul_blend(),
                &[],
            )
        })
    }

    pub(crate) fn garland_pipes(&self) -> &GarlandPipelines {
        self.garland_pipes.get_or_init(|| {
            let t0 = Instant::now();
            let shader = self.shader();
            let wire_pipeline = Self::build_render_pipe(
                &self.device,
                shader,
                "wire_pipe",
                &self.tex_layout,
                "vs_wire",
                "fs_wire",
                &[wire_vertex_layout()],
                wgpu::TextureFormat::Rgba8Unorm,
                premul_blend(),
                &[],
            );
            let bulb_pipeline = Self::build_render_pipe(
                &self.device,
                shader,
                "bulb_pipe",
                &self.u_only_layout,
                "vs_bulb",
                "fs_bulb",
                &[bulb_vertex_layout()],
                wgpu::TextureFormat::Rgba8Unorm,
                premul_blend(),
                &[],
            );
            let glow_pipeline = Self::build_render_pipe(
                &self.device,
                shader,
                "glow_pipe",
                &self.u_only_layout,
                "vs_glow",
                "fs_glow",
                &[bulb_vertex_layout()],
                wgpu::TextureFormat::Rgba16Float,
                additive_blend(),
                &[],
            );
            if self.trace_init {
                eprintln!("[verify] compiled pipeline group 'garland' ({} ms)", t0.elapsed().as_millis());
            }
            GarlandPipelines {
                wire_pipeline,
                bulb_pipeline,
                glow_pipeline,
            }
        })
    }

    pub(crate) fn snow_scene_pipeline(&self) -> &wgpu::RenderPipeline {
        self.snow_scene_pipeline.get_or_init(|| {
            self.build_single_render(
                "snow_scene_pipe",
                &self.tex_layout,
                "vs_snow",
                "fs_snow",
                &[snow_vertex_layout()],
                wgpu::TextureFormat::Rgba8Unorm,
                premul_blend(),
                &[],
            )
        })
    }

    pub(crate) fn snow_overlay_pipeline(&self) -> &wgpu::RenderPipeline {
        self.snow_overlay_pipeline.get_or_init(|| {
            self.build_single_render(
                "snow_overlay_pipe",
                &self.tex_layout,
                "vs_snow",
                "fs_snow",
                &[snow_vertex_layout()],
                self.format,
                premul_blend(),
                &[],
            )
        })
    }

    pub(crate) fn composite_pipeline(&self) -> &wgpu::RenderPipeline {
        self.composite_pipeline.get_or_init(|| {
            self.build_single_render(
                "composite_pipe",
                &self.comp_layout,
                "vs_fullscreen",
                "fs_composite",
                &[],
                self.format,
                None,
                &[],
            )
        })
    }

    pub(crate) fn desktop_blit_pipeline(&self) -> &wgpu::RenderPipeline {
        self.desktop_blit_pipeline.get_or_init(|| {
            self.build_single_render(
                "desktop_blit_pipe",
                &self.tex_layout,
                "vs_fullscreen",
                "fs_desktop_blit",
                &[],
                wgpu::TextureFormat::Bgra8Unorm,
                None,
                &[],
            )
        })
    }

    pub(crate) fn kawase_pipes(&self) -> &KawasePipelines {
        self.kawase_pipes.get_or_init(|| {
            let t0 = Instant::now();
            let shader = self.shader();
            let seed_pipeline = Self::build_render_pipe(
                &self.device,
                shader,
                "kawase_seed_pipe",
                &self.comp_layout,
                "vs_fullscreen",
                "fs_frost_blur_seed",
                &[],
                wgpu::TextureFormat::Rgba8Unorm,
                None,
                &[],
            );
            let down_pipeline = Self::build_render_pipe(
                &self.device,
                shader,
                "kawase_down_pipe",
                &self.tex_layout,
                "vs_fullscreen",
                "fs_kawase_down",
                &[],
                wgpu::TextureFormat::Rgba8Unorm,
                None,
                &[],
            );
            let up_pipeline = Self::build_render_pipe(
                &self.device,
                shader,
                "kawase_up_pipe",
                &self.tex_layout,
                "vs_fullscreen",
                "fs_kawase_up",
                &[],
                wgpu::TextureFormat::Rgba8Unorm,
                None,
                &[],
            );
            if self.trace_init {
                eprintln!("[verify] compiled pipeline group 'kawase' ({} ms)", t0.elapsed().as_millis());
            }
            KawasePipelines {
                seed_pipeline,
                down_pipeline,
                up_pipeline,
            }
        })
    }

    pub(crate) fn light_pipes(&self) -> &LightFieldPipelines {
        self.light_pipes.get_or_init(|| {
            let t0 = Instant::now();
            let shader = self.shader();
            let extract_pipeline = Self::build_render_pipe(
                &self.device,
                shader,
                "light_extract_pipe",
                &self.light_extract_layout,
                "vs_fullscreen",
                "fs_light_extract",
                &[],
                wgpu::TextureFormat::Rgba16Float,
                None,
                &[],
            );
            let down_pipeline = Self::build_render_pipe(
                &self.device,
                shader,
                "light_down_pipe",
                &self.tex_layout,
                "vs_fullscreen",
                "fs_light_down",
                &[],
                wgpu::TextureFormat::Rgba16Float,
                None,
                &[],
            );
            let combine_pipeline = Self::build_render_pipe(
                &self.device,
                shader,
                "light_combine_pipe",
                &self.light_combine_layout,
                "vs_fullscreen",
                "fs_light_combine",
                &[],
                wgpu::TextureFormat::Rgba16Float,
                None,
                &[],
            );
            if self.trace_init {
                eprintln!("[verify] compiled pipeline group 'light_field' ({} ms)", t0.elapsed().as_millis());
            }
            LightFieldPipelines {
                extract_pipeline,
                down_pipeline,
                combine_pipeline,
            }
        })
    }

    pub(crate) fn frost_sim_pipeline(&self) -> &wgpu::RenderPipeline {
        self.frost_sim_pipeline.get_or_init(|| {
            self.build_single_render(
                "frost_sim_pipe",
                &self.tex_layout,
                "vs_fullscreen",
                "fs_frost_sim",
                &[],
                wgpu::TextureFormat::Rgba16Float,
                None,
                &[],
            )
        })
    }

    pub(crate) fn frost_render_pipeline(&self) -> &wgpu::RenderPipeline {
        self.frost_render_pipeline.get_or_init(|| {
            self.build_single_render(
                "frost_render_pipe",
                &self.frost_render_layout,
                "vs_fullscreen",
                "fs_frost_render",
                &[],
                self.format,
                premul_blend(),
                &[],
            )
        })
    }

    pub(crate) fn frost_bake_crystals_pipeline(&self, pattern: usize) -> &wgpu::RenderPipeline {
        let idx = pattern.min(FROST_BAKE_PATTERNS - 1);
        self.frost_bake_crystals_pipelines[idx].get_or_init(|| {
            self.build_single_render(
                "frost_bake_crystals_pipe",
                &self.u_only_layout,
                "vs_fullscreen",
                "fs_frost_bake_crystals",
                &[],
                wgpu::TextureFormat::Rgba16Float,
                None,
                &[("FROST_BAKE_PATTERN", idx as f64)],
            )
        })
    }

    pub(crate) fn frost_bake_fields_pipeline(&self) -> &wgpu::RenderPipeline {
        self.frost_bake_fields_pipeline.get_or_init(|| {
            self.build_single_render(
                "frost_bake_fields_pipe",
                &self.u_only_layout,
                "vs_fullscreen",
                "fs_frost_bake_fields",
                &[],
                wgpu::TextureFormat::Rgba8Unorm,
                None,
                &[],
            )
        })
    }

    pub(crate) fn preview_pipes(&self) -> &PreviewPipelines {
        self.preview_pipes.get_or_init(|| {
            let t0 = Instant::now();
            let shader = self.shader();
            let preview_bg_pipeline = Self::build_render_pipe(
                &self.device,
                shader,
                "preview_bg_pipe",
                &self.u_only_layout,
                "vs_fullscreen",
                "fs_preview_bg",
                &[],
                wgpu::TextureFormat::Rgba8Unorm,
                None,
                &[],
            );
            let preview_blit_pipeline = Self::build_render_pipe(
                &self.device,
                shader,
                "preview_blit_pipe",
                &self.tex_layout,
                "vs_fullscreen",
                "fs_preview_blit",
                &[],
                self.format,
                None,
                &[],
            );
            let preview_present_pipeline = Self::build_render_pipe(
                &self.device,
                shader,
                "preview_present_pipe",
                &self.tex_layout,
                "vs_fullscreen",
                "fs_preview_present",
                &[],
                self.format,
                None,
                &[],
            );
            let composite_premul_pipeline = Self::build_render_pipe(
                &self.device,
                shader,
                "preview_comp_premul_pipe",
                &self.comp_layout,
                "vs_fullscreen",
                "fs_composite",
                &[],
                self.format,
                premul_blend(),
                &[],
            );
            if self.trace_init {
                eprintln!("[verify] compiled pipeline group 'preview' ({} ms)", t0.elapsed().as_millis());
            }
            PreviewPipelines {
                preview_bg_pipeline,
                preview_blit_pipeline,
                preview_present_pipeline,
                composite_premul_pipeline,
            }
        })
    }

    pub(crate) fn snow_step_pipeline(&self) -> &wgpu::ComputePipeline {
        self.snow_step_pipeline.get_or_init(|| {
            let sim_shader = self.sim_shader();
            let t0 = Instant::now();
            let pipe = self.device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("snow_step_pipe"),
                layout: Some(&self.snow_step_pipe_layout),
                module: sim_shader,
                entry_point: Some("cs_snow_step"),
                compilation_options: Default::default(),
                cache: None,
            });
            if self.trace_init {
                eprintln!("[verify] compiled compute pipeline 'snow_step_pipe' ({} ms)", t0.elapsed().as_millis());
            }
            pipe
        })
    }

    pub(crate) fn drift_compute_pipes(&self) -> &DriftComputePipelines {
        self.drift_compute_pipes.get_or_init(|| {
            let t0 = Instant::now();
            let sim_shader = self.sim_shader();
            let make = |label: &'static str, entry: &'static str| {
                self.device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                    label: Some(label),
                    layout: Some(&self.sim_pipe_layout),
                    module: sim_shader,
                    entry_point: Some(entry),
                    compilation_options: Default::default(),
                    cache: None,
                })
            };
            let bins_clear_pipeline = make("bins_clear_pipe", "cs_bins_clear");
            let bins_smooth_pipeline = make("bins_smooth_pipe", "cs_bins_smooth");
            let ledge_update_pipeline = make("ledge_update_pipe", "cs_ledge_update");
            if self.trace_init {
                eprintln!("[verify] compiled compute group 'drifts' ({} ms)", t0.elapsed().as_millis());
            }
            DriftComputePipelines {
                bins_clear_pipeline,
                bins_smooth_pipeline,
                ledge_update_pipeline,
            }
        })
    }
}

impl OverlayGpu {
    #[allow(clippy::too_many_arguments)]
    fn new_from_shared(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        shared: Arc<OverlayShared>,
        surface: wgpu::Surface<'static>,
        config: wgpu::SurfaceConfiguration,
        monitor_rect: (i32, i32, u32, u32),
        initial_tree: &TreeImageData,
        initial_bins: usize,
        initial_quality: RenderQuality,
    ) -> Self {
        let uniform_bgl = &shared.uniform_bgl;
        let tex_samp_bgl = &shared.tex_samp_bgl;
        let comp_bgl = &shared.comp_bgl;
        let frost_render_bgl = &shared.frost_render_bgl;
        let light_extract_bgl = &shared.light_extract_bgl;
        let light_combine_bgl = &shared.light_combine_bgl;
        let sim_bgl = &shared.sim_bgl;
        let linear_samp = &shared.linear_samp;

        let zero_u = FrameUniforms {
            u0: [config.width as f32, config.height as f32, 0.0, 0.016],
            ..bytemuck::Zeroable::zeroed()
        };
        let uniform_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("frame_uniforms"),
            contents: bytemuck::bytes_of(&zero_u),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let uniform_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("uniform_bg"),
            layout: uniform_bgl,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform_buf.as_entire_binding(),
            }],
        });

        let w = config.width.max(1);
        let h = config.height.max(1);
        let quality_div = initial_quality.scale_divisor().max(1);
        let glow_w = (w / quality_div).max(1);
        let glow_h = (h / quality_div).max(1);
        let desktop_w = (w / quality_div).max(1);
        let desktop_h = (h / quality_div).max(1);
        let (scene_tex, scene_view) =
            create_target_tex(device, "scene_tex", w, h, wgpu::TextureFormat::Rgba8Unorm);
        let (glow_tex, glow_view) = create_target_tex(
            device,
            "glow_tex",
            glow_w,
            glow_h,
            wgpu::TextureFormat::Rgba16Float,
        );
        let glow_read_bg =
            make_tex_bind_group(device, tex_samp_bgl, "glow_read_bg", &glow_view, linear_samp);
        let (desktop_tex, desktop_view) = create_desktop_tex(device, desktop_w, desktop_h);
        let blur_pyramid = BlurPyramid::new(device, tex_samp_bgl, linear_samp, w, h);
        let frost_noise_div = if quality_div >= 4 { 2 } else { 1 };
        let frost_noise = FrostNoise::new(
            device,
            (w / frost_noise_div).max(1),
            (h / frost_noise_div).max(1),
        );
        let fw = (w / 2).max(1);
        let fh = (h / 2).max(1);
        let (fm0, fv0) = create_target_tex(device, "frost_mask_0", fw, fh, wgpu::TextureFormat::Rgba16Float);
        let (fm1, fv1) = create_target_tex(device, "frost_mask_1", fw, fh, wgpu::TextureFormat::Rgba16Float);

        let bins_width = initial_bins.max(4) as u32;
        let (bins_tex, bins_view) = create_1d_bins_tex(device, bins_width);
        let bins_bg = make_tex_bind_group(device, tex_samp_bgl, "bins_bg", &bins_view, linear_samp);
        let (ledge_bins_tex, ledge_bins_view) = create_ledge_bins_tex(device, bins_width);
        let ledge_bins_bg = make_tex_bind_group(
            device,
            tex_samp_bgl,
            "ledge_bins_bg",
            &ledge_bins_view,
            linear_samp,
        );

        let (tree_tex, tree_view, tree_bg) =
            Self::create_tree_resources(device, queue, tex_samp_bgl, linear_samp, initial_tree);

        let frost_mask_bgs = [
            make_tex_bind_group(device, tex_samp_bgl, "frost_mask_bg_0", &fv0, linear_samp),
            make_tex_bind_group(device, tex_samp_bgl, "frost_mask_bg_1", &fv1, linear_samp),
        ];
        let light_field = LightField::new(
            device,
            tex_samp_bgl,
            light_extract_bgl,
            light_combine_bgl,
            linear_samp,
            &glow_view,
            &desktop_view,
            w,
            h,
        );
        let comp_bg = make_comp_bind_group(
            device,
            comp_bgl,
            &scene_view,
            &glow_view,
            linear_samp,
            &desktop_view,
        );
        let frost_render_bgs = make_frost_render_bgs(
            device,
            frost_render_bgl,
            linear_samp,
            [&fv0, &fv1],
            &glow_view,
            &desktop_view,
            &blur_pyramid.half.view,
            &scene_view,
            &frost_noise,
        );

        let wire_cap = 2048;
        let bulb_cap = 1024;
        let wire_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("wire_buf"),
            size: (wire_cap * std::mem::size_of::<WireVert>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bulb_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("bulb_buf"),
            size: (bulb_cap * std::mem::size_of::<BulbInst>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let snow_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("snow_buf"),
            size: (TOTAL_GPU_SNOW * std::mem::size_of::<SnowInst>()) as u64,
            usage: wgpu::BufferUsages::VERTEX
                | wgpu::BufferUsages::STORAGE
                | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let sim_arena = SimGpuArena::new(
            device,
            sim_bgl,
            &snow_buf,
            &bins_view,
            &ledge_bins_view,
            bins_width,
            w,
            h,
        );

        Self {
            shared,
            surface,
            config,
            uniform_buf,
            uniform_bg,
            quality_div,
            glow_w,
            glow_h,
            desktop_w,
            desktop_h,
            scene_tex,
            scene_view,
            glow_tex,
            glow_view,
            glow_read_bg,
            desktop_tex,
            desktop_view,
            blur_pyramid,
            light_field,
            frost_noise,
            desktop_cap: DesktopCapturer::new_for_monitor(monitor_rect),
            frost_masks: [fm0, fm1],
            frost_views: [fv0, fv1],
            frost_mask_bgs,
            frost_ping: 0,
            frost_needs_init: true,
            bins_tex,
            bins_view,
            bins_bg,
            bins_width,
            ledge_bins_tex,
            ledge_bins_view,
            ledge_bins_bg,
            tree_tex,
            tree_view,
            tree_bg,
            comp_bg,
            frost_render_bgs,
            sim_arena,
            wire_buf,
            wire_cap,
            wire_count: 0,
            bulb_buf,
            bulb_cap,
            snow_buf,
            wire_scratch: Vec::with_capacity(wire_cap),
            bulbs_scratch: Vec::with_capacity(512),
            bulb_inst_scratch: Vec::with_capacity(512),
            palette_scratch: Vec::with_capacity(16),
        }
    }

    fn create_tree_resources(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        bgl: &wgpu::BindGroupLayout,
        samp: &wgpu::Sampler,
        img: &TreeImageData,
    ) -> (wgpu::Texture, wgpu::TextureView, wgpu::BindGroup) {
        let tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("tree_tex"),
            size: wgpu::Extent3d {
                width: img.width.max(1),
                height: img.height.max(1),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &img.rgba,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4 * img.width),
                rows_per_image: Some(img.height),
            },
            wgpu::Extent3d {
                width: img.width.max(1),
                height: img.height.max(1),
                depth_or_array_layers: 1,
            },
        );
        let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
        let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("tree_bg"),
            layout: bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(samp),
                },
            ],
        });
        (tex, view, bg)
    }

    pub fn set_tree_image(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, img: &TreeImageData) {
        let (tex, view, bg) = Self::create_tree_resources(
            device,
            queue,
            &self.shared.tex_samp_bgl,
            &self.shared.linear_samp,
            img,
        );
        self.tree_tex = tex;
        self.tree_view = view;
        self.tree_bg = bg;
    }

    pub fn resize(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        w: u32,
        h: u32,
        bins_count: usize,
    ) {
        if self.config.width == w && self.config.height == h && self.bins_width == bins_count as u32
        {
            return;
        }
        self.config.width = w;
        self.config.height = h;
        self.surface.configure(device, &self.config);

        self.glow_w = (w / self.quality_div).max(1);
        self.glow_h = (h / self.quality_div).max(1);
        self.desktop_w = (w / self.quality_div).max(1);
        self.desktop_h = (h / self.quality_div).max(1);

        let (scene_tex, scene_view) =
            create_target_tex(device, "scene_tex", w, h, wgpu::TextureFormat::Rgba8Unorm);
        let (glow_tex, glow_view) = create_target_tex(
            device,
            "glow_tex",
            self.glow_w,
            self.glow_h,
            wgpu::TextureFormat::Rgba16Float,
        );
        let (desktop_tex, desktop_view) =
            create_desktop_tex(device, self.desktop_w, self.desktop_h);
        let blur_pyramid =
            BlurPyramid::new(device, &self.shared.tex_samp_bgl, &self.shared.linear_samp, w, h);
        let frost_noise_div = if self.quality_div >= 4 { 2 } else { 1 };
        let frost_noise = FrostNoise::new(
            device,
            (w / frost_noise_div).max(1),
            (h / frost_noise_div).max(1),
        );
        let fw = (w / 2).max(1);
        let fh = (h / 2).max(1);
        let (fm0, fv0) =
            create_target_tex(device, "frost_mask_0", fw, fh, wgpu::TextureFormat::Rgba16Float);
        let (fm1, fv1) =
            create_target_tex(device, "frost_mask_1", fw, fh, wgpu::TextureFormat::Rgba16Float);

        self.bins_width = bins_count.max(4) as u32;
        let (bins_tex, bins_view) = create_1d_bins_tex(device, self.bins_width);
        self.bins_bg = make_tex_bind_group(
            device,
            &self.shared.tex_samp_bgl,
            "bins_bg",
            &bins_view,
            &self.shared.linear_samp,
        );
        self.bins_tex = bins_tex;
        self.bins_view = bins_view;

        let (ledge_bins_tex, ledge_bins_view) = create_ledge_bins_tex(device, self.bins_width);
        self.ledge_bins_bg = make_tex_bind_group(
            device,
            &self.shared.tex_samp_bgl,
            "ledge_bins_bg",
            &ledge_bins_view,
            &self.shared.linear_samp,
        );
        self.ledge_bins_tex = ledge_bins_tex;
        self.ledge_bins_view = ledge_bins_view;

        self.sim_arena.resize(
            device,
            queue,
            &self.shared.sim_bgl,
            &self.snow_buf,
            &self.bins_view,
            &self.ledge_bins_view,
            self.bins_width,
            w,
            h,
        );

        self.frost_mask_bgs = [
            make_tex_bind_group(
                device,
                &self.shared.tex_samp_bgl,
                "frost_bg_0",
                &fv0,
                &self.shared.linear_samp,
            ),
            make_tex_bind_group(
                device,
                &self.shared.tex_samp_bgl,
                "frost_bg_1",
                &fv1,
                &self.shared.linear_samp,
            ),
        ];
        self.light_field = LightField::new(
            device,
            &self.shared.tex_samp_bgl,
            &self.shared.light_extract_bgl,
            &self.shared.light_combine_bgl,
            &self.shared.linear_samp,
            &glow_view,
            &desktop_view,
            w,
            h,
        );
        self.comp_bg = make_comp_bind_group(
            device,
            &self.shared.comp_bgl,
            &scene_view,
            &glow_view,
            &self.shared.linear_samp,
            &desktop_view,
        );
        self.frost_render_bgs = make_frost_render_bgs(
            device,
            &self.shared.frost_render_bgl,
            &self.shared.linear_samp,
            [&fv0, &fv1],
            &glow_view,
            &desktop_view,
            &blur_pyramid.half.view,
            &scene_view,
            &frost_noise,
        );

        self.scene_tex = scene_tex;
        self.scene_view = scene_view;
        self.glow_read_bg = make_tex_bind_group(
            device,
            &self.shared.tex_samp_bgl,
            "glow_read_bg",
            &glow_view,
            &self.shared.linear_samp,
        );
        self.glow_tex = glow_tex;
        self.glow_view = glow_view;
        self.desktop_tex = desktop_tex;
        self.desktop_view = desktop_view;
        self.blur_pyramid = blur_pyramid;
        self.frost_noise = frost_noise;
        self.desktop_cap.invalidate();
        self.frost_masks = [fm0, fm1];
        self.frost_views = [fv0, fv1];
        self.frost_ping = 0;
        self.frost_needs_init = true;
    }

    pub fn apply_quality(&mut self, device: &wgpu::Device, quality: RenderQuality) {
        let new_div = quality.scale_divisor().max(1);
        let w = self.config.width.max(1);
        let h = self.config.height.max(1);
        let new_glow_w = (w / new_div).max(1);
        let new_glow_h = (h / new_div).max(1);
        let new_desktop_w = (w / new_div).max(1);
        let new_desktop_h = (h / new_div).max(1);
        if self.quality_div == new_div
            && self.glow_w == new_glow_w
            && self.glow_h == new_glow_h
            && self.desktop_w == new_desktop_w
            && self.desktop_h == new_desktop_h
        {
            return;
        }

        let (glow_tex, glow_view) = create_target_tex(
            device,
            "glow_tex",
            new_glow_w,
            new_glow_h,
            wgpu::TextureFormat::Rgba16Float,
        );
        let (desktop_tex, desktop_view) = create_desktop_tex(device, new_desktop_w, new_desktop_h);
        self.light_field.rebuild_extract_bg(
            device,
            &self.shared.light_extract_bgl,
            &self.shared.linear_samp,
            &glow_view,
            &desktop_view,
        );
        self.comp_bg = make_comp_bind_group(
            device,
            &self.shared.comp_bgl,
            &self.scene_view,
            &glow_view,
            &self.shared.linear_samp,
            &desktop_view,
        );
        let old_fn_div = if self.quality_div >= 4 { 2 } else { 1 };
        let new_fn_div = if new_div >= 4 { 2 } else { 1 };
        if old_fn_div != new_fn_div {
            self.frost_noise = FrostNoise::new(
                device,
                (w / new_fn_div).max(1),
                (h / new_fn_div).max(1),
            );
        }
        self.frost_render_bgs = make_frost_render_bgs(
            device,
            &self.shared.frost_render_bgl,
            &self.shared.linear_samp,
            [&self.frost_views[0], &self.frost_views[1]],
            &glow_view,
            &desktop_view,
            &self.blur_pyramid.half.view,
            &self.scene_view,
            &self.frost_noise,
        );
        self.quality_div = new_div;
        self.glow_w = new_glow_w;
        self.glow_h = new_glow_h;
        self.desktop_w = new_desktop_w;
        self.desktop_h = new_desktop_h;
        self.glow_read_bg = make_tex_bind_group(
            device,
            &self.shared.tex_samp_bgl,
            "glow_read_bg",
            &glow_view,
            &self.shared.linear_samp,
        );
        self.glow_tex = glow_tex;
        self.glow_view = glow_view;
        self.desktop_tex = desktop_tex;
        self.desktop_view = desktop_view;
    }

    pub fn estimated_gpu_bytes(&self) -> u64 {
        estimate_stage_vram_bytes(
            self.config.width,
            self.config.height,
            self.glow_w,
            self.glow_h,
            self.desktop_w,
            self.desktop_h,
            self.wire_cap,
            self.bulb_cap,
            false,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn render(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        sim: &mut Simulation,
        settings: &Settings,
        time: f32,
        dt: f32,
        paused: bool,
        edit_mode: bool,
        mut frost_action: FrostAction,
        backdrop_mode: DesktopBackdropMode,
    ) -> OverlayRenderStats {
        let gpu_t0 = Instant::now();
        let mut stats = OverlayRenderStats {
            glow_w: self.glow_w,
            glow_h: self.glow_h,
            desktop_w: self.desktop_w,
            desktop_h: self.desktop_h,
            ..Default::default()
        };

        let frame = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(f)
            | wgpu::CurrentSurfaceTexture::Suboptimal(f) => f,
            wgpu::CurrentSurfaceTexture::Lost | wgpu::CurrentSurfaceTexture::Outdated => {
                self.surface.configure(device, &self.config);
                return stats;
            }
            _ => return stats,
        };
        let frame_view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());

        let frost_u = settings.frost_mode as u32;
        let any_visual_active = settings.snow_enabled
            || settings.garland_enabled
            || settings.tree_enabled
            || settings.accumulate
            || settings.snow_window_ledges
            || frost_u != 0
            || edit_mode;

        if !any_visual_active {
            if paused || backdrop_mode == DesktopBackdropMode::Disabled {
                self.desktop_cap.shutdown(Some(device));
            }
            let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("overlay_clear_encoder"),
            });
            {
                let _rp = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("overlay_empty_clear"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &frame_view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
            }
            queue.submit(std::iter::once(encoder.finish()));
            queue.present(frame);
            stats.gpu_submit_ms = gpu_t0.elapsed().as_secs_f32() * 1000.0;
            stats.rendered = true;
            return stats;
        }

        let live_cap_wanted = !paused && backdrop_mode == DesktopBackdropMode::LiveCapture;
        let all_pipes_ready =
            self.shared
                .ensure_needed_pipelines(settings, edit_mode, live_cap_wanted, false);
        stats.compiling = !all_pipes_ready;

        let frost_pipes_ready = frost_u != 0
            && self.shared.frost_sim_pipeline_ready().is_some()
            && self.shared.frost_render_pipeline_ready().is_some()
            && self.shared.frost_bake_fields_pipeline_ready().is_some()
            && self
                .shared
                .frost_bake_crystals_pipeline_ready(settings.frost_pattern as usize)
                .is_some();

        if self.frost_needs_init && frost_pipes_ready {
            frost_action = FrostAction::RefreezeAll;
            self.frost_needs_init = false;
        }

        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("overlay_encoder"),
        });

        let mut pending_dx12_sync: Option<PendingDx12Sync> = None;
        let cap_t0 = Instant::now();
        let desktop_ready = if paused {
            if backdrop_mode == DesktopBackdropMode::Disabled {
                self.desktop_cap.shutdown(Some(device));
            }
            false
        } else {
            match backdrop_mode {
                DesktopBackdropMode::LiveCapture => {
                    if let Some(blit_pipe) = self.shared.desktop_blit_pipeline_ready() {
                        let (ready, sync) = self.desktop_cap.update_into_desktop_tex(
                            device,
                            queue,
                            &mut encoder,
                            &self.shared.tex_samp_bgl,
                            &self.shared.linear_samp,
                            &self.uniform_bg,
                            blit_pipe,
                            &self.desktop_tex,
                            &self.desktop_view,
                            self.desktop_w,
                            self.desktop_h,
                        );
                        pending_dx12_sync = sync;
                        ready
                    } else {
                        false
                    }
                }
                DesktopBackdropMode::FrozenForScreenshot => self.desktop_cap.freeze_snapshot(),
                DesktopBackdropMode::Disabled => {
                    self.desktop_cap.shutdown(Some(device));
                    false
                }
            }
        };
        stats.desktop_cap_ms = cap_t0.elapsed().as_secs_f32() * 1000.0;

        let tree_rect: TreeRect = sim.tree_rect(settings);
        let drift_bounds = sim.drift_bounds(settings);
        let style_f = settings.garland_style as u32 as f32;

        let (drops_arr, drop_prev_arr, drop_count) = sim.pack_glass_drops_arrays();
        let (ledges_render, ledge_render_count) = sim.pack_ledge_render_array();
        let mut uniforms = build_frame_uniforms(
            [sim.width, sim.height],
            time,
            if paused { 0.0 } else { dt },
            tree_rect,
            settings.tree_enabled,
            edit_mode,
            settings.accumulate,
            [sim.cursor_x, sim.cursor_y, sim.prev_cursor_x, sim.prev_cursor_y],
            sim.wipe_active && !paused,
            frost_action,
            desktop_ready,
            (if self.light_field.needs_init { 16 } else { 0 })
                | (if backdrop_mode == DesktopBackdropMode::FrozenForScreenshot {
                    512
                } else {
                    0
                }),
            [self.desktop_w as f32, self.desktop_h as f32],
            [0, 0],
            &drops_arr,
            &drop_prev_arr,
            drop_count,
            &ledges_render,
            ledge_render_count,
            drift_bounds,
            [
                sim.garland_wind_smooth + sim.audio_sway_pos,
                sim.garland_wave_phase,
                sim.garland_gust_phase,
                if settings.audio_react_enabled && settings.audio_react_sparkle && sim.audio.active {
                    (sim.audio.treble * settings.audio_react_sensitivity).clamp(0.0, 1.5)
                } else {
                    0.0
                },
            ],
            settings,
        );
        uniforms.u25[3] = self.desktop_cap.active_blit_rotation_u32() as f32;
        let (gp_pos, gp_imp) = sim.pack_garland_pluck_arrays();
        uniforms.garland_pluck_pos = gp_pos;
        uniforms.garland_pluck_imp = gp_imp;
        queue.write_buffer(&self.uniform_buf, 0, bytemuck::bytes_of(&uniforms));

        // Update wire vertex buffer only when garland topology changed
        if settings.garland_enabled {
            if sim.wire_dirty || (self.wire_count == 0 && !sim.wire_segments.is_empty()) {
                encode_wire_verts_into(&sim.wire_segments, settings, &mut self.wire_scratch);
                upload_vertex_slice(
                    device,
                    queue,
                    "wire_buf",
                    &mut self.wire_buf,
                    &mut self.wire_cap,
                    &self.wire_scratch,
                );
                self.wire_count = self.wire_scratch.len() as u32;
                sim.wire_dirty = false;
            }
        } else {
            self.wire_count = 0;
        }

        // Zero-allocation bulb instance evaluation
        if settings.garland_enabled {
            sim.evaluate_bulbs_into(
                time,
                settings,
                &mut self.bulbs_scratch,
                &mut self.palette_scratch,
            );
            self.bulb_inst_scratch.clear();
            self.bulb_inst_scratch.extend(self.bulbs_scratch.iter().map(|b| BulbInst {
                pos_int: [b.x, b.y, b.intensity, style_f],
                rgb_pad: [b.rgb[0], b.rgb[1], b.rgb[2], b.sway],
            }));
            upload_vertex_slice(
                device,
                queue,
                "bulb_buf",
                &mut self.bulb_buf,
                &mut self.bulb_cap,
                &self.bulb_inst_scratch,
            );
        } else {
            self.bulb_inst_scratch.clear();
        }

        // Pass 1: Additive Garland Glow -> glow_tex (run before snow compute so LightField is live!)
        {
            let mut rp = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("glow_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.glow_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            if !self.bulb_inst_scratch.is_empty() {
                if let Some(gp) = self.shared.garland_pipes_ready() {
                    rp.set_pipeline(&gp.glow_pipeline);
                    rp.set_bind_group(0, &self.uniform_bg, &[]);
                    rp.set_vertex_buffer(0, self.bulb_buf.slice(..));
                    rp.draw(0..6, 0..(self.bulb_inst_scratch.len() as u32));
                }
            }
        }

        // Pass 1B: Volumetric Light Field (garland glow + desktop highlights) -> light_field
        let active_light_idx = if let Some(light_pipes) = self.shared.light_pipes_ready() {
            self.light_field.update(
                &mut encoder,
                &self.uniform_bg,
                &light_pipes.extract_pipeline,
                &light_pipes.down_pipeline,
                &light_pipes.combine_pipeline,
            )
        } else {
            self.light_field.ping
        };

        let sim_step = self.sim_arena.step(
            &mut encoder,
            queue,
            &self.shared,
            &self.light_field.field_snow_bgs[active_light_idx],
            sim,
            settings,
            time,
            dt,
            paused,
            edit_mode,
        );
        let layer_counts = sim_step.layer_counts;
        let cascade_any = sim_step.cascade_any;

        // Pass 0: Frost / Condensation wipe simulation (when enabled or explicitly reset)
        let run_frost_sim = (!paused && frost_u != 0) || frost_action != FrostAction::None;
        let active_frost_idx = if run_frost_sim {
            if let Some(sim_pipe) = self.shared.frost_sim_pipeline_ready() {
                run_frost_sim_step(
                    &mut encoder,
                    &self.frost_views,
                    &self.frost_mask_bgs,
                    &mut self.frost_ping,
                    sim_pipe,
                    &self.uniform_bg,
                    true,
                )
            } else {
                self.frost_ping
            }
        } else {
            self.frost_ping
        };

        let snow_slices = snow_glass_slices(
            layer_counts,
            settings.snow_enabled && self.shared.snow_step_pipeline_ready().is_some(),
            cascade_any && self.shared.snow_step_pipeline_ready().is_some(),
            settings.snow_glass_layer,
        );

        // Pass 2: Scene Elements (behind-scene snow -> tree -> drifts -> wires -> bulbs -> behind-glass snow) -> scene_tex
        {
            let mut rp = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("scene_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.scene_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });

            if snow_slices.pre_scene_end > snow_slices.pre_scene_start {
                if let Some(pipe) = self.shared.snow_scene_pipeline_ready() {
                    rp.set_pipeline(pipe);
                    rp.set_bind_group(0, &self.uniform_bg, &[]);
                    rp.set_bind_group(1, &self.light_field.field_snow_bgs[active_light_idx], &[]);
                    rp.set_index_buffer(self.shared.quad_ibuf.slice(..), wgpu::IndexFormat::Uint16);
                    rp.set_vertex_buffer(0, self.snow_buf.slice(..));
                    rp.draw_indexed(0..6, 0, snow_slices.pre_scene_start..snow_slices.pre_scene_end);
                }
            }
            if settings.tree_enabled {
                if let Some(pipe) = self.shared.tree_pipeline_ready() {
                    rp.set_pipeline(pipe);
                    rp.set_bind_group(0, &self.uniform_bg, &[]);
                    rp.set_bind_group(1, &self.tree_bg, &[]);
                    rp.set_bind_group(2, &self.light_field.field_snow_bgs[active_light_idx], &[]);
                    rp.draw(0..6, 0..1);
                }
            }
            if settings.accumulate {
                if let Some(pipe) = self.shared.drifts_pipeline_ready() {
                    rp.set_pipeline(pipe);
                    rp.set_bind_group(0, &self.uniform_bg, &[]);
                    rp.set_bind_group(1, &self.bins_bg, &[]);
                    rp.set_bind_group(2, &self.light_field.field_snow_bgs[active_light_idx], &[]);
                    let cw = self.config.width.max(1);
                    let ch = self.config.height.max(1);
                    let sx0 = (drift_bounds[0].floor().max(0.0) as u32).min(cw.saturating_sub(1));
                    let sx1 = (drift_bounds[2].ceil().max(0.0) as u32).clamp(sx0 + 1, cw);
                    let floor_y = (drift_bounds[3].ceil().max(1.0) as u32).min(ch);
                    let sy0 = floor_y.saturating_sub(136);
                    let sy1 = (floor_y + 4).min(ch);
                    let sw = sx1.saturating_sub(sx0).max(1);
                    let sh = sy1.saturating_sub(sy0).max(1);
                    rp.set_scissor_rect(sx0, sy0, sw, sh);
                    rp.draw(0..3, 0..1);
                    rp.set_scissor_rect(0, 0, cw, ch);
                }
            }
            if settings.snow_window_ledges && ledge_render_count > 0 {
                if let Some(pipe) = self.shared.window_drifts_pipeline_ready() {
                    rp.set_pipeline(pipe);
                    rp.set_bind_group(0, &self.uniform_bg, &[]);
                    rp.set_bind_group(1, &self.ledge_bins_bg, &[]);
                    rp.set_bind_group(2, &self.light_field.field_snow_bgs[active_light_idx], &[]);
                    rp.draw(0..6, 0..ledge_render_count);
                }
            }
            if self.wire_count > 0 {
                if let Some(gp) = self.shared.garland_pipes_ready() {
                    rp.set_pipeline(&gp.wire_pipeline);
                    rp.set_bind_group(0, &self.uniform_bg, &[]);
                    rp.set_bind_group(1, &self.glow_read_bg, &[]);
                    rp.set_vertex_buffer(0, self.wire_buf.slice(..));
                    rp.draw(0..self.wire_count, 0..1);
                }
            }
            if !self.bulb_inst_scratch.is_empty() {
                if let Some(gp) = self.shared.garland_pipes_ready() {
                    rp.set_pipeline(&gp.bulb_pipeline);
                    rp.set_bind_group(0, &self.uniform_bg, &[]);
                    rp.set_vertex_buffer(0, self.bulb_buf.slice(..));
                    rp.draw(0..6, 0..(self.bulb_inst_scratch.len() as u32));
                }
            }
            if snow_slices.post_scene_end > snow_slices.post_scene_start
                || snow_slices.cascade_behind_glass
            {
                if let Some(pipe) = self.shared.snow_scene_pipeline_ready() {
                    rp.set_pipeline(pipe);
                    rp.set_bind_group(0, &self.uniform_bg, &[]);
                    rp.set_bind_group(1, &self.light_field.field_snow_bgs[active_light_idx], &[]);
                    rp.set_index_buffer(self.shared.quad_ibuf.slice(..), wgpu::IndexFormat::Uint16);
                    rp.set_vertex_buffer(0, self.snow_buf.slice(..));
                    if snow_slices.post_scene_end > snow_slices.post_scene_start {
                        rp.draw_indexed(
                            0..6,
                            0,
                            snow_slices.post_scene_start..snow_slices.post_scene_end,
                        );
                    }
                    if snow_slices.cascade_behind_glass {
                        rp.draw_indexed(0..6, 0, (MAX_GPU_SNOW as u32)..(TOTAL_GPU_SNOW as u32));
                    }
                }
            }
        }

        // Pass 2B: Dual-Kawase backdrop blur pyramid (Desktop + Scene + Glow) when fog or frost blur is active
        let blur_active = frost_u != 0
            && desktop_ready
            && needs_backdrop_blur(settings)
            && self.shared.kawase_pipes_ready().is_some();
        if blur_active {
            if let Some(kp) = self.shared.kawase_pipes_ready() {
                run_blur_pyramid(
                    &mut encoder,
                    &self.blur_pyramid,
                    &self.uniform_bg,
                    &self.comp_bg,
                    &kp.seed_pipeline,
                    &kp.down_pipeline,
                    &kp.up_pipeline,
                );
            }
        }

        let frost_noise_ready = if frost_u != 0 {
            self.frost_noise.bake_if_stale(
                &mut encoder,
                &self.shared,
                &self.uniform_bg,
                settings.frost_crystal_detail,
                settings.frost_crystal_scale,
                settings.frost_pattern as u32,
            )
        } else {
            false
        };

        // Pass 3: Final Overlay Composite -> swapchain (PreMultiplied alpha over Windows DWM)
        {
            let mut rp = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("overlay_final_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &frame_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });

            // 3A. Lit Scene + subtle bulb halo
            if let Some(pipe) = self.shared.composite_pipeline_ready() {
                rp.set_pipeline(pipe);
                rp.set_bind_group(0, &self.uniform_bg, &[]);
                rp.set_bind_group(1, &self.comp_bg, &[]);
                rp.draw(0..3, 0..1);
            }

            // 3B. Frosted Glass / Condensation Blur & Refraction on window pane
            if frost_u != 0 && frost_noise_ready {
                if let Some(pipe) = self.shared.frost_render_pipeline_ready() {
                    rp.set_pipeline(pipe);
                    rp.set_bind_group(0, &self.uniform_bg, &[]);
                    rp.set_bind_group(1, &self.frost_render_bgs[active_frost_idx], &[]);
                    rp.draw(0..3, 0..1);
                }
            }

            // 3C. In-front-of-glass snow layers + cascading window snow in painter depth order
            if snow_slices.front_end > snow_slices.front_start || snow_slices.cascade_in_front {
                if let Some(pipe) = self.shared.snow_overlay_pipeline_ready() {
                    rp.set_pipeline(pipe);
                    rp.set_bind_group(0, &self.uniform_bg, &[]);
                    rp.set_bind_group(1, &self.light_field.field_snow_bgs[active_light_idx], &[]);
                    rp.set_index_buffer(self.shared.quad_ibuf.slice(..), wgpu::IndexFormat::Uint16);
                    rp.set_vertex_buffer(0, self.snow_buf.slice(..));
                    if snow_slices.front_end > snow_slices.front_start {
                        rp.draw_indexed(0..6, 0, snow_slices.front_start..snow_slices.front_end);
                    }
                    if snow_slices.cascade_in_front {
                        rp.draw_indexed(0..6, 0, (MAX_GPU_SNOW as u32)..(TOTAL_GPU_SNOW as u32));
                    }
                }
            }
        }

        if let Some(sync) = &pending_dx12_sync {
            if let Some(dx12_q) = unsafe { queue.as_hal::<wgpu::hal::api::Dx12>() } {
                dx12_q.add_wait_fence(sync.wait_fence.clone(), sync.wait_value);
                dx12_q.add_signal_fence(sync.signal_fence.clone(), sync.signal_value);
            }
        }
        queue.submit(std::iter::once(encoder.finish()));
        queue.present(frame);

        stats.gpu_submit_ms = (gpu_t0.elapsed().as_secs_f32() * 1000.0 - stats.desktop_cap_ms).max(0.0);
        stats.blur_active = blur_active;
        stats.drops_active = drop_count;
        stats.active_particles = if settings.snow_enabled {
            layer_counts.iter().sum()
        } else {
            0
        };
        stats.active_bulbs = self.bulb_inst_scratch.len() as u32;
        stats.rendered = true;
        stats
    }
}

impl UiGpu {
    pub fn resize(&mut self, device: &wgpu::Device, w: u32, h: u32) {
        if w == 0 || h == 0 {
            return;
        }
        self.config.width = w;
        self.config.height = h;
        self.surface.configure(device, &self.config);
    }

    fn render_egui_into_view(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        target_view: &wgpu::TextureView,
        paint_jobs: &[egui::ClippedPrimitive],
        screen_descriptor: &egui_wgpu::ScreenDescriptor,
    ) {
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("ui_encoder"),
        });

        let extra_cmds = self.renderer.update_buffers(
            device,
            queue,
            &mut encoder,
            paint_jobs,
            screen_descriptor,
        );

        {
            let mut rp = encoder
                .begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("egui_pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: target_view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color {
                                r: 0.043,
                                g: 0.055,
                                b: 0.078,
                                a: 1.0,
                            }),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                })
                .forget_lifetime();
            self.renderer.render(&mut rp, paint_jobs, screen_descriptor);
        }

        queue.submit(extra_cmds.into_iter().chain(std::iter::once(encoder.finish())));
    }

    pub fn sync_textures(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        delta: &mut egui::TexturesDelta,
    ) {
        for (id, deltas) in delta.set.drain() {
            for d in deltas {
                self.renderer.update_texture(device, queue, id, &d);
            }
        }
        for id in delta.free.drain() {
            self.renderer.free_texture(&id);
        }
    }

    pub fn render_egui(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        egui_ctx: &egui::Context,
        full_output: egui::FullOutput,
        pixels_per_point: f32,
    ) {
        let mut full_output = full_output;
        let shapes = std::mem::take(&mut full_output.shapes);
        let paint_jobs = egui_ctx.tessellate(shapes, pixels_per_point);

        for (id, deltas) in full_output.textures_delta.set.drain() {
            for delta in deltas {
                self.renderer.update_texture(device, queue, id, &delta);
            }
        }

        let frame_opt = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(f)
            | wgpu::CurrentSurfaceTexture::Suboptimal(f) => Some(f),
            wgpu::CurrentSurfaceTexture::Lost | wgpu::CurrentSurfaceTexture::Outdated => {
                self.surface.configure(device, &self.config);
                None
            }
            _ => None,
        };

        if let Some(frame) = frame_opt {
            let frame_view = frame
                .texture
                .create_view(&wgpu::TextureViewDescriptor::default());

            let screen_descriptor = egui_wgpu::ScreenDescriptor {
                size_in_pixels: [self.config.width.max(1), self.config.height.max(1)],
                pixels_per_point,
            };

            self.render_egui_into_view(device, queue, &frame_view, &paint_jobs, &screen_descriptor);
            queue.present(frame);
        }

        for id in full_output.textures_delta.free.drain() {
            self.renderer.free_texture(&id);
        }
    }

    pub fn render_egui_to_png(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        egui_ctx: &egui::Context,
        full_output: egui::FullOutput,
        pixels_per_point: f32,
        size_px: [u32; 2],
        out_path: &std::path::Path,
    ) {
        let mut full_output = full_output;
        let shapes = std::mem::take(&mut full_output.shapes);
        let paint_jobs = egui_ctx.tessellate(shapes, pixels_per_point);

        for (id, deltas) in full_output.textures_delta.set.drain() {
            for delta in deltas {
                self.renderer.update_texture(device, queue, id, &delta);
            }
        }

        let w = size_px[0].max(1);
        let h = size_px[1].max(1);
        let tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("ui_dump_tex"),
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: self.format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
        let screen_descriptor = egui_wgpu::ScreenDescriptor {
            size_in_pixels: [w, h],
            pixels_per_point,
        };
        self.render_egui_into_view(device, queue, &view, &paint_jobs, &screen_descriptor);
        save_texture_to_png(device, queue, &tex, w, h, self.format, out_path);

        for id in full_output.textures_delta.free.drain() {
            self.renderer.free_texture(&id);
        }
    }
}

pub(crate) fn save_texture_to_png(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    tex: &wgpu::Texture,
    w: u32,
    h: u32,
    format: wgpu::TextureFormat,
    out_path: &std::path::Path,
) {
    let unpadded = w * 4;
    let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let padded = unpadded.div_ceil(align) * align;
    let buf = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("png_dump_buf"),
        size: (padded as u64) * (h as u64),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });

    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("png_dump_copy"),
    });
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture: tex,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &buf,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded),
                rows_per_image: Some(h),
            },
        },
        wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
    );
    queue.submit(std::iter::once(encoder.finish()));

    let slice = buf.slice(..);
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    slice.map_async(wgpu::MapMode::Read, move |res| {
        let _ = tx.send(res);
    });
    let _ = device.poll(wgpu::PollType::Wait {
        submission_index: None,
        timeout: Some(std::time::Duration::from_secs(2)),
    });
    if rx.recv().ok().and_then(|r| r.ok()).is_some() {
        if let Ok(mapped) = slice.get_mapped_range() {
            let mut rgba = Vec::with_capacity((w * h * 4) as usize);
            let is_bgra = matches!(
                format,
                wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb
            );
            for y in 0..h as usize {
                let row =
                    &mapped[y * (padded as usize)..y * (padded as usize) + (unpadded as usize)];
                if is_bgra {
                    for px in row.chunks_exact(4) {
                        rgba.extend_from_slice(&[px[2], px[1], px[0], 255]);
                    }
                } else {
                    for px in row.chunks_exact(4) {
                        rgba.extend_from_slice(&[px[0], px[1], px[2], 255]);
                    }
                }
            }
            drop(mapped);
            buf.unmap();
            if let Some(parent) = out_path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let _ = image::save_buffer(out_path, &rgba, w, h, image::ColorType::Rgba8);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_frost_pattern_has_a_bake_pipeline() {
        use crate::settings::FrostPattern::{self, *};
        for p in [FernCrystals, IceNeedles, HoarCrust, ClassicMarble, CornerDust] {
            // A new variant breaks this match: give it a bake pipeline (FROST_BAKE_PATTERNS).
            match p {
                FrostPattern::FernCrystals
                | FrostPattern::IceNeedles
                | FrostPattern::HoarCrust
                | FrostPattern::ClassicMarble
                | FrostPattern::CornerDust => {}
            }
            assert!((p as usize) < FROST_BAKE_PATTERNS);
        }
    }

    #[test]
    fn wire_verts_accumulate_arc_length_and_widen_when_braided() {
        let segs = vec![
            WireSegment {
                x0: 0.0,
                y0: 10.0,
                w0: 0.0,
                x1: 12.0,
                y1: 10.0,
                w1: 0.2,
                is_drop: false,
            },
            WireSegment {
                x0: 12.0,
                y0: 10.0,
                w0: 0.2,
                x1: 27.0,
                y1: 10.0,
                w1: 0.4,
                is_drop: false,
            },
            WireSegment {
                x0: 12.0,
                y0: 10.0,
                w0: 0.2,
                x1: 12.0,
                y1: 18.0,
                w1: 0.4,
                is_drop: true,
            },
        ];
        let mut s = Settings::default();
        s.garland_wire_braided = false;
        let mut plain = Vec::new();
        encode_wire_verts_into(&segs, &s, &mut plain);
        assert_eq!(plain.len(), 18);
        // Segment 0: 0 -> 12, Segment 1 (connected): 12 -> 27, Drop (disconnected): 0 -> 8
        assert!((plain[0].arc_px - 0.0).abs() < 1e-4);
        assert!((plain[2].arc_px - 12.0).abs() < 1e-4);
        assert!((plain[6].arc_px - 12.0).abs() < 1e-4);
        assert!((plain[8].arc_px - 27.0).abs() < 1e-4);
        assert!((plain[12].arc_px - 0.0).abs() < 1e-4);
        assert!((plain[14].arc_px - 8.0).abs() < 1e-4);

        let plain_w = (plain[1].pos[1] - plain[0].pos[1]).abs();
        s.garland_wire_braided = true;
        let mut braided = Vec::new();
        encode_wire_verts_into(&segs, &s, &mut braided);
        let braided_w = (braided[1].pos[1] - braided[0].pos[1]).abs();
        assert!(braided_w > plain_w * 1.25, "braided wire must widen to resolve twin strands");
    }

    #[test]
    fn snow_glass_slices_partition_layers_cleanly_for_all_modes() {
        let counts = [100u32, 200, 150, 50];
        let tot: u32 = counts.iter().sum();

        for mode in [
            SnowGlassLayer::BehindGlass,
            SnowGlassLayer::SplitByDepth,
            SnowGlassLayer::InFrontOfGlass,
        ] {
            let s = snow_glass_slices(counts, true, true, mode);
            let drawn = (s.pre_scene_end - s.pre_scene_start)
                + (s.post_scene_end - s.post_scene_start)
                + (s.front_end - s.front_start);
            assert_eq!(drawn, tot, "every flake must be drawn exactly once in {mode:?}");
            assert_ne!(
                s.cascade_behind_glass, s.cascade_in_front,
                "cascade snow must draw on exactly one side of glass in {mode:?}"
            );
        }

        let behind = snow_glass_slices(counts, true, true, SnowGlassLayer::BehindGlass);
        assert_eq!((behind.front_start, behind.front_end), (0, 0));
        assert!(behind.cascade_behind_glass);

        let front = snow_glass_slices(counts, true, true, SnowGlassLayer::InFrontOfGlass);
        assert_eq!((front.pre_scene_start, front.pre_scene_end), (0, 0));
        assert_eq!((front.post_scene_start, front.post_scene_end), (0, 0));
        assert_eq!((front.front_start, front.front_end), (0, tot));
        assert!(front.cascade_in_front);

        let split = snow_glass_slices(counts, true, true, SnowGlassLayer::SplitByDepth);
        assert_eq!((split.pre_scene_start, split.pre_scene_end), (0, 100));
        assert_eq!((split.post_scene_start, split.post_scene_end), (100, 300));
        assert_eq!((split.front_start, split.front_end), (300, tot));
        assert!(split.cascade_in_front);
    }
}
