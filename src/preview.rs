use crate::gpu::{
    build_frame_uniforms, create_1d_bins_tex, create_ledge_bins_tex, create_target_tex,
    encode_wire_verts_into, estimate_stage_vram_bytes, make_comp_bind_group, make_frost_render_bgs,
    make_tex_bind_group, needs_backdrop_blur, run_blur_pyramid, run_frost_sim_step,
    run_fullscreen_pass, save_texture_to_png, snow_glass_slices, upload_vertex_slice, BlurPyramid,
    BulbInst, FrameUniforms, FrostAction, LightField, OverlayGpu, OverlayShared, SimGpuArena,
    SnowInst, WireVert,
};
use crate::settings::{
    FrostMode, GarlandLayout, GarlandPalette, GarlandStyle, RenderQuality, Settings, WireMaterial,
    WireStyle,
};
use crate::sim::{
    EvaluatedBulb, Simulation, TreeRect, MAX_LEDGES, TOTAL_GPU_SNOW,
};
use crate::ui::{apply_winter_theme, compact_pill_button, palette, sync_theme};
use crate::win_util::RawWindowLedge;
use std::path::Path;
use std::time::Instant;
use wgpu::util::DeviceExt;
use winit::event::{ElementState, MouseButton, WindowEvent};
use winit::keyboard::{Key, NamedKey};
use winit::window::Window;

pub const BAR_HEIGHT_LOGICAL: f32 = 38.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PreviewBackdrop {
    #[default]
    Scene = 0,
    Night = 1,
    Light = 2,
    Checker = 3,
}

#[derive(Clone, PartialEq)]
struct PreviewGarlandKey {
    enabled: bool,
    layout: GarlandLayout,
    style: GarlandStyle,
    wire_style: WireStyle,
    wire_material: WireMaterial,
    wire_braided: bool,
    palette: GarlandPalette,
    density_q: i32,
    bulb_scale_q: i32,
    sag_q: i32,
    icicle_min_bulbs: u32,
    icicle_max_bulbs: u32,
    icicle_randomness_q: i32,
    icicle_seed: u32,
    stage_w: u32,
    stage_h: u32,
    tree_q: [i32; 4],
}

pub struct PreviewState {
    pub sim: Simulation,
    pub sim_time: f32,
    pub last_tick: Instant,
    pub paused: bool,
    pub backdrop: PreviewBackdrop,
    pub loupe_enabled: bool,
    pub pending_frost_action: FrostAction,
    pub seed_drifts_pending: bool,
    pub has_manual_wipe: bool,
    pub left_down: bool,
    pub cursor_win_px: (f32, f32),
    pub cursor_in_stage: bool,
    pub stage_top_px: f32,
    pub want_toggle_overlay_pause: bool,
    pub egui_ctx: egui::Context,
    pub egui_winit: egui_winit::State,
    last_scaled_amount: u32,
    initial_seeded: bool,
}

impl PreviewState {
    pub fn new(
        window: &Window,
        max_tex_dim: usize,
        stage_w: u32,
        stage_h: u32,
        bar_h_px: u32,
        settings: &Settings,
    ) -> Self {
        let egui_ctx = egui::Context::default();
        apply_winter_theme(&egui_ctx);
        let egui_winit = egui_winit::State::new(
            egui_ctx.clone(),
            egui::ViewportId::ROOT,
            window,
            Some(window.scale_factor() as f32),
            None,
            Some(max_tex_dim),
        );
        let scaled = scaled_preview_settings(stage_w as f32, stage_h as f32, settings);
        let sim = Simulation::new(stage_w.max(64) as f32, stage_h.max(64) as f32, &scaled);
        Self {
            sim,
            sim_time: 1.65,
            last_tick: Instant::now(),
            paused: false,
            backdrop: PreviewBackdrop::Scene,
            loupe_enabled: false,
            pending_frost_action: FrostAction::None,
            seed_drifts_pending: settings.accumulate || settings.snow_window_ledges,
            has_manual_wipe: false,
            left_down: false,
            cursor_win_px: (-9999.0, -9999.0),
            cursor_in_stage: false,
            stage_top_px: bar_h_px as f32,
            want_toggle_overlay_pause: false,
            egui_ctx,
            egui_winit,
            last_scaled_amount: scaled.snow_amount,
            initial_seeded: false,
        }
    }

    pub fn handle_window_event(&mut self, window: &Window, event: &WindowEvent) -> bool {
        let resp = self.egui_winit.on_window_event(window, event);
        let mut need_redraw = resp.repaint;

        match event {
            WindowEvent::CursorMoved { position, .. } => {
                self.cursor_win_px = (position.x as f32, position.y as f32);
                let in_stage = position.y as f32 >= self.stage_top_px;
                self.cursor_in_stage = in_stage;
                if in_stage {
                    let sy = (position.y as f32) - self.stage_top_px;
                    self.sim.cursor_x = position.x as f32;
                    self.sim.cursor_y = sy;
                } else {
                    self.left_down = false;
                    self.sim.wipe_active = false;
                }
                if self.paused && (self.loupe_enabled || self.left_down) {
                    need_redraw = true;
                }
            }
            WindowEvent::CursorLeft { .. } => {
                self.cursor_in_stage = false;
                self.left_down = false;
                self.sim.cursor_x = -9999.0;
                self.sim.cursor_y = -9999.0;
                self.sim.prev_cursor_x = -9999.0;
                self.sim.prev_cursor_y = -9999.0;
                self.sim.wipe_active = false;
                need_redraw = true;
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let pressed = *state == ElementState::Pressed;
                let in_stage = self.cursor_win_px.1 >= self.stage_top_px;
                if !resp.consumed && in_stage {
                    if *button == MouseButton::Left {
                        self.left_down = pressed;
                        if pressed {
                            self.has_manual_wipe = true;
                        }
                        need_redraw = true;
                    } else if *button == MouseButton::Right && pressed {
                        self.pending_frost_action = FrostAction::RefreezeAll;
                        self.has_manual_wipe = false;
                        need_redraw = true;
                    }
                } else if !pressed && *button == MouseButton::Left {
                    self.left_down = false;
                }
            }
            WindowEvent::KeyboardInput { event: key_ev, .. }
                if key_ev.state == ElementState::Pressed && !key_ev.repeat =>
            {
                match &key_ev.logical_key {
                    Key::Named(NamedKey::Space) => {
                        self.paused = !self.paused;
                        if !self.paused {
                            self.last_tick = Instant::now();
                        }
                        need_redraw = true;
                    }
                    Key::Character(c) if c.eq_ignore_ascii_case("z") || c.eq_ignore_ascii_case("l") || c.eq_ignore_ascii_case("я") || c.eq_ignore_ascii_case("д") => {
                        self.loupe_enabled = !self.loupe_enabled;
                        need_redraw = true;
                    }
                    Key::Character(c) if c.eq_ignore_ascii_case("r") || c.eq_ignore_ascii_case("к") => {
                        self.pending_frost_action = FrostAction::RefreezeAll;
                        self.has_manual_wipe = false;
                        need_redraw = true;
                    }
                    Key::Character(c) if c == "1" => {
                        self.backdrop = PreviewBackdrop::Scene;
                        need_redraw = true;
                    }
                    Key::Character(c) if c == "2" => {
                        self.backdrop = PreviewBackdrop::Night;
                        need_redraw = true;
                    }
                    Key::Character(c) if c == "3" => {
                        self.backdrop = PreviewBackdrop::Light;
                        need_redraw = true;
                    }
                    Key::Character(c) if c == "4" => {
                        self.backdrop = PreviewBackdrop::Checker;
                        need_redraw = true;
                    }
                    _ => {}
                }
            }
            _ => {}
        }

        need_redraw
    }

    fn draw_toolbar_egui(
        &mut self,
        window: &Window,
        settings: &Settings,
        overlay_paused: bool,
        active_particles: u32,
    ) -> egui::FullOutput {
        let raw_input = self.egui_winit.take_egui_input(window);
        sync_theme(&self.egui_ctx, settings);
        self.egui_ctx.run_ui(raw_input, |ui| {
            let panel_frame = egui::Frame::new()
                .fill(palette::bg_window())
                .inner_margin(egui::Margin::symmetric(10, 6))
                .stroke(egui::Stroke::new(1.0, palette::border_subtle()));
            egui::Panel::top("pv_toolbar")
                .exact_size(BAR_HEIGHT_LOGICAL)
                .frame(panel_frame)
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 5.0;

                        let backdrops = [
                            (PreviewBackdrop::Scene, "Сцена"),
                            (PreviewBackdrop::Night, "Ночь"),
                            (PreviewBackdrop::Light, "Светлый"),
                            (PreviewBackdrop::Checker, "Сетка"),
                        ];
                        for (mode, label) in backdrops {
                            if compact_pill_button(ui, label, self.backdrop == mode).clicked() {
                                self.backdrop = mode;
                            }
                        }

                        ui.add_space(3.0);
                        ui.separator();
                        ui.add_space(3.0);

                        let play_label = if self.paused { "Пуск" } else { "Пауза" };
                        if compact_pill_button(ui, play_label, self.paused).clicked() {
                            self.paused = !self.paused;
                            if !self.paused {
                                self.last_tick = Instant::now();
                            }
                        }

                        if compact_pill_button(ui, "Лупа 2.5×", self.loupe_enabled).clicked() {
                            self.loupe_enabled = !self.loupe_enabled;
                        }

                        if settings.accumulate || settings.snow_window_ledges {
                            ui.add_space(3.0);
                            ui.separator();
                            ui.add_space(3.0);
                            if compact_pill_button(ui, "Сугробы", false).clicked() {
                                self.seed_drifts_pending = true;
                            }
                            if compact_pill_button(ui, "Растопить", false).clicked() {
                                self.sim.melt_pending = true;
                                self.sim.clear_ledges_pending = true;
                            }
                        }

                        if settings.frost_mode != FrostMode::Off {
                            if compact_pill_button(ui, "Иней", false)
                                .on_hover_text("Заново заморозить стекло в предпросмотре")
                                .clicked()
                            {
                                self.pending_frost_action = FrostAction::RefreezeAll;
                                self.has_manual_wipe = false;
                            }
                        }

                        ui.add_space(3.0);
                        ui.separator();
                        ui.add_space(3.0);
                        let scr_lbl = if overlay_paused { "Экран: Выкл" } else { "Экран: Вкл" };
                        if compact_pill_button(ui, scr_lbl, !overlay_paused)
                            .on_hover_text("Отключить оверлей на основном экране на время настройки")
                            .clicked()
                        {
                            self.want_toggle_overlay_pause = true;
                        }

                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let status = if self.loupe_enabled {
                                "Лупа 2.5×"
                            } else if self.paused {
                                "Стоп"
                            } else {
                                "Живой"
                            };
                            ui.label(
                                egui::RichText::new(format!("{active_particles} сн. · {status}"))
                                    .size(11.0)
                                    .color(palette::text_muted()),
                            );
                        });
                    });
                });
        })
    }
}

struct PreviewTargets {
    bg_tex: wgpu::Texture,
    bg_view: wgpu::TextureView,
    bg_tex_bg: wgpu::BindGroup,
    scene_tex: wgpu::Texture,
    scene_view: wgpu::TextureView,
    glow_tex: wgpu::Texture,
    glow_view: wgpu::TextureView,
    glow_read_bg: wgpu::BindGroup,
    comp_tex: wgpu::Texture,
    comp_view: wgpu::TextureView,
    comp_tex_bg: wgpu::BindGroup,
    blur_pyramid: BlurPyramid,
    frost_masks: [wgpu::Texture; 2],
    frost_views: [wgpu::TextureView; 2],
    frost_mask_bgs: [wgpu::BindGroup; 2],
    bins_width: u32,
    bins_tex: wgpu::Texture,
    bins_view: wgpu::TextureView,
    bins_bg: wgpu::BindGroup,
    ledge_bins_tex: wgpu::Texture,
    ledge_bins_view: wgpu::TextureView,
    ledge_bins_bg: wgpu::BindGroup,
    light_field: LightField,
    comp_bg: wgpu::BindGroup,
    frost_render_bgs: [wgpu::BindGroup; 2],
    frost_noise: crate::gpu::FrostNoise,
}

pub struct PreviewGpu {
    pub surface: wgpu::Surface<'static>,
    pub config: wgpu::SurfaceConfiguration,
    stage_w: u32,
    stage_h: u32,
    bar_h_px: u32,
    quality_div: u32,

    uniform_buf: wgpu::Buffer,
    uniform_bg: wgpu::BindGroup,

    bg_tex: wgpu::Texture,
    bg_view: wgpu::TextureView,
    bg_tex_bg: wgpu::BindGroup,
    scene_tex: wgpu::Texture,
    scene_view: wgpu::TextureView,
    glow_tex: wgpu::Texture,
    glow_view: wgpu::TextureView,
    glow_read_bg: wgpu::BindGroup,
    comp_tex: wgpu::Texture,
    comp_view: wgpu::TextureView,
    comp_tex_bg: wgpu::BindGroup,
    blur_pyramid: BlurPyramid,

    frost_masks: [wgpu::Texture; 2],
    frost_views: [wgpu::TextureView; 2],
    frost_mask_bgs: [wgpu::BindGroup; 2],
    frost_ping: usize,
    frost_needs_init: bool,

    bins_tex: wgpu::Texture,
    bins_view: wgpu::TextureView,
    bins_bg: wgpu::BindGroup,
    bins_width: u32,
    ledge_bins_tex: wgpu::Texture,
    ledge_bins_view: wgpu::TextureView,
    ledge_bins_bg: wgpu::BindGroup,
    last_drips_key: (bool, i32, u32),
    last_garland_key: Option<PreviewGarlandKey>,

    light_field: LightField,
    comp_bg: wgpu::BindGroup,
    frost_render_bgs: [wgpu::BindGroup; 2],
    frost_noise: crate::gpu::FrostNoise,

    sim_arena: SimGpuArena,
    snow_buf: wgpu::Buffer,
    wire_buf: wgpu::Buffer,
    wire_cap: usize,
    wire_count: u32,
    bulb_buf: wgpu::Buffer,
    bulb_cap: usize,

    wire_scratch: Vec<WireVert>,
    bulbs_scratch: Vec<EvaluatedBulb>,
    bulb_inst_scratch: Vec<BulbInst>,
    palette_scratch: Vec<[f32; 3]>,

    egui_renderer: egui_wgpu::Renderer,
}

impl PreviewGpu {
    pub fn estimated_gpu_bytes(&self) -> u64 {
        let div = self.quality_div.max(1);
        let gw = (self.stage_w / div).max(1);
        let gh = (self.stage_h / div).max(1);
        estimate_stage_vram_bytes(
            self.stage_w,
            self.stage_h,
            gw,
            gh,
            0,
            0,
            self.wire_cap,
            self.bulb_cap,
            true,
        )
    }

    pub fn compute_stage_layout(config_w: u32, config_h: u32, ppp: f32) -> (u32, u32, u32) {
        let w = config_w.max(64);
        let h = config_h.max(96);
        let bar_h = ((BAR_HEIGHT_LOGICAL * ppp).round() as u32)
            .clamp(28, (h / 3).max(28));
        let stage_h = h.saturating_sub(bar_h).max(64);
        (w, stage_h, bar_h)
    }

    pub fn new(
        device: &wgpu::Device,
        overlay: &OverlayGpu,
        surface: wgpu::Surface<'static>,
        config: wgpu::SurfaceConfiguration,
        initial_ppp: f32,
        quality: RenderQuality,
    ) -> Self {
        let (stage_w, stage_h, bar_h_px) =
            Self::compute_stage_layout(config.width, config.height, initial_ppp);
        let quality_div = quality.scale_divisor().max(1);

        let zero_u = FrameUniforms {
            u0: [stage_w as f32, stage_h as f32, 1.65, 0.016],
            ..bytemuck::Zeroable::zeroed()
        };
        let uniform_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("pv_uniforms"),
            contents: bytemuck::bytes_of(&zero_u),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let uniform_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("pv_uniform_bg"),
            layout: &overlay.uniform_bgl,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform_buf.as_entire_binding(),
            }],
        });

        let t = Self::alloc_targets(
            device,
            &overlay.shared,
            config.format,
            stage_w,
            stage_h,
            quality_div,
        );

        let wire_cap = 1024;
        let bulb_cap = 512;
        let wire_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("pv_wire_buf"),
            size: (wire_cap * std::mem::size_of::<WireVert>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bulb_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("pv_bulb_buf"),
            size: (bulb_cap * std::mem::size_of::<BulbInst>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let snow_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("pv_snow_buf"),
            size: (TOTAL_GPU_SNOW * std::mem::size_of::<SnowInst>()) as u64,
            usage: wgpu::BufferUsages::VERTEX
                | wgpu::BufferUsages::STORAGE
                | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let sim_arena = SimGpuArena::new(
            device,
            &overlay.shared.sim_bgl,
            &snow_buf,
            &t.bins_view,
            &t.ledge_bins_view,
            t.bins_width,
            stage_w,
            stage_h,
        );

        let egui_renderer = egui_wgpu::Renderer::new(
            device,
            config.format,
            egui_wgpu::RendererOptions {
                msaa_samples: 1,
                depth_stencil_format: None,
                dithering: true,
                predictable_texture_filtering: false,
            },
        );

        Self {
            surface,
            config,
            stage_w,
            stage_h,
            bar_h_px,
            quality_div,
            uniform_buf,
            uniform_bg,
            bg_tex: t.bg_tex,
            bg_view: t.bg_view,
            bg_tex_bg: t.bg_tex_bg,
            scene_tex: t.scene_tex,
            scene_view: t.scene_view,
            glow_tex: t.glow_tex,
            glow_view: t.glow_view,
            glow_read_bg: t.glow_read_bg,
            comp_tex: t.comp_tex,
            comp_view: t.comp_view,
            comp_tex_bg: t.comp_tex_bg,
            blur_pyramid: t.blur_pyramid,
            frost_masks: t.frost_masks,
            frost_views: t.frost_views,
            frost_mask_bgs: t.frost_mask_bgs,
            frost_ping: 0,
            frost_needs_init: true,
            bins_tex: t.bins_tex,
            bins_view: t.bins_view,
            bins_bg: t.bins_bg,
            bins_width: t.bins_width,
            ledge_bins_tex: t.ledge_bins_tex,
            ledge_bins_view: t.ledge_bins_view,
            ledge_bins_bg: t.ledge_bins_bg,
            last_drips_key: (false, -1, 0),
            last_garland_key: None,
            light_field: t.light_field,
            comp_bg: t.comp_bg,
            frost_render_bgs: t.frost_render_bgs,
            frost_noise: t.frost_noise,
            sim_arena,
            snow_buf,
            wire_buf,
            wire_cap,
            wire_count: 0,
            bulb_buf,
            bulb_cap,
            wire_scratch: Vec::with_capacity(wire_cap),
            bulbs_scratch: Vec::with_capacity(256),
            bulb_inst_scratch: Vec::with_capacity(256),
            palette_scratch: Vec::with_capacity(16),
            egui_renderer,
        }
    }

    fn alloc_targets(
        device: &wgpu::Device,
        shared: &OverlayShared,
        comp_format: wgpu::TextureFormat,
        w: u32,
        h: u32,
        quality_div: u32,
    ) -> PreviewTargets {
        let rgba = wgpu::TextureFormat::Rgba8Unorm;
        let (bg_tex, bg_view) = create_target_tex(device, "pv_bg_tex", w, h, rgba);
        let bg_tex_bg = make_tex_bind_group(
            device,
            &shared.tex_samp_bgl,
            "pv_bg_tex_bg",
            &bg_view,
            &shared.linear_samp,
        );
        let (scene_tex, scene_view) = create_target_tex(device, "pv_scene_tex", w, h, rgba);
        let div = quality_div.max(1);
        let gw = (w / div).max(1);
        let gh = (h / div).max(1);
        let (glow_tex, glow_view) =
            create_target_tex(device, "pv_glow_tex", gw, gh, wgpu::TextureFormat::Rgba16Float);
        let glow_read_bg = make_tex_bind_group(
            device,
            &shared.tex_samp_bgl,
            "pv_glow_read_bg",
            &glow_view,
            &shared.linear_samp,
        );
        let (comp_tex, comp_view) = create_target_tex(device, "pv_comp_tex", w, h, comp_format);
        let comp_tex_bg = make_tex_bind_group(
            device,
            &shared.tex_samp_bgl,
            "pv_comp_tex_bg",
            &comp_view,
            &shared.linear_samp,
        );
        let blur_pyramid = BlurPyramid::new(device, &shared.tex_samp_bgl, &shared.linear_samp, w, h);

        let fw = (w / 2).max(1);
        let fh = (h / 2).max(1);
        let (fm0, fv0) =
            create_target_tex(device, "pv_frost_0", fw, fh, wgpu::TextureFormat::Rgba16Float);
        let (fm1, fv1) =
            create_target_tex(device, "pv_frost_1", fw, fh, wgpu::TextureFormat::Rgba16Float);
        let frost_mask_bgs = [
            make_tex_bind_group(
                device,
                &shared.tex_samp_bgl,
                "pv_frost_bg_0",
                &fv0,
                &shared.linear_samp,
            ),
            make_tex_bind_group(
                device,
                &shared.tex_samp_bgl,
                "pv_frost_bg_1",
                &fv1,
                &shared.linear_samp,
            ),
        ];

        let bins_width = ((w as f32 / 8.0).ceil() as u32).max(8);
        let (bins_tex, bins_view) = create_1d_bins_tex(device, bins_width);
        let bins_bg = make_tex_bind_group(
            device,
            &shared.tex_samp_bgl,
            "pv_bins_bg",
            &bins_view,
            &shared.linear_samp,
        );
        let (ledge_bins_tex, ledge_bins_view) = create_ledge_bins_tex(device, bins_width);
        let ledge_bins_bg = make_tex_bind_group(
            device,
            &shared.tex_samp_bgl,
            "pv_ledge_bins_bg",
            &ledge_bins_view,
            &shared.linear_samp,
        );

        let light_field = LightField::new(
            device,
            &shared.tex_samp_bgl,
            &shared.light_extract_bgl,
            &shared.light_combine_bgl,
            &shared.linear_samp,
            &glow_view,
            &bg_view,
            w,
            h,
        );
        let comp_bg = make_comp_bind_group(
            device,
            &shared.comp_bgl,
            &scene_view,
            &glow_view,
            &shared.linear_samp,
            &bg_view,
        );
        let frost_noise = crate::gpu::FrostNoise::new(device, w, h);
        let frost_render_bgs = make_frost_render_bgs(
            device,
            &shared.frost_render_bgl,
            &shared.linear_samp,
            [&fv0, &fv1],
            &glow_view,
            &bg_view,
            &blur_pyramid.half.view,
            &scene_view,
            &frost_noise,
        );

        PreviewTargets {
            bg_tex,
            bg_view,
            bg_tex_bg,
            scene_tex,
            scene_view,
            glow_tex,
            glow_view,
            glow_read_bg,
            comp_tex,
            comp_view,
            comp_tex_bg,
            blur_pyramid,
            frost_masks: [fm0, fm1],
            frost_views: [fv0, fv1],
            frost_mask_bgs,
            bins_width,
            bins_tex,
            bins_view,
            bins_bg,
            ledge_bins_tex,
            ledge_bins_view,
            ledge_bins_bg,
            light_field,
            comp_bg,
            frost_render_bgs,
            frost_noise,
        }
    }

    pub fn resize(&mut self, device: &wgpu::Device, _overlay: &OverlayGpu, w: u32, h: u32) {
        if w == 0 || h == 0 || (self.config.width == w && self.config.height == h) {
            return;
        }
        self.config.width = w;
        self.config.height = h;
        self.surface.configure(device, &self.config);
    }

    fn rebuild_stage_targets(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        shared: &OverlayShared,
        stage_w: u32,
        stage_h: u32,
    ) {
        let t = Self::alloc_targets(
            device,
            shared,
            self.config.format,
            stage_w,
            stage_h,
            self.quality_div,
        );
        self.stage_w = stage_w;
        self.stage_h = stage_h;
        self.bg_tex = t.bg_tex;
        self.bg_view = t.bg_view;
        self.bg_tex_bg = t.bg_tex_bg;
        self.scene_tex = t.scene_tex;
        self.scene_view = t.scene_view;
        self.glow_tex = t.glow_tex;
        self.glow_view = t.glow_view;
        self.glow_read_bg = t.glow_read_bg;
        self.comp_tex = t.comp_tex;
        self.comp_view = t.comp_view;
        self.comp_tex_bg = t.comp_tex_bg;
        self.blur_pyramid = t.blur_pyramid;
        self.frost_masks = t.frost_masks;
        self.frost_views = t.frost_views;
        self.frost_mask_bgs = t.frost_mask_bgs;
        self.frost_ping = 0;
        self.frost_needs_init = true;
        self.bins_tex = t.bins_tex;
        self.bins_view = t.bins_view;
        self.bins_bg = t.bins_bg;
        self.bins_width = t.bins_width;
        self.ledge_bins_tex = t.ledge_bins_tex;
        self.ledge_bins_view = t.ledge_bins_view;
        self.ledge_bins_bg = t.ledge_bins_bg;
        self.light_field = t.light_field;
        self.comp_bg = t.comp_bg;
        self.frost_render_bgs = t.frost_render_bgs;
        self.frost_noise = t.frost_noise;
        self.last_garland_key = None;

        self.sim_arena.resize(
            device,
            queue,
            &shared.sim_bgl,
            &self.snow_buf,
            &self.bins_view,
            &self.ledge_bins_view,
            self.bins_width,
            stage_w,
            stage_h,
        );
    }

    fn apply_quality(&mut self, device: &wgpu::Device, overlay: &OverlayGpu, quality: RenderQuality) {
        let new_div = quality.scale_divisor().max(1);
        if self.quality_div == new_div {
            return;
        }
        let w = self.stage_w.max(1);
        let h = self.stage_h.max(1);
        let gw = (w / new_div).max(1);
        let gh = (h / new_div).max(1);
        let (glow_tex, glow_view) =
            create_target_tex(device, "pv_glow_tex", gw, gh, wgpu::TextureFormat::Rgba16Float);
        self.light_field.rebuild_extract_bg(
            device,
            &overlay.light_extract_bgl,
            &overlay.linear_samp,
            &glow_view,
            &self.bg_view,
        );
        self.comp_bg = make_comp_bind_group(
            device,
            &overlay.comp_bgl,
            &self.scene_view,
            &glow_view,
            &overlay.linear_samp,
            &self.bg_view,
        );
        self.frost_render_bgs = make_frost_render_bgs(
            device,
            &overlay.frost_render_bgl,
            &overlay.linear_samp,
            [&self.frost_views[0], &self.frost_views[1]],
            &glow_view,
            &self.bg_view,
            &self.blur_pyramid.half.view,
            &self.scene_view,
            &self.frost_noise,
        );
        self.glow_read_bg = make_tex_bind_group(
            device,
            &overlay.tex_samp_bgl,
            "pv_glow_read_bg",
            &glow_view,
            &overlay.linear_samp,
        );
        self.quality_div = new_div;
        self.glow_tex = glow_tex;
        self.glow_view = glow_view;
    }

    #[allow(clippy::too_many_arguments)]
    pub fn render(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        overlay: &OverlayGpu,
        window: &Window,
        settings: &Settings,
        overlay_paused: bool,
        state: &mut PreviewState,
        dump_out_path: Option<&Path>,
    ) {
        self.apply_quality(device, overlay, settings.render_quality);

        let ppp = egui_winit::pixels_per_point(&state.egui_ctx, window);
        let (stage_w, stage_h, bar_h_px) =
            Self::compute_stage_layout(self.config.width, self.config.height, ppp);
        state.stage_top_px = bar_h_px as f32;
        self.bar_h_px = bar_h_px;

        let mut scaled = scaled_preview_settings(stage_w as f32, stage_h as f32, settings);
        if stage_w != self.stage_w || stage_h != self.stage_h {
            self.rebuild_stage_targets(device, queue, &overlay.shared, stage_w, stage_h);
            state
                .sim
                .resize(stage_w as f32, stage_h as f32, &scaled);
            if settings.accumulate || settings.snow_window_ledges {
                state.seed_drifts_pending = true;
            }
        }

        let now = Instant::now();
        let raw_dt = (now - state.last_tick).as_secs_f32().clamp(0.0, 0.05);
        state.last_tick = now;
        let dt = if state.paused {
            0.0
        } else if raw_dt <= 0.0001 {
            0.016
        } else {
            raw_dt
        };
        state.sim_time = (state.sim_time + dt) % crate::SHADER_TIME_WRAP_SECS;

        // If user just toggled snow ON from 0 -> active, give immediate starter snow distribution
        if scaled.snow_amount > 0 && state.last_scaled_amount == 0 {
            self.sim_arena.reseed_snow(queue, stage_w, stage_h);
        }
        state.last_scaled_amount = scaled.snow_amount;

        let wf = stage_w as f32;
        let hf = stage_h as f32;

        // Sync mock application window ledge (only shown in Scene backdrop mode)
        let ledges_enabled = settings.snow_window_ledges && state.backdrop == PreviewBackdrop::Scene;
        if ledges_enabled {
            let (wx0, wy0, wx1) = preview_mock_ledge_coords(wf, hf);
            state.sim.update_window_ledges(
                &[RawWindowLedge {
                    hwnd: 1,
                    x0: wx0,
                    x1: wx1,
                    y: wy0,
                    is_taskbar: false,
                }],
                dt.max(0.016),
                true,
            );
        } else if state.backdrop != PreviewBackdrop::Scene {
            // Leaving Scene hides the mock window immediately without dumping floating mid-air snow
            if state.sim.ledges.iter().any(|s| s.active || s.slot_state != 0) {
                for slot in &mut state.sim.ledges {
                    *slot = crate::sim::TrackedLedge::default();
                }
                state.sim.clear_ledges_pending = true;
            }
        } else {
            state.sim.update_window_ledges(&[], dt.max(0.016), false);
        }
        scaled.snow_window_ledges = ledges_enabled;

        // Seed starter drifts once on initial open (or on "Сугробы" click) so drift lighting/spray is immediately testable
        if !state.initial_seeded {
            state.initial_seeded = true;
            if settings.accumulate || ledges_enabled {
                state.seed_drifts_pending = true;
            }
        }
        if std::mem::take(&mut state.seed_drifts_pending) {
            if ledges_enabled {
                state.sim.consume_ledge_frame_deltas();
            }
            let bottom = build_starter_bottom_bins(self.bins_width as usize);
            let (wx0, _, wx1) = preview_mock_ledge_coords(wf, hf);
            let ledge0 = build_starter_ledge_bins(self.bins_width as usize, wf, wx0, wx1);
            self.sim_arena.seed_drifts(
                queue,
                &self.bins_tex,
                &self.ledge_bins_tex,
                &bottom,
                &ledge0,
            );
        }

        // Cursor wake + frost wiping in stage coords
        let (cx_s, cy_s) = if state.cursor_in_stage {
            (state.cursor_win_px.0, state.cursor_win_px.1 - state.stage_top_px)
        } else {
            (-9999.0, -9999.0)
        };
        state.sim.update_cursor(
            cx_s,
            cy_s,
            dt.max(0.008),
            state.left_down,
            false,
            &scaled,
        );
        let stage_wipe = state.cursor_in_stage && (state.left_down || state.sim.wipe_active);
        if !state.paused {
            state.sim.update(dt, state.sim_time, false, &scaled);
            state.sim.update_glass_drops(dt, state.sim_time, &scaled);
        } else {
            state.sim.sync_particles(&scaled);
        }

        let tree_rect = preview_tree_rect(wf, hf, &scaled);
        let g_key = PreviewGarlandKey {
            enabled: scaled.garland_enabled,
            layout: scaled.garland_layout,
            style: scaled.garland_style,
            wire_style: scaled.garland_wire_style,
            wire_material: scaled.garland_wire_material,
            wire_braided: scaled.garland_wire_braided,
            palette: scaled.garland_palette,
            density_q: (scaled.garland_density * 100.0).round() as i32,
            bulb_scale_q: (scaled.garland_bulb_scale * 100.0).round() as i32,
            sag_q: (scaled.garland_sag * 100.0).round() as i32,
            icicle_min_bulbs: scaled.garland_icicle_min_bulbs,
            icicle_max_bulbs: scaled.garland_icicle_max_bulbs,
            icicle_randomness_q: (scaled.garland_icicle_randomness * 100.0).round() as i32,
            icicle_seed: scaled.garland_icicle_seed,
            stage_w,
            stage_h,
            tree_q: [
                tree_rect.x.round() as i32,
                tree_rect.y.round() as i32,
                tree_rect.w.round() as i32,
                tree_rect.h.round() as i32,
            ],
        };
        if self.last_garland_key.as_ref() != Some(&g_key) {
            self.last_garland_key = Some(g_key);
            state.sim.rebuild_garland(&scaled);
        }

        if scaled.garland_enabled {
            if state.sim.wire_dirty || (self.wire_count == 0 && !state.sim.wire_segments.is_empty())
            {
                encode_wire_verts_into(&state.sim.wire_segments, &scaled, &mut self.wire_scratch);
                upload_vertex_slice(
                    device,
                    queue,
                    "pv_wire_buf",
                    &mut self.wire_buf,
                    &mut self.wire_cap,
                    &self.wire_scratch,
                );
                self.wire_count = self.wire_scratch.len() as u32;
                state.sim.wire_dirty = false;
            }
            let style_f = scaled.garland_style as u32 as f32;
            state.sim.evaluate_bulbs_into(
                state.sim_time,
                &scaled,
                &mut self.bulbs_scratch,
                &mut self.palette_scratch,
            );
            self.bulb_inst_scratch.clear();
            self.bulb_inst_scratch
                .extend(self.bulbs_scratch.iter().map(|b| BulbInst {
                    pos_int: [b.x, b.y, b.intensity, style_f],
                    rgb_pad: [b.rgb[0], b.rgb[1], b.rgb[2], b.sway],
                }));
            upload_vertex_slice(
                device,
                queue,
                "pv_bulb_buf",
                &mut self.bulb_buf,
                &mut self.bulb_cap,
                &self.bulb_inst_scratch,
            );
        } else {
            self.wire_count = 0;
            self.bulb_inst_scratch.clear();
        }

        let mut fa = state.pending_frost_action;
        state.pending_frost_action = FrostAction::None;
        let frost_u = scaled.frost_mode as u32;
        let drips_key = (
            scaled.frost_drips_enabled,
            (scaled.frost_drips_amount * 20.0).round() as i32,
            frost_u,
        );
        if self.frost_needs_init && frost_u != 0 {
            fa = FrostAction::RefreezeAll;
            self.frost_needs_init = false;
        } else if !state.has_manual_wipe
            && frost_u != 0
            && fa == FrostAction::None
            && self.last_drips_key != drips_key
        {
            fa = FrostAction::RefreezeAll;
        }
        self.last_drips_key = drips_key;

        let (drops_arr, drop_prev_arr, drop_count) = state.sim.pack_glass_drops_arrays();
        let (ledges_render, ledge_render_count) = if ledges_enabled {
            state.sim.pack_ledge_render_array()
        } else {
            ([[0.0; 4]; MAX_LEDGES], 0)
        };

        let desktop_ready = scaled.desktop_blend_enabled;
        let need_drop_carve = fa == FrostAction::RefreezeAll && frost_u != 0 && drop_count > 0;
        let loupe_u = if state.loupe_enabled && state.cursor_in_stage {
            1u32
        } else {
            0u32
        };
        let mut uniforms_final = build_frame_uniforms(
            [wf, hf],
            state.sim_time,
            dt,
            tree_rect,
            scaled.tree_enabled,
            false,
            scaled.accumulate,
            [
                state.sim.cursor_x,
                state.sim.cursor_y,
                state.sim.prev_cursor_x,
                state.sim.prev_cursor_y,
            ],
            stage_wipe,
            if need_drop_carve { FrostAction::None } else { fa },
            desktop_ready,
            if self.light_field.needs_init { 16 } else { 0 },
            [0.0, 0.0],
            [state.backdrop as u32, loupe_u],
            &drops_arr,
            &drop_prev_arr,
            drop_count,
            &ledges_render,
            ledge_render_count,
            [0.0, 0.0, wf, hf],
            [
                state.sim.garland_wind_smooth + state.sim.audio_sway_pos,
                state.sim.garland_wave_phase,
                state.sim.garland_gust_phase,
                if scaled.audio_react_enabled && scaled.audio_react_sparkle && state.sim.audio.active {
                    (state.sim.audio.treble * scaled.audio_react_sensitivity).clamp(0.0, 1.5)
                } else {
                    0.0
                },
            ],
            &scaled,
        );
        let (gp_pos, gp_imp) = state.sim.pack_garland_pluck_arrays();
        uniforms_final.garland_pluck_pos = gp_pos;
        uniforms_final.garland_pluck_imp = gp_imp;
        if !need_drop_carve {
            queue.write_buffer(&self.uniform_buf, 0, bytemuck::bytes_of(&uniforms_final));
        }

        let _all_pv_pipes_ready = overlay
            .shared
            .ensure_needed_pipelines(&scaled, false, false, true);

        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("pv_encoder"),
        });

        let pv_pipes_opt = overlay.preview_pipes_ready();

        // 1. Sandbox backdrop -> bg_tex
        if let Some(pv_pipes) = pv_pipes_opt {
            run_fullscreen_pass(
                &mut encoder,
                "pv_bg_pass",
                &self.bg_view,
                &pv_pipes.preview_bg_pipeline,
                &self.uniform_bg,
                None,
            );
        }

        // 2. Frost wipe / drops mask simulation
        if need_drop_carve {
            if let Some(sim_pipe) = overlay.frost_sim_pipeline_ready() {
                let mut reset_u = uniforms_final;
                reset_u.u9_u[2] = FrostAction::RefreezeAll as u32;
                queue.write_buffer(&self.uniform_buf, 0, bytemuck::bytes_of(&reset_u));
                let mut reset_enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("pv_frost_reset_enc"),
                });
                run_frost_sim_step(
                    &mut reset_enc,
                    &self.frost_views,
                    &self.frost_mask_bgs,
                    &mut self.frost_ping,
                    sim_pipe,
                    &self.uniform_bg,
                    true,
                );
                queue.submit(std::iter::once(reset_enc.finish()));
                queue.write_buffer(&self.uniform_buf, 0, bytemuck::bytes_of(&uniforms_final));
            }
        }
        let run_pv_frost_sim =
            (!state.paused && frost_u != 0) || fa != FrostAction::None || (frost_u != 0 && stage_wipe);
        let active_frost_idx = if run_pv_frost_sim {
            if let Some(sim_pipe) = overlay.frost_sim_pipeline_ready() {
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

        // 3. Garland additive glow -> glow_tex
        {
            let mut rp = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("pv_glow_pass"),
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
                if let Some(gp) = overlay.garland_pipes_ready() {
                    rp.set_pipeline(&gp.glow_pipeline);
                    rp.set_bind_group(0, &self.uniform_bg, &[]);
                    rp.set_vertex_buffer(0, self.bulb_buf.slice(..));
                    rp.draw(0..6, 0..(self.bulb_inst_scratch.len() as u32));
                }
            }
        }

        // 3B. Volumetric LightField -> light_field
        let active_light_idx = if let Some(light_pipes) = overlay.light_pipes_ready() {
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

        // 3C. Real GPU snow compute physics & drifts simulation
        let sim_step = self.sim_arena.step(
            &mut encoder,
            queue,
            &overlay.shared,
            &self.light_field.field_snow_bgs[active_light_idx],
            &mut state.sim,
            &scaled,
            state.sim_time,
            dt,
            state.paused,
            false,
        );
        let layer_counts = sim_step.layer_counts;
        let cascade_any = sim_step.cascade_any;
        let active_snow_total: u32 = layer_counts.iter().sum();

        let snow_slices = snow_glass_slices(
            layer_counts,
            scaled.snow_enabled && overlay.snow_step_pipeline_ready().is_some(),
            cascade_any && overlay.snow_step_pipeline_ready().is_some(),
            scaled.snow_glass_layer,
        );

        // 4. Scene elements (pre-scene snow -> tree -> drifts -> window drifts -> wires -> bulbs -> behind-glass snow) -> scene_tex
        {
            let mut rp = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("pv_scene_pass"),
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
                if let Some(pipe) = overlay.snow_scene_pipeline_ready() {
                    rp.set_pipeline(pipe);
                    rp.set_bind_group(0, &self.uniform_bg, &[]);
                    rp.set_bind_group(1, &self.light_field.field_snow_bgs[active_light_idx], &[]);
                    rp.set_index_buffer(overlay.quad_ibuf.slice(..), wgpu::IndexFormat::Uint16);
                    rp.set_vertex_buffer(0, self.snow_buf.slice(..));
                    rp.draw_indexed(0..6, 0, snow_slices.pre_scene_start..snow_slices.pre_scene_end);
                }
            }
            if scaled.tree_enabled {
                if let Some(pipe) = overlay.tree_pipeline_ready() {
                    rp.set_pipeline(pipe);
                    rp.set_bind_group(0, &self.uniform_bg, &[]);
                    rp.set_bind_group(1, &overlay.tree_bg, &[]);
                    rp.set_bind_group(2, &self.light_field.field_snow_bgs[active_light_idx], &[]);
                    rp.draw(0..6, 0..1);
                }
            }
            if scaled.accumulate {
                if let Some(pipe) = overlay.drifts_pipeline_ready() {
                    rp.set_pipeline(pipe);
                    rp.set_bind_group(0, &self.uniform_bg, &[]);
                    rp.set_bind_group(1, &self.bins_bg, &[]);
                    rp.set_bind_group(2, &self.light_field.field_snow_bgs[active_light_idx], &[]);
                    let strip_h = 136u32.min(stage_h);
                    let strip_y = stage_h.saturating_sub(strip_h);
                    rp.set_scissor_rect(0, strip_y, stage_w, strip_h.max(1));
                    rp.draw(0..3, 0..1);
                    rp.set_scissor_rect(0, 0, stage_w, stage_h);
                }
            }
            if ledges_enabled && ledge_render_count > 0 {
                if let Some(pipe) = overlay.window_drifts_pipeline_ready() {
                    rp.set_pipeline(pipe);
                    rp.set_bind_group(0, &self.uniform_bg, &[]);
                    rp.set_bind_group(1, &self.ledge_bins_bg, &[]);
                    rp.set_bind_group(2, &self.light_field.field_snow_bgs[active_light_idx], &[]);
                    rp.draw(0..6, 0..ledge_render_count);
                }
            }
            if self.wire_count > 0 {
                if let Some(gp) = overlay.garland_pipes_ready() {
                    rp.set_pipeline(&gp.wire_pipeline);
                    rp.set_bind_group(0, &self.uniform_bg, &[]);
                    rp.set_bind_group(1, &self.glow_read_bg, &[]);
                    rp.set_vertex_buffer(0, self.wire_buf.slice(..));
                    rp.draw(0..self.wire_count, 0..1);
                }
            }
            if !self.bulb_inst_scratch.is_empty() {
                if let Some(gp) = overlay.garland_pipes_ready() {
                    rp.set_pipeline(&gp.bulb_pipeline);
                    rp.set_bind_group(0, &self.uniform_bg, &[]);
                    rp.set_vertex_buffer(0, self.bulb_buf.slice(..));
                    rp.draw(0..6, 0..(self.bulb_inst_scratch.len() as u32));
                }
            }
            if snow_slices.post_scene_end > snow_slices.post_scene_start
                || snow_slices.cascade_behind_glass
            {
                if let Some(pipe) = overlay.snow_scene_pipeline_ready() {
                    rp.set_pipeline(pipe);
                    rp.set_bind_group(0, &self.uniform_bg, &[]);
                    rp.set_bind_group(1, &self.light_field.field_snow_bgs[active_light_idx], &[]);
                    rp.set_index_buffer(overlay.quad_ibuf.slice(..), wgpu::IndexFormat::Uint16);
                    rp.set_vertex_buffer(0, self.snow_buf.slice(..));
                    if snow_slices.post_scene_end > snow_slices.post_scene_start {
                        rp.draw_indexed(
                            0..6,
                            0,
                            snow_slices.post_scene_start..snow_slices.post_scene_end,
                        );
                    }
                    if snow_slices.cascade_behind_glass {
                        rp.draw_indexed(
                            0..6,
                            0,
                            (crate::sim::MAX_GPU_SNOW as u32)..(TOTAL_GPU_SNOW as u32),
                        );
                    }
                }
            }
        }

        // 5. Dual-Kawase blur pyramid
        if frost_u != 0 && desktop_ready && needs_backdrop_blur(&scaled) {
            if let Some(kp) = overlay.kawase_pipes_ready() {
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
                overlay,
                &self.uniform_bg,
                scaled.frost_crystal_detail,
                scaled.frost_crystal_scale,
                scaled.frost_pattern as u32,
            )
        } else {
            false
        };

        // 6. Composite full stage into offscreen comp_tex (so 2.5x Loupe zooms everything crisply)
        {
            let mut rp = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("pv_comp_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.comp_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });

            if let Some(pv_pipes) = pv_pipes_opt {
                rp.set_pipeline(&pv_pipes.preview_blit_pipeline);
                rp.set_bind_group(0, &self.uniform_bg, &[]);
                rp.set_bind_group(1, &self.bg_tex_bg, &[]);
                rp.draw(0..3, 0..1);

                rp.set_pipeline(&pv_pipes.composite_premul_pipeline);
                rp.set_bind_group(0, &self.uniform_bg, &[]);
                rp.set_bind_group(1, &self.comp_bg, &[]);
                rp.draw(0..3, 0..1);
            }

            if frost_u != 0 && frost_noise_ready {
                if let Some(pipe) = overlay.frost_render_pipeline_ready() {
                    rp.set_pipeline(pipe);
                    rp.set_bind_group(0, &self.uniform_bg, &[]);
                    rp.set_bind_group(1, &self.frost_render_bgs[active_frost_idx], &[]);
                    rp.draw(0..3, 0..1);
                }
            }

            if snow_slices.front_end > snow_slices.front_start || snow_slices.cascade_in_front {
                if let Some(pipe) = overlay.snow_overlay_pipeline_ready() {
                    rp.set_pipeline(pipe);
                    rp.set_bind_group(0, &self.uniform_bg, &[]);
                    rp.set_bind_group(1, &self.light_field.field_snow_bgs[active_light_idx], &[]);
                    rp.set_index_buffer(overlay.quad_ibuf.slice(..), wgpu::IndexFormat::Uint16);
                    rp.set_vertex_buffer(0, self.snow_buf.slice(..));
                    if snow_slices.front_end > snow_slices.front_start {
                        rp.draw_indexed(0..6, 0, snow_slices.front_start..snow_slices.front_end);
                    }
                    if snow_slices.cascade_in_front {
                        rp.draw_indexed(
                            0..6,
                            0,
                            (crate::sim::MAX_GPU_SNOW as u32)..(TOTAL_GPU_SNOW as u32),
                        );
                    }
                }
            }
        }

        // 7. Prepare Preview toolbar egui HUD + acquire swapchain frame
        let mut full_output = state.draw_toolbar_egui(window, settings, overlay_paused, active_snow_total);
        let platform_output = std::mem::take(&mut full_output.platform_output);
        state.egui_winit.handle_platform_output(window, platform_output);
        let shapes = std::mem::take(&mut full_output.shapes);
        let paint_jobs = state.egui_ctx.tessellate(shapes, ppp);
        for (id, deltas) in full_output.textures_delta.set.drain() {
            for delta in deltas {
                self.egui_renderer.update_texture(device, queue, id, &delta);
            }
        }
        let screen_descriptor = egui_wgpu::ScreenDescriptor {
            size_in_pixels: [self.config.width.max(1), self.config.height.max(1)],
            pixels_per_point: ppp,
        };
        let extra_cmds = self.egui_renderer.update_buffers(
            device,
            queue,
            &mut encoder,
            &paint_jobs,
            &screen_descriptor,
        );

        let frame = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(f)
            | wgpu::CurrentSurfaceTexture::Suboptimal(f) => Some(f),
            wgpu::CurrentSurfaceTexture::Lost | wgpu::CurrentSurfaceTexture::Outdated => {
                self.surface.configure(device, &self.config);
                None
            }
            _ => None,
        };

        if let Some(frame) = frame {
            let frame_view = frame
                .texture
                .create_view(&wgpu::TextureViewDescriptor::default());
            self.encode_present_and_hud(
                &mut encoder,
                &frame_view,
                overlay,
                &paint_jobs,
                &screen_descriptor,
                stage_w,
                stage_h,
                bar_h_px,
            );
            queue.submit(extra_cmds.into_iter().chain(std::iter::once(encoder.finish())));
            queue.present(frame);
        } else {
            queue.submit(extra_cmds.into_iter().chain(std::iter::once(encoder.finish())));
        }

        if let Some(out_path) = dump_out_path {
            let dw = self.config.width.max(1);
            let dh = self.config.height.max(1);
            let (dump_tex, dump_view) = create_target_tex(
                device,
                "pv_dump_tex",
                dw,
                dh,
                self.config.format,
            );
            let mut d_enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("pv_dump_enc"),
            });
            self.encode_present_and_hud(
                &mut d_enc,
                &dump_view,
                overlay,
                &paint_jobs,
                &screen_descriptor,
                stage_w,
                stage_h,
                bar_h_px,
            );
            queue.submit(std::iter::once(d_enc.finish()));
            save_texture_to_png(device, queue, &dump_tex, dw, dh, self.config.format, out_path);
        }

        for id in full_output.textures_delta.free.drain() {
            self.egui_renderer.free_texture(&id);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn encode_present_and_hud(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        target_view: &wgpu::TextureView,
        overlay: &OverlayGpu,
        paint_jobs: &[egui::ClippedPrimitive],
        screen_descriptor: &egui_wgpu::ScreenDescriptor,
        stage_w: u32,
        stage_h: u32,
        bar_h_px: u32,
    ) {
        {
            let mut rp = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("pv_present_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: 0.059,
                            g: 0.078,
                            b: 0.106,
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            rp.set_viewport(
                0.0,
                bar_h_px as f32,
                stage_w as f32,
                stage_h as f32,
                0.0,
                1.0,
            );
            if let Some(pv_pipes) = overlay.preview_pipes_ready() {
                rp.set_pipeline(&pv_pipes.preview_present_pipeline);
                rp.set_bind_group(0, &self.uniform_bg, &[]);
                rp.set_bind_group(1, &self.comp_tex_bg, &[]);
                rp.draw(0..3, 0..1);
            }
        }

        {
            let mut rp = encoder
                .begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("pv_egui_pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: target_view,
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
                })
                .forget_lifetime();
            self.egui_renderer
                .render(&mut rp, paint_jobs, screen_descriptor);
        }
    }
}

pub struct PreviewRuntime {
    pub window: std::sync::Arc<Window>,
    pub gpu: PreviewGpu,
    pub state: PreviewState,
    pub visible: bool,
    pub next_tick: Instant,
    pub dumped: bool,
}

fn scaled_preview_settings(w: f32, h: f32, src: &Settings) -> Settings {
    let mut s = src.clone();
    if s.snow_enabled && s.snow_amount > 0 {
        let area_ratio = ((w * h) / (1920.0 * 1080.0)).clamp(0.18, 0.55);
        s.snow_amount = ((s.snow_amount as f32) * area_ratio)
            .round()
            .clamp(18.0, 2800.0) as u32;
    } else {
        s.snow_amount = 0;
    }
    s
}

fn preview_tree_rect(w: f32, h: f32, settings: &Settings) -> TreeRect {
    let aspect = (settings.tree_width / settings.tree_height.max(1.0)).clamp(0.4, 2.0);
    let th = (h * 0.50).clamp(84.0, 240.0);
    let tw = (th * aspect).clamp(60.0, (w * 0.36).max(60.0));
    TreeRect {
        x: (w - tw - 14.0).max(w * 0.62).min((w - tw - 6.0).max(8.0)),
        y: (h - th - 6.0).max(8.0),
        w: tw,
        h: th,
    }
}

fn preview_mock_ledge_coords(w: f32, h: f32) -> (f32, f32, f32) {
    let x0 = (w * 0.14).floor();
    let x1 = (w * 0.60).floor().max(x0 + 40.0);
    let y0 = (h * 0.43).floor();
    (x0, y0, x1)
}

fn build_starter_bottom_bins(len: usize) -> Vec<f32> {
    let mut bins = Vec::with_capacity(len);
    for i in 0..len {
        let u = i as f32 / (len.saturating_sub(1).max(1)) as f32;
        let h = 5.5 + 11.5 * (u * std::f32::consts::PI).sin() + 4.5 * (u * 7.5).sin().abs();
        bins.push(h);
    }
    bins
}

fn build_starter_ledge_bins(len: usize, w: f32, x0: f32, x1: f32) -> Vec<f32> {
    let mut bins = vec![0.0f32; len];
    let span = (x1 - x0).max(1.0);
    for (i, slot) in bins.iter_mut().enumerate() {
        let px = ((i as f32 + 0.5) / len.max(1) as f32) * w;
        if px >= x0 && px <= x1 {
            let u = (px - x0) / span;
            let bump = 3.0 + 4.8 * (u * std::f32::consts::PI).sin() + 1.8 * (u * 10.0).sin().abs();
            *slot = bump.min(11.0);
        }
    }
    bins
}

