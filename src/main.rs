#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod audio_react;
mod desktop_cap;
mod gpu;
mod hotkeys;
mod preview;
mod settings;
mod sim;
mod sys_events;
mod tree_assets;
mod ui;
mod win_util;

use audio_react::{AudioLevels, AudioReactor};
use gpu::{DesktopBackdropMode, FrostAction, GpuContext, OverlayGpu, OverlayRenderStats};
use hotkeys::{HotkeyAction, HotkeyDesired, HotkeyManager};
use preview::{PreviewGpu, PreviewRuntime, PreviewState};
use settings::{
    delete_profile, export_settings_file, import_settings_file, list_profiles, load_profile,
    load_settings, save_profile, save_settings, DriftTaskbarMode, FrostMode, GarlandLayout,
    OverlayLayerMode, RenderQuality, Settings,
};
use sim::{Simulation, MAX_LEDGES};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};
use sys_events::{
    apply_system_modulation, current_diurnal_mood, step_idle_freeze_progress, UpdateChecker,
    WeatherWorker,
};
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};
use tray_icon::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use ui::{
    apply_winter_theme, draw_settings_ui, SystemLoadInfo, UiAction, UiLiveTelemetry, UiState,
};
use win_util::{
    acquire_single_instance, build_taskbar_icon, build_tray_icon, build_window_icon,
    collect_window_ledges,
    configure_overlay_window_win32, cursor_local_pos, cursor_screen_pos,
    ensure_overlays_above_taskbar, ensure_overlays_desktop_only, enumerate_monitors,
    find_desktop_host_hwnd, install_modal_keepalive_timer, is_fullscreen_app_active,
    is_in_modal_loop, is_left_mouse_down, lift_ui_above_overlays, move_resize_overlay,
    notify_about_to_wait_alive, open_github_url, overlay_clickthrough_check,
    resolve_target_monitors, round_window_corners,
    set_exclude_from_capture, set_window_border_color, show_message_box, system_idle_seconds,
    uninstall_modal_keepalive_timer, update_modal_keepalive_targets, MonitorInfo,
    ProcessPerfSampler,
};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition, PhysicalSize};
use winit::event::{ElementState, MouseButton as WinitMouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::keyboard::{Key, NamedKey};
use winit::platform::windows::WindowAttributesExtWindows;
use winit::window::{Window, WindowAttributes, WindowId, WindowLevel};

#[derive(Debug)]
enum UserEvent {
    TrayIcon(TrayIconEvent),
    TrayMenu(MenuEvent),
    Hotkey(HotkeyAction),
}

struct VerifyConfig {
    seconds: Option<f32>,
    log_path: Option<PathBuf>,
    ui_dump_dir: Option<PathBuf>,
    /// Pixel height for UI dumps; taller than the window shows each tab in full.
    ui_dump_height: Option<u32>,
    /// UI dumps with every collapsible block open.
    ui_expand_all: bool,
    preview_dump_dir: Option<PathBuf>,
    open_preview: bool,
    all_monitors: bool,
    desktop_only: bool,
    snow_amount: Option<u32>,
    quality: Option<RenderQuality>,
    audio_demo: bool,
    ui_theme: Option<settings::UiTheme>,
    clean_start: bool,
    low_end: bool,
}

fn parse_verify_args() -> VerifyConfig {
    let mut seconds = None;
    let mut log_path = None;
    let mut ui_dump_dir = None;
    let mut ui_dump_height = None;
    let mut ui_expand_all = false;
    let mut preview_dump_dir = None;
    let mut open_preview = false;
    let mut all_monitors = false;
    let mut desktop_only = false;
    let mut snow_amount = None;
    let mut quality = None;
    let mut audio_demo = false;
    let mut ui_theme = None;
    let mut clean_start = false;
    let mut low_end = false;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--verify-seconds" {
            if let Some(val) = args.next() {
                if let Ok(sec) = val.parse::<f32>() {
                    seconds = Some(sec.max(0.2));
                }
            }
        } else if let Some(rest) = arg.strip_prefix("--verify-seconds=") {
            if let Ok(sec) = rest.parse::<f32>() {
                seconds = Some(sec.max(0.2));
            }
        } else if arg == "--verify-log" {
            if let Some(p) = args.next() {
                log_path = Some(PathBuf::from(p));
            }
        } else if arg == "--verify-ui-dump" {
            if let Some(p) = args.next() {
                ui_dump_dir = Some(PathBuf::from(p));
            }
        } else if arg == "--verify-ui-expand-all" {
            ui_expand_all = true;
        } else if arg == "--verify-ui-dump-height" {
            if let Some(val) = args.next() {
                ui_dump_height = val.parse::<u32>().ok().map(|h| h.clamp(200, 8000));
            }
        } else if arg == "--verify-preview-dump" {
            if let Some(p) = args.next() {
                preview_dump_dir = Some(PathBuf::from(p));
                open_preview = true;
            }
        } else if arg == "--verify-preview" {
            open_preview = true;
        } else if arg == "--verify-all-monitors" {
            all_monitors = true;
        } else if arg == "--verify-desktop-only" {
            desktop_only = true;
        } else if arg == "--verify-audio-demo" {
            audio_demo = true;
        } else if arg == "--verify-clean-start" {
            clean_start = true;
        } else if arg == "--verify-low-end" {
            low_end = true;
        } else if arg == "--verify-ui-theme" {
            ui_theme = match args.next().as_deref() {
                Some("frost") => Some(settings::UiTheme::FrostNight),
                Some("morning") => Some(settings::UiTheme::WinterMorning),
                Some("crimson" | "red" | "festive") => Some(settings::UiTheme::FestiveCrimson),
                Some("custom") => Some(settings::UiTheme::Custom),
                Some("warm") => Some(settings::UiTheme::WarmEvening),
                _ => None,
            };
        } else if arg == "--verify-snow" {
            if let Some(val) = args.next() {
                if let Ok(n) = val.parse::<u32>() {
                    snow_amount = Some(n.min(6000));
                }
            }
        } else if arg == "--verify-quality" {
            if let Some(val) = args.next() {
                quality = match val.as_str() {
                    "high" => Some(RenderQuality::High),
                    "balanced" => Some(RenderQuality::Balanced),
                    "performance" => Some(RenderQuality::Performance),
                    _ => None,
                };
            }
        }
    }
    VerifyConfig {
        seconds,
        log_path,
        ui_dump_dir,
        ui_dump_height,
        ui_expand_all,
        preview_dump_dir,
        open_preview,
        all_monitors,
        desktop_only,
        snow_amount,
        quality,
        audio_demo,
        ui_theme,
        clean_start,
        low_end,
    }
}

fn demo_audio_levels(t: f32) -> AudioLevels {
    let mut bands = [0.0f32; audio_react::AUDIO_BANDS];
    let mut bands_l = [0.0f32; audio_react::AUDIO_BANDS];
    let mut bands_r = [0.0f32; audio_react::AUDIO_BANDS];
    let mut peak_bands = [0.0f32; audio_react::AUDIO_BANDS];
    for i in 0..audio_react::AUDIO_BANDS {
        let fi = i as f32;
        let shape = (1.0 - fi * 0.032) * (0.42 + 0.48 * (t * 4.2 - fi * 0.45).sin().abs());
        let val = shape.clamp(0.08, 0.96);
        bands[i] = val;
        bands_l[i] = (val * (0.85 + 0.25 * (t * 2.3 + fi * 0.3).sin())).clamp(0.05, 0.98);
        bands_r[i] = (val * (0.85 - 0.25 * (t * 2.3 + fi * 0.3).sin())).clamp(0.05, 0.98);
        peak_bands[i] = (val + 0.14).clamp(0.15, 0.98);
    }
    let beat_cycle = (t * 2.1).fract();
    let pulse = (1.0 - beat_cycle * 3.0).clamp(0.0, 1.0);
    AudioLevels {
        bass: (0.48 + pulse * 0.46).clamp(0.0, 1.0),
        mid: (0.52 + 0.24 * (t * 2.7).sin()).clamp(0.0, 1.0),
        treble: (0.44 + 0.36 * (t * 6.5).sin().abs()).clamp(0.0, 1.0),
        level: 0.72,
        peak_level: 0.88,
        pulse,
        beat_seq: (t * 2.1).floor() as u32 + 1,
        beat_strength: pulse.max(0.70),
        beat_kind: if pulse > 0.35 { 1 } else { 0 },
        drop_seq: if beat_cycle < 0.45 { 1 } else { 0 },
        drop_energy: if beat_cycle < 0.45 { 0.68 } else { 0.15 },
        pan: (t * 1.4).sin() * 0.52,
        bands,
        bands_l,
        bands_r,
        peak_bands,
        active: true,
    }
}

struct TrayHandles {
    _tray: TrayIcon,
    open_ui: MenuItem,
    open_preview: MenuItem,
    toggle_overlay_pause: CheckMenuItem,
    toggle_desktop_only: CheckMenuItem,
    toggle_snow: CheckMenuItem,
    toggle_garland: CheckMenuItem,
    toggle_frost: CheckMenuItem,
    toggle_tree: CheckMenuItem,
    toggle_edit_tree: CheckMenuItem,
    refreeze_frost: MenuItem,
    clear_frost: MenuItem,
    melt_snow: MenuItem,
    profile_submenu: Submenu,
    profile_items: Vec<(String, CheckMenuItem)>,
    quit: MenuItem,
}

impl TrayHandles {
    fn sync(&self, settings: &Settings, edit_mode: bool, overlay_paused: bool) {
        self.toggle_overlay_pause.set_checked(overlay_paused);
        self.toggle_desktop_only
            .set_checked(settings.overlay_layer_mode == OverlayLayerMode::DesktopOnly);
        self.toggle_snow.set_checked(settings.snow_enabled);
        self.toggle_garland.set_checked(settings.garland_enabled);
        self.toggle_frost
            .set_checked(settings.frost_mode != FrostMode::Off);
        self.toggle_tree.set_checked(settings.tree_enabled);
        self.toggle_edit_tree.set_checked(edit_mode);
        for (name, item) in &self.profile_items {
            item.set_checked(*name == settings.active_profile);
        }
    }

    fn rebuild_profiles(&mut self, profiles: &[String], active: &str) {
        for (_, item) in self.profile_items.drain(..) {
            let _ = self.profile_submenu.remove(&item);
        }
        for name in profiles {
            let item = CheckMenuItem::new(name, true, name == active, None);
            let _ = self.profile_submenu.append(&item);
            self.profile_items.push((name.clone(), item));
        }
    }
}

struct SecondaryOverlaySlot {
    mon: MonitorInfo,
    window: Arc<Window>,
    gpu: OverlayGpu,
    sim: Simulation,
    last_sim_tick: Instant,
    next_overlay_tick: Instant,
    pending_frost_action: FrostAction,
    wda_excluded: bool,
    backdrop_refresh_until: Option<Instant>,
    last_ledge_poll: Instant,
    prev_ledges_enabled: bool,
}

struct Runtime {
    monitors_catalog: Vec<MonitorInfo>,
    primary_mon: MonitorInfo,
    overlay_window: Arc<Window>,
    ui_window: Arc<Window>,
    gpu: GpuContext,
    sim: Simulation,
    secondary_slots: Vec<SecondaryOverlaySlot>,
    tree_image_cache: tree_assets::TreeImageData,
    egui_ctx: egui::Context,
    egui_winit: egui_winit::State,
    ui_state: UiState,
    tray: Option<TrayHandles>,
    preview: Option<PreviewRuntime>,

    audio: AudioReactor,
    weather: WeatherWorker,
    updater: UpdateChecker,
    hotkeys: Option<HotkeyManager>,
    last_active_frost_mode: FrostMode,

    start_time: Instant,
    last_sim_tick: Instant,
    next_overlay_tick: Instant,
    next_ui_tick: Instant,
    last_ui_render: Instant,
    ui_pointer_down: bool,

    edit_mode: bool,
    edit_cursor: (f32, f32),
    edit_drag_offset: Option<(f32, f32)>,

    pending_frost_action: FrostAction,
    wda_excluded: bool,
    backdrop_refresh_until: Option<Instant>,
    ui_visible: bool,
    want_toggle_preview: bool,
    want_reconcile_monitors: bool,
    config_dirty_since: Option<Instant>,
    paused_by_fullscreen: bool,
    overlay_paused_by_user: bool,
    last_fullscreen_check: Instant,
    last_monitor_poll: Instant,
    last_zorder_check: Instant,
    last_ledge_poll: Instant,
    prev_ledges_enabled: bool,
    idle_seconds: f32,
    idle_freeze_progress: f32,
    idle_freeze_test_mode: bool,
    last_idle_poll: Instant,
    last_idle_step: Instant,

    frames_overlay: u64,
    frames_ui: u64,
    frames_preview: u64,
    verify_steady_start: Option<Instant>,
    ui_dumped: bool,

    perf_sampler: ProcessPerfSampler,
    vram_used_mb: Option<f32>,
    vram_budget_mb: Option<f32>,
    last_vram_poll: Instant,
    ov_fps_ema: f32,
    last_ov_frame_ts: Instant,
    pv_fps_ema: f32,
    last_pv_frame_ts: Instant,
    last_sim_ms: f32,
    last_cap_ms: f32,
    last_gpu_submit_ms: f32,
    last_render_stats: OverlayRenderStats,
}

fn overlay_window_attrs(mon: &MonitorInfo, topmost: bool) -> WindowAttributes {
    WindowAttributes::default()
        .with_title("AmbientDesk Overlay")
        .with_inner_size(PhysicalSize::new(mon.overlay_width(), mon.overlay_height()))
        .with_position(PhysicalPosition::new(mon.x, mon.y))
        .with_transparent(true)
        .with_decorations(false)
        .with_resizable(false)
        .with_window_level(if topmost {
            WindowLevel::AlwaysOnTop
        } else {
            WindowLevel::Normal
        })
        .with_no_redirection_bitmap(true)
        .with_skip_taskbar(true)
        .with_drag_and_drop(false)
        .with_undecorated_shadow(false)
}

fn hotkey_desired_from_settings(s: &Settings) -> HotkeyDesired {
    HotkeyDesired {
        enabled: s.hotkeys_enabled,
        combos: [
            s.hotkey_toggle_snow.clone(),
            s.hotkey_toggle_frost.clone(),
            s.hotkey_melt_snow.clone(),
            s.hotkey_next_profile.clone(),
        ],
    }
}

fn scale_settings_for_secondary(eff: &Settings, scale: f32) -> Settings {
    let k = scale.clamp(0.25, 1.20);
    let mut s = eff.clone();
    s.tree_enabled = false;
    s.snow_amount = ((s.snow_amount as f32) * k).clamp(40.0, 8000.0) as u32;
    s.snow_opacity = (s.snow_opacity * (0.65 + 0.35 * k)).clamp(0.08, 1.0);
    s.scene_glow = (s.scene_glow * k).clamp(0.0, 2.4);
    s.halo_opacity = (s.halo_opacity * k).clamp(0.0, 1.0);
    s.frost_opacity = (s.frost_opacity * k).clamp(0.0, 1.0);
    s.cond_opacity = (s.cond_opacity * k).clamp(0.0, 1.0);
    s
}

struct App {
    settings: Settings,
    startup_notice: Option<String>,
    verify: VerifyConfig,
    proxy: EventLoopProxy<UserEvent>,
    rt: Option<Runtime>,
    should_exit: bool,
}

impl App {
    fn new(
        settings: Settings,
        startup_notice: Option<String>,
        verify: VerifyConfig,
        proxy: EventLoopProxy<UserEvent>,
    ) -> Self {
        Self {
            settings,
            startup_notice,
            verify,
            proxy,
            rt: None,
            should_exit: false,
        }
    }

    fn init_runtime(&mut self, event_loop: &ActiveEventLoop) {
        if self.rt.is_some() {
            return;
        }

        let monitors_catalog = enumerate_monitors();
        let target_monitors = resolve_target_monitors(
            &monitors_catalog,
            self.settings.monitor_mode,
            &self.settings.target_monitor_id,
        );
        let mon0 = target_monitors[0].clone();
        let (ox, oy, ow, oh) = (mon0.x, mon0.y, mon0.overlay_width(), mon0.overlay_height());

        let overlay_topmost = self.settings.overlay_layer_mode == OverlayLayerMode::AlwaysOnTop;
        let overlay_window = Arc::new(
            event_loop
                .create_window(overlay_window_attrs(&mon0, overlay_topmost))
                .expect("create overlay window"),
        );
        configure_overlay_window_win32(&overlay_window, false, overlay_topmost);
        let safe_game = self.settings.safe_gaming_overlay;
        let initial_need_refresh = !safe_game
            && self.verify.seconds.is_none()
            && self.settings.desktop_blend_enabled
            && self.settings.allow_capture
            && self.settings.freeze_backdrop_for_capture;
        let want_exclude = !safe_game
            && self.settings.desktop_blend_enabled
            && (!self.settings.allow_capture || initial_need_refresh);
        let wda_excluded = if want_exclude {
            set_exclude_from_capture(&overlay_window, true)
        } else {
            false
        };
        let backdrop_refresh_until = if initial_need_refresh && wda_excluded {
            Some(Instant::now() + Duration::from_millis(90))
        } else {
            None
        };

        let ui_pos_x = (ox + (ow as i32 - 504).max(24)).max(24);
        let ui_pos_y = oy + 44;
        let ui_level = if self.settings.always_on_top_ui {
            WindowLevel::AlwaysOnTop
        } else {
            WindowLevel::Normal
        };

        let ui_attrs = WindowAttributes::default()
            .with_title("AmbientDesk - Snow Season (0.5.1 Beta Ru)")
            .with_inner_size(LogicalSize::new(468.0, 780.0))
            .with_min_inner_size(LogicalSize::new(430.0, 560.0))
            .with_position(PhysicalPosition::new(ui_pos_x, ui_pos_y))
            .with_window_level(ui_level)
            .with_window_icon(build_window_icon())
            .with_taskbar_icon(build_taskbar_icon())
            .with_drag_and_drop(false)
            // The settings window draws its own title bar (see ui::draw_settings_ui).
            .with_decorations(false)
            .with_undecorated_shadow(true);

        let ui_window = Arc::new(
            event_loop
                .create_window(ui_attrs)
                .expect("create settings UI window"),
        );

        let (initial_tree, base_aspect) =
            if let Some(custom) = tree_assets::load_custom_tree_image(&self.settings.tree_custom_path)
            {
                let aspect = custom.height.max(1) as f32 / custom.width.max(1) as f32;
                (custom, aspect)
            } else {
                self.settings.tree_custom_path.clear();
                (tree_assets::build_default_tree_image(), 370.0 / 280.0)
            };

        let mut sim = Simulation::new(ow as f32, oh as f32, &self.settings);
        sim.set_work_rect(mon0.work_rect_local(), &self.settings);
        if self.verify.seconds.is_some() {
            eprintln!("[verify] creating GpuContext {}x{}", ow, oh);
        }
        let gpu = GpuContext::new(
            overlay_window.clone(),
            ui_window.clone(),
            &initial_tree,
            sim.bins_count,
            self.settings.render_quality,
            mon0.capture_rect(),
            self.verify.seconds.is_some(),
        );
        if self.verify.seconds.is_some() {
            eprintln!(
                "[verify] GpuContext ready: ov={:?}/{:?}, ui={:?}",
                gpu.overlay.format, gpu.overlay.alpha_mode, gpu.ui.format
            );
        }

        let egui_ctx = egui::Context::default();
        apply_winter_theme(&egui_ctx);
        ui::sync_theme(&egui_ctx, &self.settings);
        let egui_winit = egui_winit::State::new(
            egui_ctx.clone(),
            egui::ViewportId::ROOT,
            &*ui_window,
            Some(ui_window.scale_factor() as f32),
            None,
            Some(gpu.device.limits().max_texture_dimension_2d as usize),
        );

        let profiles_list = list_profiles();
        let tray = if self.verify.seconds.is_some() {
            None
        } else {
            build_tray(&self.settings, &profiles_list)
        };

        let mut ui_state = UiState::default();
        ui_state.window_rounded = round_window_corners(&ui_window);
        ui_state.base_aspect = base_aspect;
        ui_state.profiles_cache = profiles_list;
        ui_state.profile_name_input = self.settings.active_profile.clone();
        if let Some(notice) = self.startup_notice.take() {
            ui_state.status_message = notice;
        }

        let audio = AudioReactor::new(
            self.verify.seconds.is_none() && self.settings.audio_react_enabled,
            self.settings.audio_agc_enabled,
            self.settings.audio_beat_threshold,
        );
        let weather = WeatherWorker::new(
            self.verify.seconds.is_none() && self.settings.weather_sync_enabled,
            self.settings.weather_city.clone(),
        );
        let updater = UpdateChecker::new();
        if self.verify.seconds.is_none() && self.settings.check_updates_on_startup {
            updater.check_async();
        }
        let hotkeys = if self.verify.seconds.is_none() {
            let p = self.proxy.clone();
            Some(HotkeyManager::new(
                hotkey_desired_from_settings(&self.settings),
                move |act| {
                    let _ = p.send_event(UserEvent::Hotkey(act));
                },
            ))
        } else {
            None
        };

        let mut secondary_slots = Vec::new();
        let now = Instant::now();
        for mon in target_monitors.into_iter().skip(1) {
            let win = Arc::new(
                event_loop
                    .create_window(overlay_window_attrs(&mon, overlay_topmost))
                    .expect("create secondary overlay window"),
            );
            configure_overlay_window_win32(&win, false, overlay_topmost);
            let sec_excl = if want_exclude {
                set_exclude_from_capture(&win, true)
            } else {
                false
            };
            let sec_refresh = if initial_need_refresh && sec_excl {
                Some(now + Duration::from_millis(90))
            } else {
                None
            };
            let mut sec_sim = Simulation::new(
                mon.overlay_width() as f32,
                mon.overlay_height() as f32,
                &self.settings,
            );
            sec_sim.set_work_rect(mon.work_rect_local(), &self.settings);
            let sec_gpu = gpu.create_overlay_gpu(
                win.clone(),
                &initial_tree,
                sec_sim.bins_count,
                self.settings.render_quality,
                mon.capture_rect(),
            );
            secondary_slots.push(SecondaryOverlaySlot {
                mon,
                window: win,
                gpu: sec_gpu,
                sim: sec_sim,
                last_sim_tick: now,
                next_overlay_tick: now,
                pending_frost_action: FrostAction::None,
                wda_excluded: sec_excl,
                backdrop_refresh_until: sec_refresh,
                last_ledge_poll: now - Duration::from_millis(40),
                prev_ledges_enabled: self.settings.snow_window_ledges,
            });
        }

        let last_active_frost_mode = if self.settings.frost_mode == FrostMode::Off {
            FrostMode::Both
        } else {
            self.settings.frost_mode
        };

        self.rt = Some(Runtime {
            monitors_catalog,
            primary_mon: mon0,
            overlay_window,
            ui_window,
            gpu,
            sim,
            secondary_slots,
            tree_image_cache: initial_tree,
            egui_ctx,
            egui_winit,
            ui_state,
            tray,
            preview: None,
            audio,
            weather,
            updater,
            hotkeys,
            last_active_frost_mode,
            start_time: now,
            last_sim_tick: now,
            next_overlay_tick: now,
            next_ui_tick: now,
            last_ui_render: now,
            ui_pointer_down: false,
            edit_mode: false,
            edit_cursor: (0.0, 0.0),
            edit_drag_offset: None,
            pending_frost_action: FrostAction::None,
            wda_excluded,
            backdrop_refresh_until,
            ui_visible: true,
            want_toggle_preview: false,
            want_reconcile_monitors: false,
            config_dirty_since: None,
            paused_by_fullscreen: false,
            overlay_paused_by_user: false,
            last_fullscreen_check: now,
            last_monitor_poll: now,
            last_zorder_check: now,
            last_ledge_poll: now - Duration::from_millis(40),
            prev_ledges_enabled: self.settings.snow_window_ledges,
            idle_seconds: 0.0,
            idle_freeze_progress: 0.0,
            idle_freeze_test_mode: false,
            last_idle_poll: now,
            last_idle_step: now,
            frames_overlay: 0,
            frames_ui: 0,
            frames_preview: 0,
            verify_steady_start: None,
            ui_dumped: false,
            perf_sampler: ProcessPerfSampler::new(),
            vram_used_mb: None,
            vram_budget_mb: None,
            last_vram_poll: now - Duration::from_secs(2),
            ov_fps_ema: 0.0,
            last_ov_frame_ts: now,
            pv_fps_ema: 0.0,
            last_pv_frame_ts: now,
            last_sim_ms: 0.0,
            last_cap_ms: 0.0,
            last_gpu_submit_ms: 0.0,
            last_render_stats: OverlayRenderStats::default(),
        });
        if let Some(rt) = &self.rt {
            install_modal_keepalive_timer(&rt.ui_window, 33);
        }
        self.apply_overlay_layer_mode();
        if self.verify.open_preview {
            self.toggle_or_open_preview(event_loop);
        }
    }

    fn apply_overlay_layer_mode(&mut self) {
        let Some(rt) = &mut self.rt else {
            return;
        };
        let topmost = rt.edit_mode
            || self.settings.overlay_layer_mode == OverlayLayerMode::AlwaysOnTop;
        let level = if topmost {
            WindowLevel::AlwaysOnTop
        } else {
            WindowLevel::Normal
        };
        rt.overlay_window.set_window_level(level);
        configure_overlay_window_win32(&rt.overlay_window, rt.edit_mode, topmost);
        for slot in &rt.secondary_slots {
            slot.window.set_window_level(level);
            configure_overlay_window_win32(&slot.window, false, topmost);
        }

        let pv_win = rt.preview.as_ref().filter(|p| p.visible).map(|p| &*p.window);
        let ov_wins: Vec<&Window> = rt.overlay_windows().map(|w| &**w).collect();
        if topmost {
            if !rt.edit_mode
                && self.settings.accumulate
                && self.settings.drift_taskbar_mode == DriftTaskbarMode::OverTaskbar
            {
                ensure_overlays_above_taskbar(
                    &ov_wins,
                    &rt.ui_window,
                    pv_win,
                    self.settings.always_on_top_ui,
                );
            }
            lift_ui_above_overlays(&rt.ui_window, pv_win, self.settings.always_on_top_ui);
        } else {
            ensure_overlays_desktop_only(&ov_wins);
        }
        rt.last_zorder_check = Instant::now();
    }

    fn sync_modal_keepalive_targets(&self) {
        if let Some(rt) = &self.rt {
            let sleep = rt.paused_by_fullscreen || rt.overlay_paused_by_user;
            let pv_active = rt.preview.as_ref().is_some_and(|p| p.visible && !p.state.paused);
            let pv_win = rt.preview.as_ref().map(|p| &*p.window);
            let wins: Vec<&Window> = rt.overlay_windows().map(|w| &**w).collect();
            update_modal_keepalive_targets(&wins, pv_win, !sleep, pv_active);
        }
    }

    fn toggle_frost_master(&mut self) -> bool {
        let Some(rt) = &mut self.rt else {
            return false;
        };
        toggle_frost_mode(&mut self.settings, &mut rt.last_active_frost_mode)
    }

    fn apply_overlay_sleep_state(&mut self, was_sleeping: bool, now: Instant) {
        let Some(rt) = &mut self.rt else {
            return;
        };
        let sleep = rt.paused_by_fullscreen || rt.overlay_paused_by_user;
        let woke_up = !sleep && was_sleeping;
        if sleep != was_sleeping {
            if sleep {
                rt.gpu.overlay.desktop_cap.shutdown(Some(&rt.gpu.device));
                rt.overlay_window.set_visible(false);
                for slot in &mut rt.secondary_slots {
                    slot.gpu.desktop_cap.shutdown(Some(&rt.gpu.device));
                    slot.window.set_visible(false);
                }
            } else {
                rt.overlay_window.set_visible(true);
                rt.last_sim_tick = now;
                rt.next_overlay_tick = now;
                rt.overlay_window.request_redraw();
                for slot in &mut rt.secondary_slots {
                    slot.window.set_visible(true);
                    slot.last_sim_tick = now;
                    slot.next_overlay_tick = now;
                    slot.window.request_redraw();
                }
            }
        }
        if woke_up {
            self.apply_overlay_layer_mode();
        }
        self.sync_modal_keepalive_targets();
    }

    fn toggle_overlay_user_pause(&mut self) {
        let now = Instant::now();
        let was_sleeping = match &mut self.rt {
            Some(rt) => {
                let was = rt.paused_by_fullscreen || rt.overlay_paused_by_user;
                rt.overlay_paused_by_user = !rt.overlay_paused_by_user;
                rt.ui_state.status_message = if rt.overlay_paused_by_user {
                    "Оверлей на экране поставлен на паузу — настраивайте в окне «Превью»".to_owned()
                } else {
                    "Оверлей на экране снова активен".to_owned()
                };
                if let Some(tray) = &rt.tray {
                    tray.sync(&self.settings, rt.edit_mode, rt.overlay_paused_by_user);
                }
                if rt.ui_visible {
                    rt.next_ui_tick = now;
                    rt.ui_window.request_redraw();
                }
                was
            }
            None => return,
        };
        self.apply_overlay_sleep_state(was_sleeping, now);
        self.request_preview_redraw();
    }

    fn toggle_or_open_preview(&mut self, event_loop: &ActiveEventLoop) {
        let Some(rt) = &mut self.rt else {
            return;
        };
        if let Some(pv) = &mut rt.preview {
            pv.visible = !pv.visible;
            pv.window.set_visible(pv.visible);
            if pv.visible {
                pv.state.last_tick = Instant::now();
                pv.next_tick = Instant::now();
                pv.window.set_minimized(false);
                pv.window.focus_window();
                pv.window.request_redraw();
            }
        } else {
            let level = if self.settings.always_on_top_ui {
                WindowLevel::AlwaysOnTop
            } else {
                WindowLevel::Normal
            };
            let pos = match rt.ui_window.outer_position() {
                Ok(p) if p.x >= 870 => PhysicalPosition::new(p.x - 860, p.y.max(24)),
                Ok(p) => {
                    let ui_w = rt.ui_window.outer_size().width as i32;
                    PhysicalPosition::new(p.x + ui_w + 16, p.y.max(24))
                }
                Err(_) => PhysicalPosition::new(48, 48),
            };
            let attrs = WindowAttributes::default()
                .with_title("AmbientDesk — Snow Season · Предпросмотр")
                .with_inner_size(LogicalSize::new(840.0, 520.0))
                .with_min_inner_size(LogicalSize::new(520.0, 340.0))
                .with_position(pos)
                .with_window_level(level)
                .with_window_icon(build_window_icon())
                .with_taskbar_icon(build_taskbar_icon())
                .with_drag_and_drop(false);
            let window = Arc::new(
                event_loop
                    .create_window(attrs)
                    .expect("create preview window"),
            );
            let (surface, config) = rt.gpu.create_preview_surface(window.clone());
            let initial_ppp = window.scale_factor() as f32;
            let (stage_w, stage_h, bar_h_px) =
                PreviewGpu::compute_stage_layout(config.width, config.height, initial_ppp);
            let gpu = PreviewGpu::new(
                &rt.gpu.device,
                &rt.gpu.overlay,
                surface,
                config,
                initial_ppp,
                self.settings.render_quality,
            );
            let state = PreviewState::new(
                &window,
                rt.gpu.device.limits().max_texture_dimension_2d as usize,
                stage_w,
                stage_h,
                bar_h_px,
                &self.settings,
            );
            window.request_redraw();
            rt.preview = Some(PreviewRuntime {
                window,
                gpu,
                state,
                visible: true,
                next_tick: Instant::now(),
                dumped: false,
            });
        }
        if rt.ui_visible {
            rt.next_ui_tick = Instant::now();
            rt.ui_window.request_redraw();
        }
    }

    fn apply_desktop_blend_setting(&mut self) {
        let Some(rt) = &mut self.rt else {
            return;
        };
        let device = &rt.gpu.device;
        let safe_game = self.settings.safe_gaming_overlay;
        let blend_on = self.settings.desktop_blend_enabled && !safe_game;
        let allow_cap = self.settings.allow_capture || safe_game;
        let freeze = self.settings.freeze_backdrop_for_capture && !safe_game;

        let apply_one = |win: &Window,
                         cap: &mut desktop_cap::DesktopCapturer,
                         wda: &mut bool,
                         refresh_until: &mut Option<Instant>| {
            *refresh_until = None;
            if !blend_on {
                let _ = set_exclude_from_capture(win, false);
                *wda = false;
                cap.shutdown(Some(device));
            } else if allow_cap {
                if freeze {
                    if cap.has_valid_frame {
                        let _ = set_exclude_from_capture(win, false);
                        *wda = false;
                    } else {
                        let ok = set_exclude_from_capture(win, true);
                        *wda = ok;
                        if ok {
                            *refresh_until = Some(Instant::now() + Duration::from_millis(95));
                        }
                    }
                } else {
                    let _ = set_exclude_from_capture(win, false);
                    *wda = false;
                    cap.shutdown(Some(device));
                }
            } else {
                *wda = set_exclude_from_capture(win, true);
            }
        };

        apply_one(
            &rt.overlay_window,
            &mut rt.gpu.overlay.desktop_cap,
            &mut rt.wda_excluded,
            &mut rt.backdrop_refresh_until,
        );
        for slot in &mut rt.secondary_slots {
            apply_one(
                &slot.window,
                &mut slot.gpu.desktop_cap,
                &mut slot.wda_excluded,
                &mut slot.backdrop_refresh_until,
            );
        }

        rt.ui_state.status_message = if safe_game {
            "Безопасный режим поверх игр: WDA снят, захват экрана, клики и опрос окон отключены".to_owned()
        } else if !blend_on {
            "Захват экрана выключен — свет накладывается в лёгком режиме".to_owned()
        } else if allow_cap {
            if freeze {
                if rt.gpu.overlay.desktop_cap.has_valid_frame {
                    "Оверлей видим на скриншотах и OBS (фон заморожен для блюра)".to_owned()
                } else {
                    "Готовлю снимок фона для скриншота с блюром...".to_owned()
                }
            } else {
                "Режим живой демонстрации (OBS / Discord): видим на любом окне".to_owned()
            }
        } else if !rt.wda_excluded {
            "Windows не разрешила WDA_EXCLUDEFROMCAPTURE — включён безопасный режим".to_owned()
        } else {
            "Полноценное наложение света, блюра и преломления на экран Windows включено".to_owned()
        };
    }

    fn reconcile_monitors(&mut self, event_loop: &ActiveEventLoop) {
        let Some(rt) = &mut self.rt else {
            return;
        };
        rt.monitors_catalog = enumerate_monitors();
        let targets = resolve_target_monitors(
            &rt.monitors_catalog,
            self.settings.monitor_mode,
            &self.settings.target_monitor_id,
        );
        let overlay_topmost = rt.edit_mode
            || self.settings.overlay_layer_mode == OverlayLayerMode::AlwaysOnTop;
        let mon0 = targets[0].clone();
        if rt.primary_mon != mon0 {
            let geom_changed = !rt.primary_mon.same_geometry(&mon0);
            rt.primary_mon = mon0.clone();
            if geom_changed {
                move_resize_overlay(
                    &rt.overlay_window,
                    mon0.x,
                    mon0.y,
                    mon0.overlay_width(),
                    mon0.overlay_height(),
                    overlay_topmost,
                );
                rt.sim.resize(
                    mon0.overlay_width() as f32,
                    mon0.overlay_height() as f32,
                    &self.settings,
                );
                rt.gpu.resize_overlay(
                    mon0.overlay_width(),
                    mon0.overlay_height(),
                    rt.sim.bins_count,
                );
                rt.gpu
                    .overlay
                    .desktop_cap
                    .set_monitor_rect(Some(&rt.gpu.device), mon0.capture_rect());
                rt.pending_frost_action = FrostAction::RefreezeAll;
            }
            rt.sim.set_work_rect(mon0.work_rect_local(), &self.settings);
        }

        let desired_sec = targets.len().saturating_sub(1);
        if rt.secondary_slots.len() > desired_sec {
            for slot in &mut rt.secondary_slots[desired_sec..] {
                slot.gpu.desktop_cap.shutdown(Some(&rt.gpu.device));
            }
            let _ = rt.gpu.device.poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: Some(Duration::from_millis(50)),
            });
            rt.secondary_slots.truncate(desired_sec);
        }

        let now = Instant::now();
        for (i, mon) in targets.into_iter().skip(1).enumerate() {
            if let Some(slot) = rt.secondary_slots.get_mut(i) {
                if slot.mon != mon {
                    let geom_changed = !slot.mon.same_geometry(&mon);
                    slot.mon = mon.clone();
                    if geom_changed {
                        move_resize_overlay(
                            &slot.window,
                            mon.x,
                            mon.y,
                            mon.overlay_width(),
                            mon.overlay_height(),
                            overlay_topmost,
                        );
                        slot.sim.resize(
                            mon.overlay_width() as f32,
                            mon.overlay_height() as f32,
                            &self.settings,
                        );
                        slot.gpu.resize(
                            &rt.gpu.device,
                            &rt.gpu.queue,
                            mon.overlay_width(),
                            mon.overlay_height(),
                            slot.sim.bins_count,
                        );
                        slot.gpu
                            .desktop_cap
                            .set_monitor_rect(Some(&rt.gpu.device), mon.capture_rect());
                        slot.pending_frost_action = FrostAction::RefreezeAll;
                    }
                    slot.sim.set_work_rect(mon.work_rect_local(), &self.settings);
                }
            } else {
                let win = Arc::new(
                    event_loop
                        .create_window(overlay_window_attrs(&mon, overlay_topmost))
                        .expect("create secondary overlay window"),
                );
                configure_overlay_window_win32(&win, false, overlay_topmost);
                let mut sim = Simulation::new(
                    mon.overlay_width() as f32,
                    mon.overlay_height() as f32,
                    &self.settings,
                );
                sim.set_work_rect(mon.work_rect_local(), &self.settings);
                let gpu = rt.gpu.create_overlay_gpu(
                    win.clone(),
                    &rt.tree_image_cache,
                    sim.bins_count,
                    self.settings.render_quality,
                    mon.capture_rect(),
                );
                rt.secondary_slots.push(SecondaryOverlaySlot {
                    mon,
                    window: win,
                    gpu,
                    sim,
                    last_sim_tick: now,
                    next_overlay_tick: now,
                    pending_frost_action: FrostAction::RefreezeAll,
                    wda_excluded: false,
                    backdrop_refresh_until: None,
                    last_ledge_poll: now - Duration::from_millis(40),
                    prev_ledges_enabled: self.settings.snow_window_ledges,
                });
            }
        }

        let visible = !(rt.paused_by_fullscreen || rt.overlay_paused_by_user);
        for window in rt.overlay_windows() {
            window.set_visible(visible);
        }
        self.apply_desktop_blend_setting();
        if visible {
            self.apply_overlay_layer_mode();
        }
    }

    fn apply_loaded_profile(&mut self, imported: Settings, name: String) {
        let prev_tree_path = self.settings.tree_custom_path.clone();
        self.settings.apply_profile_atmosphere(imported, name.clone());
        if self.settings.frost_mode != FrostMode::Off {
            if let Some(rt) = &mut self.rt {
                rt.last_active_frost_mode = self.settings.frost_mode;
            }
        }

        let tree_changed = self.settings.tree_custom_path != prev_tree_path;
        let new_tree = if tree_changed {
            if let Some(custom) =
                tree_assets::load_custom_tree_image(&self.settings.tree_custom_path)
            {
                let aspect = custom.height.max(1) as f32 / custom.width.max(1) as f32;
                Some((custom, aspect))
            } else {
                self.settings.tree_custom_path.clear();
                Some((tree_assets::build_default_tree_image(), 370.0 / 280.0))
            }
        } else {
            None
        };

        if let Some(rt) = &mut self.rt {
            if let Some((img, aspect)) = new_tree {
                rt.set_tree_image(img);
                rt.ui_state.base_aspect = aspect;
            }

            rt.set_render_quality(self.settings.render_quality);
            rt.rebuild_garlands(&self.settings);
            rt.queue_frost_action(FrostAction::RefreezeAll);

            rt.audio
                .set_enabled(self.verify.seconds.is_none() && self.settings.audio_react_enabled);
            rt.audio.set_agc(self.settings.audio_agc_enabled);
            rt.audio.set_beat_threshold(self.settings.audio_beat_threshold);
            rt.weather.update_config(
                self.verify.seconds.is_none() && self.settings.weather_sync_enabled,
                &self.settings.weather_city,
            );

            let level = if self.settings.always_on_top_ui {
                WindowLevel::AlwaysOnTop
            } else {
                WindowLevel::Normal
            };
            rt.ui_window.set_window_level(level);
            if let Some(pv) = &rt.preview {
                pv.window.set_window_level(level);
            }

            let profiles = list_profiles();
            rt.ui_state.profiles_cache = profiles.clone();
            rt.ui_state.profile_name_input = name.clone();
            rt.ui_state.status_message = format!("Профиль «{}» применён", name);
            if let Some(tray) = &mut rt.tray {
                tray.rebuild_profiles(&profiles, &self.settings.active_profile);
                tray.sync(&self.settings, rt.edit_mode, rt.overlay_paused_by_user);
            }
        }

        self.apply_desktop_blend_setting();
        self.request_preview_redraw();
        self.mark_dirty();
        if let Some(rt) = &mut self.rt {
            if rt.ui_visible {
                rt.next_ui_tick = Instant::now();
                rt.ui_window.request_redraw();
            }
        }
    }

    fn cycle_next_profile(&mut self) {
        let profiles = list_profiles();
        if profiles.is_empty() {
            return;
        }
        let next_idx = profiles
            .iter()
            .position(|p| *p == self.settings.active_profile)
            .map(|i| (i + 1) % profiles.len())
            .unwrap_or(0);
        let next_name = profiles[next_idx].clone();
        if let Ok(loaded) = load_profile(&next_name) {
            self.apply_loaded_profile(loaded, next_name);
        }
    }

    fn request_preview_redraw(&self) {
        if let Some(rt) = &self.rt {
            if let Some(pv) = &rt.preview {
                if pv.visible {
                    pv.window.request_redraw();
                }
            }
        }
    }

    fn set_edit_mode(&mut self, enable: bool) {
        let tree_was_hidden = enable && !self.settings.tree_enabled;
        if let Some(rt) = &mut self.rt {
            if enable {
                self.settings.tree_enabled = true;
            }
            rt.edit_mode = enable;
            rt.edit_drag_offset = None;
            if enable {
                rt.ui_state.status_message =
                    "Режим перемещения ёлки: тащите мышкой, колесо = размер, Esc = выход".to_owned();
            } else if rt
                .ui_state
                .status_message
                .starts_with("Режим перемещения ёлки")
            {
                rt.ui_state.status_message.clear();
            }
            if let Some(tray) = &rt.tray {
                tray.sync(&self.settings, rt.edit_mode, rt.overlay_paused_by_user);
            }
            rt.next_ui_tick = Instant::now();
            rt.ui_window.request_redraw();
        } else {
            return;
        }
        self.apply_overlay_layer_mode();
        if tree_was_hidden {
            self.mark_dirty();
        }
    }

    fn show_ui(&mut self) {
        let Some(rt) = &mut self.rt else {
            return;
        };
        rt.ui_visible = true;
        rt.ui_window.set_visible(true);
        rt.ui_window.set_minimized(false);
        rt.ui_window.focus_window();
        rt.next_ui_tick = Instant::now();
        rt.ui_window.request_redraw();
    }

    fn hide_ui(&mut self) {
        let Some(rt) = &mut self.rt else {
            return;
        };
        rt.ui_visible = false;
        rt.ui_window.set_visible(false);
    }

    fn mark_dirty(&mut self) {
        if self.verify.seconds.is_some() {
            return;
        }
        if let Some(rt) = &mut self.rt {
            rt.config_dirty_since = Some(Instant::now());
            if let Some(tray) = &rt.tray {
                tray.sync(&self.settings, rt.edit_mode, rt.overlay_paused_by_user);
            }
        }
    }

    fn flush_settings_if_needed(&mut self, force: bool) {
        if self.verify.seconds.is_some() {
            return;
        }
        let Some(rt) = &mut self.rt else {
            return;
        };
        if let Some(since) = rt.config_dirty_since {
            if force || since.elapsed() >= Duration::from_millis(350) {
                save_settings(&self.settings);
                rt.config_dirty_since = None;
            }
        }
    }

    fn write_verify_report(&self) {
        let Some(rt) = &self.rt else {
            return;
        };
        let elapsed = rt
            .verify_steady_start
            .map(|t| t.elapsed().as_secs_f32())
            .unwrap_or_else(|| rt.start_time.elapsed().as_secs_f32());
        let measured_ov_frames = if rt.verify_steady_start.is_some() && rt.frames_overlay > 1 {
            rt.frames_overlay - 1
        } else {
            rt.frames_overlay
        };
        let (ui_cx, ui_cy) = match (rt.ui_window.outer_position(), rt.ui_window.outer_size()) {
            (Ok(pos), size) => (pos.x + (size.width as i32) / 2, pos.y + (size.height as i32) / 2),
            _ => ((rt.sim.width * 0.85) as i32, (rt.sim.height * 0.3) as i32),
        };
        let (click_through, hit_ui_under_overlay, ex_style) =
            overlay_clickthrough_check(&rt.overlay_window, &rt.ui_window, ui_cx, ui_cy);
        let active_ledges = rt
            .sim
            .ledges
            .iter()
            .filter(|l| l.active && l.slot_state != 3)
            .count();
        let active_drops = rt.sim.glass_drops.iter().filter(|d| d.active).count();
        let active_monitors = 1 + rt.secondary_slots.len();
        let desktop_host_found = find_desktop_host_hwnd().is_some();
        let report = format!(
            "overlay_format={:?}\noverlay_alpha_mode={:?}\nui_format={:?}\nov_present_mode={:?}\nui_present_mode={:?}\noverlay_size={}x{}\nmonitors_detected={}\nmonitors_active={}\nmonitor_mode={:?}\noverlay_layer_mode={:?}\ndesktop_host_found={}\nactive_profile={}\nhotkeys_enabled={}\noverlay_ex_style=0x{:x}\nclick_through={}\nhit_ui_under_overlay={}\ndesktop_blend_enabled={}\nallow_capture={}\nfreeze_backdrop_for_capture={}\nwda_excluded={}\ndesktop_cap_valid={}\ndesktop_cap_status={}\nrender_quality={:?}\nphysics_detail={:?}\nauto_pause_fullscreen={}\npaused_by_fullscreen={}\nparticles={}\ngarland_bulbs={}\nwindow_ledges_enabled={}\nwindow_ledges={}\nglass_drops={}\nframes_overlay={}\nframes_ui={}\nframes_preview={}\ncpu_sim_ms={:.3}\ncpu_capture_ms={:.3}\ncpu_render_submit_ms={:.3}\nelapsed_sec={:.3}\nstatus=OK\n",
            rt.gpu.overlay.format,
            rt.gpu.overlay.alpha_mode,
            rt.gpu.ui.format,
            rt.gpu.overlay.config.present_mode,
            rt.gpu.ui.config.present_mode,
            rt.gpu.overlay.config.width,
            rt.gpu.overlay.config.height,
            rt.monitors_catalog.len(),
            active_monitors,
            self.settings.monitor_mode,
            self.settings.overlay_layer_mode,
            desktop_host_found,
            self.settings.active_profile,
            self.settings.hotkeys_enabled,
            ex_style,
            click_through,
            hit_ui_under_overlay,
            self.settings.desktop_blend_enabled,
            self.settings.allow_capture,
            self.settings.freeze_backdrop_for_capture,
            rt.wda_excluded,
            rt.gpu.overlay.desktop_cap.has_valid_frame,
            rt.gpu.overlay.desktop_cap.last_status,
            self.settings.render_quality,
            self.settings.physics_detail,
            self.settings.auto_pause_fullscreen,
            rt.paused_by_fullscreen,
            rt.sim.active_particles,
            rt.sim.bulbs.len(),
            self.settings.snow_window_ledges,
            active_ledges,
            active_drops,
            measured_ov_frames,
            rt.frames_ui,
            rt.frames_preview,
            rt.last_sim_ms,
            rt.last_cap_ms,
            rt.last_gpu_submit_ms,
            elapsed
        );
        eprint!("{report}");
        if let Some(path) = &self.verify.log_path {
            if let Some(parent) = path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let _ = std::fs::write(path, &report);
        }
    }

    fn apply_ui_action(&mut self, mut action: UiAction) {
        if action.toggle_frost_master {
            self.toggle_frost_master();
            action.settings_changed = true;
        }
        let Some(rt) = &mut self.rt else {
            return;
        };
        // The settings window has no system title bar: moving, resizing and minimising
        // come from its own header and edges.
        if action.drag_window {
            let _ = rt.ui_window.drag_window();
        }
        if let Some(edge) = action.resize_window {
            let _ = rt.ui_window.drag_resize_window(resize_direction(edge));
        }
        if action.minimize_window {
            rt.ui_window.set_minimized(true);
        }
        // Owner for file dialogs, so they cannot open behind the always-on-top settings window.
        let ui_window = rt.ui_window.clone();

        if action.rebuild_garland {
            rt.rebuild_garlands(&self.settings);
        }
        if action.melt_snow {
            rt.melt_all_snow();
            rt.ui_state.status_message = "Сугробы растоплены".to_owned();
        }
        if self.settings.frost_mode != FrostMode::Off {
            rt.last_active_frost_mode = self.settings.frost_mode;
        }
        if let Some(fa) = action.frost_action {
            rt.queue_frost_action(fa);
        }
        if action.always_on_top_changed {
            let level = if self.settings.always_on_top_ui {
                WindowLevel::AlwaysOnTop
            } else {
                WindowLevel::Normal
            };
            rt.ui_window.set_window_level(level);
            if let Some(pv) = &rt.preview {
                pv.window.set_window_level(level);
            }
        }
        if action.zorder_refresh
            && !rt.edit_mode
            && self.settings.overlay_layer_mode == OverlayLayerMode::AlwaysOnTop
            && !(rt.paused_by_fullscreen || rt.overlay_paused_by_user)
        {
            let pv_win = rt.preview.as_ref().filter(|p| p.visible).map(|p| &*p.window);
            let ov_wins: Vec<&Window> = rt.overlay_windows().map(|w| &**w).collect();
            ensure_overlays_above_taskbar(
                &ov_wins,
                &rt.ui_window,
                pv_win,
                self.settings.always_on_top_ui,
            );
            rt.last_zorder_check = Instant::now();
        }
        if action.overlay_layer_changed && !action.reset_defaults {
            rt.ui_state.status_message = match self.settings.overlay_layer_mode {
                OverlayLayerMode::AlwaysOnTop => {
                    "Режим оверлея: поверх всех окон".to_owned()
                }
                OverlayLayerMode::DesktopOnly => {
                    "Режим оверлея: только на рабочем столе (под окнами)".to_owned()
                }
            };
        }
        if action.reset_tree_pos {
            self.settings.tree_x = None;
            self.settings.tree_y = None;
            let aspect = rt.ui_state.base_aspect.clamp(0.35, 3.0);
            self.settings.tree_width = 280.0;
            self.settings.tree_height = (280.0 * aspect).round();
            rt.rebuild_garlands(&self.settings);
            rt.ui_state.status_message = "Позиция и размер ёлки сброшены".to_owned();
        }
        if action.clear_tree_png {
            self.settings.tree_custom_path.clear();
            rt.set_tree_image(tree_assets::build_default_tree_image());
            rt.ui_state.base_aspect = 370.0 / 280.0;
            self.settings.tree_width = 280.0;
            self.settings.tree_height = 370.0;
            rt.rebuild_garlands(&self.settings);
            rt.ui_state.status_message = "Возвращена встроенная ёлка".to_owned();
        }
        if action.pick_tree_png {
            let picked = rfd::FileDialog::new()
                .set_parent(&*ui_window)
                .add_filter("Изображения", &["png", "webp", "jpg", "jpeg"])
                .set_title("Выберите PNG-картинку ёлки")
                .pick_file();
            if let Some(path) = picked {
                let path_str = path.to_string_lossy().to_string();
                if let Some(img) = tree_assets::load_custom_tree_image(&path_str) {
                    let aspect = img.height.max(1) as f32 / img.width.max(1) as f32;
                    rt.ui_state.base_aspect = aspect;
                    self.settings.tree_width = 300.0;
                    self.settings.tree_height = (300.0 * aspect).round().clamp(140.0, 960.0);
                    self.settings.tree_custom_path = path_str;
                    self.settings.tree_enabled = true;
                    rt.set_tree_image(img);
                    rt.rebuild_garlands(&self.settings);
                    rt.ui_state.status_message = "Загружена пользовательская ёлка".to_owned();
                } else {
                    rt.ui_state.status_message = "Не удалось прочитать изображение".to_owned();
                }
            }
        }
        if action.refresh_backdrop
            && !action.reset_defaults
            && self.settings.desktop_blend_enabled
            && self.settings.allow_capture
        {
            rt.gpu.overlay.desktop_cap.invalidate();
            let ok = set_exclude_from_capture(&rt.overlay_window, true);
            rt.wda_excluded = ok;
            if ok {
                rt.backdrop_refresh_until = Some(Instant::now() + Duration::from_millis(95));
            }
            for slot in &mut rt.secondary_slots {
                slot.gpu.desktop_cap.invalidate();
                let sok = set_exclude_from_capture(&slot.window, true);
                slot.wda_excluded = sok;
                if sok {
                    slot.backdrop_refresh_until =
                        Some(Instant::now() + Duration::from_millis(95));
                }
            }
            if ok {
                rt.ui_state.status_message =
                    "Обновляю снимок фона под оверлеем...".to_owned();
            }
        }
        if action.desktop_blend_changed && !action.reset_defaults {
            self.apply_desktop_blend_setting();
        }
        if action.overlay_layer_changed && !action.reset_defaults {
            self.apply_overlay_layer_mode();
        }
        let Some(rt) = &mut self.rt else {
            return;
        };
        if action.render_quality_changed && !action.reset_defaults {
            rt.set_render_quality(self.settings.render_quality);
        }
        if action.refresh_monitors {
            rt.monitors_catalog = enumerate_monitors();
            rt.want_reconcile_monitors = true;
            rt.ui_state.status_message =
                format!("Обнаружено мониторов: {}", rt.monitors_catalog.len());
        }
        if action.monitors_changed {
            rt.want_reconcile_monitors = true;
        }
        if action.audio_changed {
            rt.audio
                .set_enabled(self.verify.seconds.is_none() && self.settings.audio_react_enabled);
            rt.audio.set_agc(self.settings.audio_agc_enabled);
            rt.audio.set_beat_threshold(self.settings.audio_beat_threshold);
        }
        if action.weather_changed || action.refresh_weather {
            rt.weather.update_config(
                self.verify.seconds.is_none() && self.settings.weather_sync_enabled,
                &self.settings.weather_city,
            );
            if action.refresh_weather {
                rt.weather.request_refresh();
            }
        }
        if action.check_updates_now {
            rt.updater.check_async();
            rt.next_ui_tick = Instant::now();
            rt.ui_window.request_redraw();
        }
        if let Some(url) = action.open_github_url {
            let _ = open_github_url(&url);
        }
        if action.hotkeys_changed {
            if let Some(hk) = &rt.hotkeys {
                hk.update(hotkey_desired_from_settings(&self.settings));
            }
        }
        if let Some(name) = action.save_profile_name {
            match save_profile(&name, &self.settings) {
                Ok(saved_name) => {
                    self.settings.active_profile = saved_name.clone();
                    let list = list_profiles();
                    rt.ui_state.profiles_cache = list.clone();
                    rt.ui_state.profile_name_input = saved_name.clone();
                    if let Some(tray) = &mut rt.tray {
                        tray.rebuild_profiles(&list, &self.settings.active_profile);
                    }
                    rt.ui_state.status_message = format!("Профиль «{}» сохранён", saved_name);
                    self.mark_dirty();
                }
                Err(e) => {
                    rt.ui_state.status_message = e;
                }
            }
        }
        if let Some(name) = action.load_profile_name {
            match load_profile(&name) {
                Ok(loaded) => {
                    self.apply_loaded_profile(loaded, name);
                }
                Err(e) => {
                    if let Some(r) = &mut self.rt {
                        r.ui_state.status_message = e;
                    }
                }
            }
        }
        if let Some(name) = action.delete_profile_name {
            match delete_profile(&name) {
                Ok(()) => {
                    let list = list_profiles();
                    if let Some(r) = &mut self.rt {
                        r.ui_state.profiles_cache = list.clone();
                        // The current look no longer matches any saved profile.
                        self.settings.active_profile.clear();
                        if let Some(tray) = &mut r.tray {
                            tray.rebuild_profiles(&list, &self.settings.active_profile);
                        }
                        r.ui_state.status_message = format!("Профиль «{}» удалён", name);
                    }
                    self.mark_dirty();
                }
                Err(e) => {
                    if let Some(r) = &mut self.rt {
                        r.ui_state.status_message = e;
                    }
                }
            }
        }
        if action.export_profile {
            let suggested = if self.settings.active_profile.trim().is_empty() {
                "AmbientDesk_Profile.json".to_string()
            } else {
                format!("{}.json", self.settings.active_profile)
            };
            if let Some(path) = rfd::FileDialog::new()
                .set_parent(&*ui_window)
                .add_filter("JSON профиль", &["json"])
                .set_file_name(&suggested)
                .set_title("Экспорт профиля настроек")
                .save_file()
            {
                let res = export_settings_file(&path, &self.settings);
                if let Some(r) = &mut self.rt {
                    r.ui_state.status_message = match res {
                        Ok(()) => format!("Профиль экспортирован: {}", path.display()),
                        Err(e) => e,
                    };
                }
            }
        }
        if action.import_profile {
            if let Some(path) = rfd::FileDialog::new()
                .set_parent(&*ui_window)
                .add_filter("JSON профиль", &["json"])
                .set_title("Импорт профиля настроек")
                .pick_file()
            {
                match import_settings_file(&path) {
                    Ok(imported) => {
                        let name = path
                            .file_stem()
                            .and_then(|s| s.to_str())
                            .unwrap_or("Импорт")
                            .to_string();
                        // Use the name the profile file was actually saved under.
                        let name = save_profile(&name, &imported).unwrap_or(name);
                        self.apply_loaded_profile(imported, name);
                    }
                    Err(e) => {
                        if let Some(r) = &mut self.rt {
                            r.ui_state.status_message = e;
                        }
                    }
                }
            }
        }
        let Some(rt) = &mut self.rt else {
            return;
        };
        if action.reset_defaults {
            self.settings = Settings::default();
            rt.set_render_quality(self.settings.render_quality);
            rt.backdrop_refresh_until = None;
            rt.wda_excluded = set_exclude_from_capture(
                &rt.overlay_window,
                !self.settings.safe_gaming_overlay
                    && self.settings.desktop_blend_enabled
                    && !self.settings.allow_capture,
            );
            rt.set_tree_image(tree_assets::build_default_tree_image());
            rt.ui_state.base_aspect = 370.0 / 280.0;
            rt.rebuild_garlands(&self.settings);
            rt.queue_frost_action(FrostAction::RefreezeAll);
            rt.last_active_frost_mode = self.settings.frost_mode;
            rt.audio.set_enabled(false);
            rt.audio.set_agc(self.settings.audio_agc_enabled);
            rt.audio.set_beat_threshold(self.settings.audio_beat_threshold);
            rt.weather.update_config(false, "");
            if let Some(hk) = &rt.hotkeys {
                hk.update(hotkey_desired_from_settings(&self.settings));
            }
            rt.want_reconcile_monitors = true;
            rt.ui_window.set_window_level(WindowLevel::AlwaysOnTop);
            if let Some(pv) = &rt.preview {
                pv.window.set_window_level(WindowLevel::AlwaysOnTop);
            }
            rt.ui_state.status_message = "Настройки сброшены по умолчанию".to_owned();
        }
        if action.reset_defaults {
            self.apply_overlay_layer_mode();
        }
        let Some(rt) = &mut self.rt else {
            return;
        };
        if action.toggle_edit_mode {
            let next = !rt.edit_mode;
            self.set_edit_mode(next);
        }
        if action.hide_to_tray {
            self.hide_ui();
        }
        if action.toggle_preview {
            if let Some(rt) = &mut self.rt {
                rt.want_toggle_preview = true;
            }
        }
        if action.toggle_idle_freeze_test {
            if let Some(rt) = &mut self.rt {
                rt.idle_freeze_test_mode = !rt.idle_freeze_test_mode;
                if rt.idle_freeze_test_mode {
                    rt.idle_freeze_progress = 0.0;
                    rt.ui_state.status_message =
                        "Тест сценария замерзания запущен (нажмите ещё раз для остановки)"
                            .to_owned();
                } else {
                    rt.ui_state.status_message =
                        "Тест замерзания остановлен — стекло плавно оттаивает".to_owned();
                }
            }
        }
        let toggle_ov_pause = action.toggle_overlay_pause;
        if action.quit {
            self.should_exit = true;
        }
        let changed_fx = action.settings_changed
            || action.reset_tree_pos
            || action.clear_tree_png
            || action.pick_tree_png
            || action.reset_defaults
            || action.always_on_top_changed
            || action.render_quality_changed
            || action.desktop_blend_changed
            || action.monitors_changed
            || action.audio_changed
            || action.weather_changed
            || action.hotkeys_changed
            || action.rebuild_garland;
        if changed_fx || action.frost_action.is_some() {
            if let Some(rt) = &self.rt {
                if let Some(tray) = &rt.tray {
                    tray.sync(&self.settings, rt.edit_mode, rt.overlay_paused_by_user);
                }
            }
            self.request_preview_redraw();
        }
        if toggle_ov_pause {
            self.toggle_overlay_user_pause();
        }
        if changed_fx {
            self.mark_dirty();
        }
    }
}

fn resize_direction(edge: ui::ResizeEdge) -> winit::window::ResizeDirection {
    use winit::window::ResizeDirection as D;
    match edge {
        ui::ResizeEdge::North => D::North,
        ui::ResizeEdge::South => D::South,
        ui::ResizeEdge::East => D::East,
        ui::ResizeEdge::West => D::West,
        ui::ResizeEdge::NorthEast => D::NorthEast,
        ui::ResizeEdge::NorthWest => D::NorthWest,
        ui::ResizeEdge::SouthEast => D::SouthEast,
        ui::ResizeEdge::SouthWest => D::SouthWest,
    }
}

fn toggle_frost_mode(settings: &mut Settings, last_active: &mut FrostMode) -> bool {
    if settings.frost_mode == FrostMode::Off {
        settings.frost_mode = if *last_active == FrostMode::Off {
            FrostMode::Both
        } else {
            *last_active
        };
        true
    } else {
        *last_active = settings.frost_mode;
        settings.frost_mode = FrostMode::Off;
        false
    }
}

impl Runtime {
    /// Every overlay simulation: the primary monitor first, then the others.
    fn sims_mut(&mut self) -> impl Iterator<Item = &mut Simulation> {
        std::iter::once(&mut self.sim).chain(self.secondary_slots.iter_mut().map(|s| &mut s.sim))
    }

    /// Every overlay window: the primary monitor first, then the others.
    fn overlay_windows(&self) -> impl Iterator<Item = &Arc<Window>> {
        std::iter::once(&self.overlay_window).chain(self.secondary_slots.iter().map(|s| &s.window))
    }

    fn rebuild_garlands(&mut self, settings: &Settings) {
        for sim in self.sims_mut() {
            sim.rebuild_garland(settings);
        }
    }

    fn melt_all_snow(&mut self) {
        for sim in self.sims_mut() {
            sim.melt_snow();
        }
        if let Some(pv) = &mut self.preview {
            pv.state.sim.melt_snow();
        }
    }

    fn set_tree_image(&mut self, img: tree_assets::TreeImageData) {
        self.gpu
            .overlay
            .set_tree_image(&self.gpu.device, &self.gpu.queue, &img);
        for slot in &mut self.secondary_slots {
            slot.gpu
                .set_tree_image(&self.gpu.device, &self.gpu.queue, &img);
        }
        self.tree_image_cache = img;
    }

    fn set_render_quality(&mut self, quality: RenderQuality) {
        self.gpu.set_render_quality(quality);
        for slot in &mut self.secondary_slots {
            slot.gpu.apply_quality(&self.gpu.device, quality);
        }
    }

    /// Queues a glass refreeze/clear on every overlay monitor and the preview.
    fn queue_frost_action(&mut self, fa: FrostAction) {
        self.pending_frost_action = fa;
        if fa != FrostAction::None {
            self.sim.reset_glass_drops();
        }
        for slot in &mut self.secondary_slots {
            slot.pending_frost_action = fa;
            if fa != FrostAction::None {
                slot.sim.reset_glass_drops();
            }
        }
        if let Some(pv) = &mut self.preview {
            pv.state.pending_frost_action = fa;
            if fa != FrostAction::None {
                pv.state.has_manual_wipe = false;
            }
        }
        self.ui_state.status_message = match fa {
            FrostAction::RefreezeAll => "Стекло снова заморожено".to_owned(),
            FrostAction::ClearAll => "Стекло полностью протёрто".to_owned(),
            FrostAction::None => String::new(),
        };
    }

    fn build_system_load_info(&mut self, settings: &Settings) -> SystemLoadInfo {
        let on_system_tab = self.ui_state.active_tab == ui::UiTab::System;
        if on_system_tab || self.vram_used_mb.is_none() {
            self.perf_sampler.maybe_refresh(380);
            if self.last_vram_poll.elapsed() >= Duration::from_millis(1200)
                || self.vram_used_mb.is_none()
            {
                self.last_vram_poll = Instant::now();
                if let Some((used, budget)) = self.gpu.query_vram_mb() {
                    self.vram_used_mb = Some(used);
                    self.vram_budget_mb = Some(budget);
                }
            }
        }

        let info = self.gpu.adapter_info();
        let gpu_kind = match info.device_type {
            wgpu::DeviceType::DiscreteGpu => "Дискретная GPU",
            wgpu::DeviceType::IntegratedGpu => "Встроенная GPU",
            wgpu::DeviceType::VirtualGpu => "Виртуальная GPU",
            wgpu::DeviceType::Cpu => "Программная CPU",
            wgpu::DeviceType::Other => "GPU",
        };
        let backend = match info.backend {
            wgpu::Backend::Dx12 => "DX12",
            wgpu::Backend::Vulkan => "Vulkan",
            _ => "GPU",
        };

        let mut total_gpu_bytes = self.gpu.overlay.estimated_gpu_bytes();
        let mut total_pixels: u64 = (self.gpu.overlay.config.width as u64)
            * (self.gpu.overlay.config.height as u64);
        let mut total_particles = if settings.snow_enabled {
            self.sim.active_particles
        } else {
            0
        };
        let mut total_bulbs = if settings.garland_enabled {
            self.sim.bulbs.len() as u32
        } else {
            0
        };
        let mut total_ledges = self
            .sim
            .ledges
            .iter()
            .filter(|l| l.active && l.slot_state != 3)
            .count() as u32;
        let mut total_drops = self.sim.glass_drops.iter().filter(|d| d.active).count() as u32;

        for slot in &self.secondary_slots {
            total_gpu_bytes += slot.gpu.estimated_gpu_bytes();
            total_pixels += (slot.gpu.config.width as u64) * (slot.gpu.config.height as u64);
            if settings.snow_enabled {
                total_particles += slot.sim.active_particles;
            }
            if settings.garland_enabled {
                total_bulbs += slot.sim.bulbs.len() as u32;
            }
            total_ledges += slot
                .sim
                .ledges
                .iter()
                .filter(|l| l.active && l.slot_state != 3)
                .count() as u32;
            total_drops += slot.sim.glass_drops.iter().filter(|d| d.active).count() as u32;
        }
        if let Some(pv) = &self.preview {
            total_gpu_bytes += pv.gpu.estimated_gpu_bytes();
        }
        let ui_px = (self.gpu.ui.config.width as u64) * (self.gpu.ui.config.height as u64);
        total_gpu_bytes += ui_px * 4 * 2;

        let hotkeys_active = if settings.hotkeys_enabled {
            [
                &settings.hotkey_toggle_snow,
                &settings.hotkey_toggle_frost,
                &settings.hotkey_melt_snow,
                &settings.hotkey_next_profile,
            ]
            .iter()
            .filter(|s| !s.trim().is_empty() && !s.eq_ignore_ascii_case("Выкл"))
            .count()
        } else {
            0
        };

        let pv_open = self.preview.as_ref().is_some_and(|p| p.visible);
        let pv_paused = self.preview.as_ref().is_some_and(|p| p.state.paused);
        let pv_particles = self
            .preview
            .as_ref()
            .filter(|_| settings.snow_enabled)
            .map(|p| p.state.sim.active_particles)
            .unwrap_or(0);

        let ov_paused = self.overlay_paused_by_user;
        let sleep = ov_paused || self.paused_by_fullscreen;
        let sim_ms = if sleep { 0.0 } else { self.last_sim_ms };
        let cap_ms = if sleep { 0.0 } else { self.last_cap_ms };
        let gpu_ms = if sleep { 0.0 } else { self.last_gpu_submit_ms };

        let mut monitor_caps = Vec::with_capacity(1 + self.secondary_slots.len());
        monitor_caps.push(ui::MonitorCapStatus {
            label: "Экран 1".to_string(),
            status: self.gpu.overlay.desktop_cap.last_status,
            rotation_deg: self.gpu.overlay.desktop_cap.rotation_degrees(),
            size: (self.primary_mon.width.max(1) as u32, self.primary_mon.height.max(1) as u32),
        });
        for (idx, slot) in self.secondary_slots.iter().enumerate() {
            monitor_caps.push(ui::MonitorCapStatus {
                label: format!("Экран {}", idx + 2),
                status: slot.gpu.desktop_cap.last_status,
                rotation_deg: slot.gpu.desktop_cap.rotation_degrees(),
                size: (slot.mon.width.max(1) as u32, slot.mon.height.max(1) as u32),
            });
        }

        SystemLoadInfo {
            gpu_name: info.name,
            gpu_kind,
            backend,
            ov_present_mode: format!("{:?}", self.gpu.overlay.config.present_mode),
            cpu_percent: self.perf_sampler.cpu_percent,
            logical_cpus: self.perf_sampler.logical_cpus(),
            ram_mb: self.perf_sampler.ram_mb,
            vram_app_mb: (total_gpu_bytes as f64 / (1024.0 * 1024.0)) as f32,
            vram_used_mb: self.vram_used_mb,
            vram_budget_mb: self.vram_budget_mb,
            measured_ov_fps: if sleep { 0.0 } else { self.ov_fps_ema },
            measured_pv_fps: if !pv_open || pv_paused {
                0.0
            } else {
                self.pv_fps_ema
            },
            cpu_sim_ms: sim_ms,
            cpu_cap_ms: cap_ms,
            cpu_gpu_submit_ms: gpu_ms,
            cpu_total_frame_ms: sim_ms + cap_ms + gpu_ms,
            overlay_paused: ov_paused,
            paused_by_fullscreen: self.paused_by_fullscreen,
            active_monitors: 1 + self.secondary_slots.len(),
            total_overlay_pixels_mp: (total_pixels as f64 / 1_000_000.0) as f32,
            primary_size: (self.gpu.overlay.config.width, self.gpu.overlay.config.height),
            glow_size: (
                self.last_render_stats.glow_w.max(1),
                self.last_render_stats.glow_h.max(1),
            ),
            desktop_tex_size: (
                self.last_render_stats.desktop_w,
                self.last_render_stats.desktop_h,
            ),
            desktop_cap_status: self.gpu.overlay.desktop_cap.last_status,
            monitor_caps,
            active_snow_particles: total_particles as u32,
            active_bulbs: total_bulbs,
            active_ledges: total_ledges,
            active_drops: total_drops,
            blur_active: !sleep && self.last_render_stats.blur_active,
            preview_open: pv_open,
            preview_paused: pv_paused,
            preview_particles: pv_particles as u32,
            hotkeys_active,
        }
    }
}

fn build_tray(settings: &Settings, profiles: &[String]) -> Option<TrayHandles> {
    let icon = build_tray_icon()?;
    let open_ui = MenuItem::new("Открыть настройки", true, None);
    let open_preview = MenuItem::new("Окно предпросмотра", true, None);
    let toggle_overlay_pause =
        CheckMenuItem::new("Пауза на экране (только превью)", true, false, None);
    let toggle_desktop_only = CheckMenuItem::new(
        "Только на рабочем столе",
        true,
        settings.overlay_layer_mode == OverlayLayerMode::DesktopOnly,
        None,
    );
    let toggle_snow = CheckMenuItem::new("Снег", true, settings.snow_enabled, None);
    let toggle_garland = CheckMenuItem::new("Гирлянда", true, settings.garland_enabled, None);
    let toggle_frost = CheckMenuItem::new(
        "Иней и стекло",
        true,
        settings.frost_mode != FrostMode::Off,
        None,
    );
    let toggle_tree = CheckMenuItem::new("Новогодняя ёлка", true, settings.tree_enabled, None);
    let toggle_edit_tree = CheckMenuItem::new("Перемещать ёлку", true, false, None);
    let refreeze_frost = MenuItem::new("Заморозить стекло", true, None);
    let clear_frost = MenuItem::new("Протереть стекло", true, None);
    let melt_snow = MenuItem::new("Растопить сугробы", true, None);
    let profile_submenu = Submenu::new("Профили", true);
    let mut profile_items = Vec::new();
    for name in profiles {
        let item = CheckMenuItem::new(name, true, *name == settings.active_profile, None);
        let _ = profile_submenu.append(&item);
        profile_items.push((name.clone(), item));
    }
    let quit = MenuItem::new("Выход", true, None);

    let menu = Menu::new();
    let _ = menu.append_items(&[
        &open_ui,
        &open_preview,
        &toggle_overlay_pause,
        &toggle_desktop_only,
        &profile_submenu,
        &PredefinedMenuItem::separator(),
        &toggle_snow,
        &toggle_garland,
        &toggle_frost,
        &toggle_tree,
        &toggle_edit_tree,
        &PredefinedMenuItem::separator(),
        &refreeze_frost,
        &clear_frost,
        &melt_snow,
        &PredefinedMenuItem::separator(),
        &quit,
    ]);

    let tray = TrayIconBuilder::new()
        .with_tooltip("AmbientDesk - Snow Season (0.5.1 Beta Ru)")
        .with_menu(Box::new(menu))
        .with_menu_on_left_click(false)
        .with_icon(icon)
        .build()
        .ok()?;

    Some(TrayHandles {
        _tray: tray,
        open_ui,
        open_preview,
        toggle_overlay_pause,
        toggle_desktop_only,
        toggle_snow,
        toggle_garland,
        toggle_frost,
        toggle_tree,
        toggle_edit_tree,
        refreeze_frost,
        clear_frost,
        melt_snow,
        profile_submenu,
        profile_items,
        quit,
    })
}

impl ApplicationHandler<UserEvent> for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        self.init_runtime(event_loop);
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: UserEvent) {
        match event {
            UserEvent::TrayIcon(ev) => match ev {
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                }
                | TrayIconEvent::DoubleClick {
                    button: MouseButton::Left,
                    ..
                } => {
                    self.show_ui();
                }
                _ => {}
            },
            UserEvent::TrayMenu(ev) => {
                let mut ui_dirty = false;
                let mut preview_dirty = false;
                let mut need_edit_toggle = None;
                let mut need_show_ui = false;
                let mut need_toggle_preview = false;
                let mut need_toggle_overlay_pause = false;
                let mut need_apply_layer = false;
                let mut need_frost_action = None;
                let mut need_melt = false;
                let mut dirty_settings = false;

                if let Some(rt) = &mut self.rt {
                    if let Some(tray) = &rt.tray {
                        let id = ev.id();
                        if id == tray.open_ui.id() {
                            need_show_ui = true;
                        } else if id == tray.open_preview.id() {
                            need_toggle_preview = true;
                        } else if id == tray.toggle_overlay_pause.id() {
                            need_toggle_overlay_pause = true;
                        } else if id == tray.toggle_desktop_only.id() {
                            self.settings.overlay_layer_mode = match self.settings.overlay_layer_mode
                            {
                                OverlayLayerMode::AlwaysOnTop => OverlayLayerMode::DesktopOnly,
                                OverlayLayerMode::DesktopOnly => OverlayLayerMode::AlwaysOnTop,
                            };
                            rt.ui_state.status_message = match self.settings.overlay_layer_mode {
                                OverlayLayerMode::AlwaysOnTop => {
                                    "Режим оверлея: поверх всех окон".to_owned()
                                }
                                OverlayLayerMode::DesktopOnly => {
                                    "Режим оверлея: только на рабочем столе (под окнами)".to_owned()
                                }
                            };
                            need_apply_layer = true;
                            dirty_settings = true;
                            ui_dirty = true;
                        } else if id == tray.toggle_snow.id() {
                            self.settings.snow_enabled = !self.settings.snow_enabled;
                            dirty_settings = true;
                            ui_dirty = true;
                            preview_dirty = true;
                        } else if id == tray.toggle_garland.id() {
                            self.settings.garland_enabled = !self.settings.garland_enabled;
                            rt.rebuild_garlands(&self.settings);
                            dirty_settings = true;
                            ui_dirty = true;
                            preview_dirty = true;
                        } else if id == tray.toggle_frost.id() {
                            toggle_frost_mode(&mut self.settings, &mut rt.last_active_frost_mode);
                            dirty_settings = true;
                            ui_dirty = true;
                            preview_dirty = true;
                        } else if id == tray.toggle_tree.id() {
                            self.settings.tree_enabled = !self.settings.tree_enabled;
                            dirty_settings = true;
                            ui_dirty = true;
                            preview_dirty = true;
                        } else if id == tray.toggle_edit_tree.id() {
                            need_edit_toggle = Some(!rt.edit_mode);
                        } else if id == tray.refreeze_frost.id() {
                            need_frost_action = Some(FrostAction::RefreezeAll);
                            preview_dirty = true;
                        } else if id == tray.clear_frost.id() {
                            need_frost_action = Some(FrostAction::ClearAll);
                            preview_dirty = true;
                        } else if id == tray.melt_snow.id() {
                            need_melt = true;
                            preview_dirty = true;
                        } else if id == tray.quit.id() {
                            self.should_exit = true;
                        } else if let Some(prof_name) = tray
                            .profile_items
                            .iter()
                            .find(|(_, it)| id == it.id())
                            .map(|(n, _)| n.clone())
                        {
                            if let Ok(loaded) = load_profile(&prof_name) {
                                self.apply_loaded_profile(loaded, prof_name);
                            }
                            return;
                        }
                    }
                    if let Some(fa) = need_frost_action {
                        rt.queue_frost_action(fa);
                        ui_dirty = true;
                    }
                    if need_melt {
                        rt.melt_all_snow();
                    }
                    if let Some(tray) = &rt.tray {
                        tray.sync(&self.settings, rt.edit_mode, rt.overlay_paused_by_user);
                    }
                    if ui_dirty && rt.ui_visible {
                        rt.next_ui_tick = Instant::now();
                        rt.ui_window.request_redraw();
                    }
                }

                if need_show_ui {
                    self.show_ui();
                }
                if need_toggle_preview {
                    self.toggle_or_open_preview(event_loop);
                }
                if need_toggle_overlay_pause {
                    self.toggle_overlay_user_pause();
                }
                if need_apply_layer {
                    self.apply_overlay_layer_mode();
                }
                if preview_dirty {
                    self.request_preview_redraw();
                }
                if let Some(enable) = need_edit_toggle {
                    self.set_edit_mode(enable);
                }
                if dirty_settings {
                    self.mark_dirty();
                }
                if self.should_exit {
                    self.flush_settings_if_needed(true);
                    event_loop.exit();
                }
            }
            UserEvent::Hotkey(hk_action) => {
                let mut ui_dirty = false;
                let mut preview_dirty = false;
                let mut dirty_settings = false;
                match hk_action {
                    HotkeyAction::TogglePause => {
                        self.settings.snow_enabled = !self.settings.snow_enabled;
                        ui_dirty = true;
                        preview_dirty = true;
                        dirty_settings = true;
                        if let Some(rt) = &mut self.rt {
                            rt.ui_state.status_message = if self.settings.snow_enabled {
                                "Снег возобновлён (хоткей)".to_owned()
                            } else {
                                "Снег на паузе (хоткей)".to_owned()
                            };
                        }
                    }
                    HotkeyAction::ToggleFrost => {
                        let enabled = self.toggle_frost_master();
                        if let Some(rt) = &mut self.rt {
                            rt.ui_state.status_message = if enabled {
                                "Стекло включено (хоткей)".to_owned()
                            } else {
                                "Стекло скрыто (хоткей)".to_owned()
                            };
                        }
                        ui_dirty = true;
                        preview_dirty = true;
                        dirty_settings = true;
                    }
                    HotkeyAction::MeltDrifts => {
                        if let Some(rt) = &mut self.rt {
                            rt.melt_all_snow();
                            rt.ui_state.status_message =
                                "Сугробы растоплены (хоткей)".to_owned();
                            ui_dirty = true;
                        }
                    }
                    HotkeyAction::NextProfile => {
                        self.cycle_next_profile();
                        return;
                    }
                }
                if let Some(rt) = &mut self.rt {
                    if let Some(tray) = &rt.tray {
                        tray.sync(&self.settings, rt.edit_mode, rt.overlay_paused_by_user);
                    }
                    if ui_dirty && rt.ui_visible {
                        rt.next_ui_tick = Instant::now();
                        rt.ui_window.request_redraw();
                    }
                }
                if preview_dirty {
                    self.request_preview_redraw();
                }
                if dirty_settings {
                    self.mark_dirty();
                }
            }
        }
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        window_id: WindowId,
        event: WindowEvent,
    ) {
        let Some(rt) = &mut self.rt else {
            return;
        };

        if window_id == rt.ui_window.id() {
            match &event {
                WindowEvent::MouseInput { state, .. } => {
                    rt.ui_pointer_down = *state == ElementState::Pressed;
                }
                WindowEvent::Focused(false) | WindowEvent::CursorLeft { .. } => {
                    rt.ui_pointer_down = false;
                }
                _ => {}
            }
            if !matches!(event, WindowEvent::RedrawRequested) {
                let response = rt.egui_winit.on_window_event(&rt.ui_window, &event);
                if response.repaint && rt.ui_visible {
                    let is_pure_hover =
                        matches!(event, WindowEvent::CursorMoved { .. }) && !rt.ui_pointer_down;
                    let hover_min = Duration::from_millis(10);
                    if is_pure_hover && rt.last_ui_render.elapsed() < hover_min {
                        rt.next_ui_tick =
                            rt.next_ui_tick.min(rt.last_ui_render + hover_min);
                    } else {
                        rt.next_ui_tick = Instant::now();
                        rt.ui_window.request_redraw();
                    }
                }
            }

            match event {
                WindowEvent::CloseRequested => {
                    self.hide_ui();
                }
                WindowEvent::Resized(new_size) => {
                    rt.gpu.resize_ui(new_size.width, new_size.height);
                    if rt.ui_visible {
                        rt.ui_window.request_redraw();
                    }
                }
                WindowEvent::RedrawRequested => {
                    if !rt.ui_visible {
                        return;
                    }
                    let raw_input = rt.egui_winit.take_egui_input(&rt.ui_window);
                    let mut action = UiAction::default();
                    let pv_open = rt.preview.as_ref().is_some_and(|pv| pv.visible);
                    let (weather_snap, weather_fetching) = rt.weather.snapshot();
                    let update_snap = rt.updater.snapshot();
                    let hk_errors = rt
                        .hotkeys
                        .as_ref()
                        .map(|h| h.statuses())
                        .unwrap_or_default();
                    let sys_load = rt.build_system_load_info(&self.settings);
                    let live_audio = if self.verify.audio_demo {
                        demo_audio_levels(rt.start_time.elapsed().as_secs_f32())
                    } else {
                        rt.audio.sample()
                    };
                    let live_audio_status = if self.verify.audio_demo {
                        "Активно (WASAPI · FFT 16 полос)"
                    } else {
                        rt.audio.status_text()
                    };
                    let live = UiLiveTelemetry {
                        monitors: &rt.monitors_catalog,
                        audio: live_audio,
                        audio_status: live_audio_status,
                        diurnal: current_diurnal_mood(),
                        weather: &weather_snap,
                        weather_fetching,
                        hotkey_errors: &hk_errors,
                        system_load: &sys_load,
                        idle_seconds: rt.idle_seconds,
                        idle_freeze_progress: rt.idle_freeze_progress,
                        idle_freeze_test_active: rt.idle_freeze_test_mode,
                        update: &update_snap,
                        compiling_shaders: rt.gpu.overlay.shared.compiling_status(),
                    };
                    let full_output = rt.egui_ctx.run_ui(raw_input, |ui| {
                        action = draw_settings_ui(
                            ui,
                            &mut self.settings,
                            &mut rt.ui_state,
                            rt.edit_mode,
                            pv_open,
                            rt.overlay_paused_by_user,
                            &live,
                        );
                    });

                    let mut full_output = full_output;
                    let platform_output = std::mem::take(&mut full_output.platform_output);
                    let repaint_delay = full_output
                        .viewport_output
                        .get(&egui::ViewportId::ROOT)
                        .map(|v| v.repaint_delay)
                        .unwrap_or(Duration::from_millis(250));

                    rt.egui_winit
                        .handle_platform_output(&rt.ui_window, platform_output);
                    let ppp = egui_winit::pixels_per_point(&rt.egui_ctx, &rt.ui_window);
                    rt.gpu.ui.render_egui(
                        &rt.gpu.device,
                        &rt.gpu.queue,
                        &rt.egui_ctx,
                        full_output,
                        ppp,
                    );
                    rt.frames_ui += 1;
                    rt.last_ui_render = Instant::now();
                    if rt.frames_ui == 1 && self.verify.seconds.is_some() {
                        eprintln!("[verify] first ui frame rendered");
                    }
                    let ready_to_dump_ui = (rt.frames_overlay >= 24
                        && rt.start_time.elapsed().as_secs_f32() >= 0.50)
                        || rt.start_time.elapsed().as_secs_f32() >= 0.85
                        || rt.overlay_paused_by_user;
                    if !rt.ui_dumped && ready_to_dump_ui {
                        if let Some(dir) = &self.verify.ui_dump_dir {
                            rt.ui_dumped = true;
                            let saved_tab = rt.ui_state.active_tab;
                            let expand_id = egui::Id::unique(ui::UI_EXPAND_ALL_ID);
                            let expand = self.verify.ui_expand_all;
                            rt.egui_ctx.data_mut(|d| d.insert_temp(expand_id, expand));
                            // The last shot turns on the transient banners (tree edit, pause,
                            // reset confirmation) so their layout can be checked too.
                            let tabs = [
                                (ui::UiTab::Snow, "tab_0_snow.png", false),
                                (ui::UiTab::Frost, "tab_1_frost.png", false),
                                (ui::UiTab::Garland, "tab_2_garland.png", false),
                                (ui::UiTab::Lighting, "tab_3_light.png", false),
                                (ui::UiTab::System, "tab_4_system.png", false),
                                (ui::UiTab::System, "tab_5_banners.png", true),
                            ];
                            let sz = rt.ui_window.inner_size();
                            let dump_size = [sz.width, self.verify.ui_dump_height.unwrap_or(sz.height)];
                            let screen_rect = egui::Rect::from_min_size(
                                egui::Pos2::ZERO,
                                egui::vec2((dump_size[0] as f32) / ppp, (dump_size[1] as f32) / ppp),
                            );
                            for (tab, file_name, banners) in tabs {
                                rt.ui_state.active_tab = tab;
                                rt.ui_state.confirm_reset = banners;
                                for pass in 0..2 {
                                    let ri = egui::RawInput {
                                        screen_rect: Some(screen_rect),
                                        ..Default::default()
                                    };
                                    let mut out = rt.egui_ctx.run_ui(ri, |ui| {
                                        let _ = draw_settings_ui(
                                            ui,
                                            &mut self.settings,
                                            &mut rt.ui_state,
                                            rt.edit_mode || banners,
                                            pv_open,
                                            rt.overlay_paused_by_user || banners,
                                            &live,
                                        );
                                    });
                                    if pass == 0 {
                                        rt.gpu.ui.sync_textures(
                                            &rt.gpu.device,
                                            &rt.gpu.queue,
                                            &mut out.textures_delta,
                                        );
                                    } else {
                                        rt.gpu.ui.render_egui_to_png(
                                            &rt.gpu.device,
                                            &rt.gpu.queue,
                                            &rt.egui_ctx,
                                            out,
                                            ppp,
                                            dump_size,
                                            &dir.join(file_name),
                                        );
                                    }
                                }
                            }
                            rt.ui_state.active_tab = saved_tab;
                            rt.ui_state.confirm_reset = false;
                            rt.egui_ctx.data_mut(|d| d.insert_temp(expand_id, false));
                            eprintln!("[verify] dumped {} UI shots to {}", tabs.len(), dir.display());
                        }
                    }

                    let max_ui_delay = desired_ui_idle_interval(&self.settings, rt);
                    let clamped_delay = repaint_delay
                        .min(max_ui_delay)
                        .clamp(Duration::from_millis(7), max_ui_delay);
                    rt.next_ui_tick = Instant::now() + clamped_delay;

                    // Colour the native Windows 11 border of the frameless window for the theme.
                    let theme_sig = ui::palette::theme_signature(&self.settings);
                    if rt.ui_state.window_rounded
                        && rt.ui_state.frame_theme_applied != Some(theme_sig)
                    {
                        let c = ui::palette::border_control();
                        set_window_border_color(&rt.ui_window, [c.r(), c.g(), c.b()]);
                        rt.ui_state.frame_theme_applied = Some(theme_sig);
                    }

                    self.apply_ui_action(action);
                    if self
                        .rt
                        .as_ref()
                        .is_some_and(|r| r.want_toggle_preview)
                    {
                        if let Some(r) = &mut self.rt {
                            r.want_toggle_preview = false;
                        }
                        self.toggle_or_open_preview(event_loop);
                    }
                    if self
                        .rt
                        .as_ref()
                        .is_some_and(|r| r.want_reconcile_monitors)
                    {
                        if let Some(r) = &mut self.rt {
                            r.want_reconcile_monitors = false;
                        }
                        self.reconcile_monitors(event_loop);
                    }
                    if self.should_exit {
                        self.flush_settings_if_needed(true);
                        event_loop.exit();
                    }
                }
                _ => {}
            }
            return;
        }

        if rt
            .preview
            .as_ref()
            .is_some_and(|pv| pv.window.id() == window_id)
        {
            if let Some(pv) = &mut rt.preview {
                let need_repaint = pv.state.handle_window_event(&pv.window, &event);
                match event {
                    WindowEvent::CloseRequested => {
                        pv.visible = false;
                        pv.window.set_visible(false);
                        if rt.ui_visible {
                            rt.next_ui_tick = Instant::now();
                            rt.ui_window.request_redraw();
                        }
                    }
                    WindowEvent::Resized(new_size) => {
                        pv.gpu.resize(
                            &rt.gpu.device,
                            &rt.gpu.overlay,
                            new_size.width,
                            new_size.height,
                        );
                        if pv.visible {
                            pv.window.request_redraw();
                        }
                    }
                    WindowEvent::RedrawRequested => {
                        if !pv.visible {
                            return;
                        }
                        let demo_ov = self
                            .verify
                            .audio_demo
                            .then(|| demo_audio_levels(pv.state.sim_time));
                        let pv_idle_p = if rt.idle_freeze_test_mode {
                            rt.idle_freeze_progress
                        } else {
                            0.0
                        };
                        let (eff_preview, audio_lv) = effective_settings(
                            &self.settings,
                            &rt.audio,
                            &rt.weather,
                            demo_ov,
                            pv_idle_p,
                        );
                        pv.state.sim.set_audio_levels(audio_lv);

                        let mut want_dump_dir: Option<PathBuf> = None;
                        if !pv.dumped && rt.frames_preview >= 20 {
                            if let Some(dir) = &self.verify.preview_dump_dir {
                                pv.dumped = true;
                                want_dump_dir = Some(dir.clone());
                            }
                        }

                        if let Some(dir) = want_dump_dir {
                            // 1) Scene preset (default window + snow + garland)
                            let saved_backdrop = pv.state.backdrop;
                            let saved_loupe = pv.state.loupe_enabled;
                            let saved_cursor = pv.state.cursor_win_px;
                            let saved_in = pv.state.cursor_in_stage;

                            pv.gpu.render(
                                &rt.gpu.device,
                                &rt.gpu.queue,
                                &rt.gpu.overlay,
                                &pv.window,
                                &eff_preview,
                                rt.overlay_paused_by_user,
                                &mut pv.state,
                                Some(&dir.join("pv_0_scene.png")),
                            );

                            // 2) Dewdrop wire + Classic6 snowflakes under 2.5x Loupe centered on glowing garland/snow
                            let mut dew_settings = eff_preview.clone();
                            dew_settings.garland_style = crate::settings::GarlandStyle::Dewdrop;
                            dew_settings.flake_shape = crate::settings::FlakeShape::Classic6;
                            pv.state.loupe_enabled = true;
                            pv.state.cursor_in_stage = true;
                            pv.state.cursor_win_px = (435.0, pv.state.stage_top_px + 42.0);
                            pv.state.sim.cursor_x = 435.0;
                            pv.state.sim.cursor_y = 42.0;
                            pv.gpu.render(
                                &rt.gpu.device,
                                &rt.gpu.queue,
                                &rt.gpu.overlay,
                                &pv.window,
                                &dew_settings,
                                rt.overlay_paused_by_user,
                                &mut pv.state,
                                Some(&dir.join("pv_1_dewdrop_loupe.png")),
                            );

                            // 3) Daylight wallpaper mode
                            pv.state.backdrop = preview::PreviewBackdrop::Light;
                            pv.state.loupe_enabled = false;
                            pv.gpu.render(
                                &rt.gpu.device,
                                &rt.gpu.queue,
                                &rt.gpu.overlay,
                                &pv.window,
                                &dew_settings,
                                rt.overlay_paused_by_user,
                                &mut pv.state,
                                Some(&dir.join("pv_2_light.png")),
                            );

                            // 4) Natural flakes under 2.5x Loupe right over bright garlands (verify shape-conforming glow)
                            let mut nat_settings = eff_preview.clone();
                            nat_settings.flake_shape = crate::settings::FlakeShape::Natural;
                            nat_settings.frost_mode = crate::settings::FrostMode::Off;
                            pv.state.backdrop = preview::PreviewBackdrop::Night;
                            pv.state.loupe_enabled = true;
                            pv.state.cursor_in_stage = true;
                            pv.state.cursor_win_px = (435.0, pv.state.stage_top_px + 48.0);
                            pv.state.sim.cursor_x = 435.0;
                            pv.state.sim.cursor_y = 48.0;
                            pv.gpu.render(
                                &rt.gpu.device,
                                &rt.gpu.queue,
                                &rt.gpu.overlay,
                                &pv.window,
                                &nat_settings,
                                rt.overlay_paused_by_user,
                                &mut pv.state,
                                Some(&dir.join("pv_3_natural_loupe.png")),
                            );

                            // 5) Condensation/Steam-only verification (verifies decoupled condensation without ice crystals)
                            let mut cond_settings = eff_preview.clone();
                            cond_settings.frost_mode = FrostMode::Condensation;
                            cond_settings.cond_opacity = 0.72;
                            cond_settings.cond_width = 0.42;
                            cond_settings.cond_blur = 1.0;
                            cond_settings.cond_beads = 1.15;
                            cond_settings.cond_refract = 0.90;
                            pv.state.backdrop = preview::PreviewBackdrop::Scene;
                            pv.state.loupe_enabled = false;
                            pv.gpu.render(
                                &rt.gpu.device,
                                &rt.gpu.queue,
                                &rt.gpu.overlay,
                                &pv.window,
                                &cond_settings,
                                rt.overlay_paused_by_user,
                                &mut pv.state,
                                Some(&dir.join("pv_4_condensation_only.png")),
                            );

                            // 6) Act 1 verification: randomized TopIcicles lianas + custom wire color + 6-color custom palette
                            let mut icicle_settings = eff_preview.clone();
                            icicle_settings.frost_mode = FrostMode::Off;
                            icicle_settings.garland_layout = GarlandLayout::TopIcicles;
                            icicle_settings.garland_style = crate::settings::GarlandStyle::Vintage;
                            icicle_settings.garland_palette =
                                crate::settings::GarlandPalette::CustomPair;
                            icicle_settings.custom_palette_count = 6;
                            icicle_settings.garland_mode = crate::settings::GarlandMode::Steady;
                            icicle_settings.garland_wire_custom_color_enabled = true;
                            icicle_settings.garland_wire_color = [0.92, 0.94, 0.98];
                            icicle_settings.garland_icicle_min_bulbs = 2;
                            icicle_settings.garland_icicle_max_bulbs = 7;
                            icicle_settings.garland_icicle_randomness = 0.85;
                            pv.state.backdrop = preview::PreviewBackdrop::Night;
                            pv.state.loupe_enabled = false;
                            pv.gpu.render(
                                &rt.gpu.device,
                                &rt.gpu.queue,
                                &rt.gpu.overlay,
                                &pv.window,
                                &icicle_settings,
                                rt.overlay_paused_by_user,
                                &mut pv.state,
                                Some(&dir.join("pv_5_icicles_custom.png")),
                            );

                            // 7) Act 2 verification: TopIcicles vertical spectrum equalizer with FrequencyGradient + Peak-Hold
                            let mut eq_settings = eff_preview.clone();
                            eq_settings.frost_mode = FrostMode::Off;
                            eq_settings.garland_layout = GarlandLayout::TopIcicles;
                            eq_settings.garland_style = crate::settings::GarlandStyle::Vintage;
                            eq_settings.garland_icicle_min_bulbs = 5;
                            eq_settings.garland_icicle_max_bulbs = 7;
                            eq_settings.garland_icicle_randomness = 0.25;
                            eq_settings.audio_react_enabled = true;
                            eq_settings.audio_react_garland = true;
                            eq_settings.audio_react_mode = crate::settings::AudioReactMode::Spectrum;
                            eq_settings.audio_eq_layout = crate::settings::AudioEqLayout::LeftToRight;
                            eq_settings.audio_eq_color_mode =
                                crate::settings::AudioEqColorMode::FrequencyGradient;
                            eq_settings.audio_eq_peak_hold = true;
                            pv.state.backdrop = preview::PreviewBackdrop::Night;
                            pv.state.loupe_enabled = false;
                            pv.state.sim.audio_garland_mix = 1.0;
                            pv.gpu.render(
                                &rt.gpu.device,
                                &rt.gpu.queue,
                                &rt.gpu.overlay,
                                &pv.window,
                                &eq_settings,
                                rt.overlay_paused_by_user,
                                &mut pv.state,
                                Some(&dir.join("pv_6_audio_eq.png")),
                            );
                            pv.state.sim.audio_garland_mix = 0.0;

                            // 8) Act 3 verification: FernCrystals frost + HeavyStreams wet-glass glare + CineCombo flares + snow BehindGlass
                            let mut frost3_settings = eff_preview.clone();
                            frost3_settings.audio_react_enabled = false;
                            frost3_settings.frost_mode = FrostMode::Both;
                            frost3_settings.frost_pattern = crate::settings::FrostPattern::FernCrystals;
                            frost3_settings.frost_crystal_scale = 1.05;
                            frost3_settings.frost_width = 0.28;
                            frost3_settings.frost_opacity = 0.80;
                            frost3_settings.frost_prism_strength = 1.15;
                            frost3_settings.cond_style = crate::settings::CondensationStyle::HeavyStreams;
                            frost3_settings.cond_width = 0.36;
                            frost3_settings.cond_opacity = 0.65;
                            frost3_settings.cond_beads = 1.15;
                            frost3_settings.cond_drop_scale = 1.15;
                            frost3_settings.cond_glare_strength = 1.25;
                            frost3_settings.snow_glass_layer = crate::settings::SnowGlassLayer::BehindGlass;
                            frost3_settings.lens_flare_style = crate::settings::LensFlareStyle::CineCombo;
                            frost3_settings.lens_flare_strength = 0.95;
                            frost3_settings.lens_flare_scale = 1.45;
                            frost3_settings.lens_flare_chroma = 1.05;
                            frost3_settings.lens_flare_ghosts = 0.85;
                            frost3_settings.lens_flare_threshold = 0.35;
                            pv.state.backdrop = preview::PreviewBackdrop::Scene;
                            pv.state.loupe_enabled = false;
                            pv.gpu.render(
                                &rt.gpu.device,
                                &rt.gpu.queue,
                                &rt.gpu.overlay,
                                &pv.window,
                                &frost3_settings,
                                rt.overlay_paused_by_user,
                                &mut pv.state,
                                Some(&dir.join("pv_7_frost_ferns_glare.png")),
                            );

                            // 9) Act 3 verification: Photo-1 style ClearIceRelief + IceNeedles blades over Scene + snow InFrontOfGlass
                            let mut needles_settings = frost3_settings.clone();
                            needles_settings.frost_pattern = crate::settings::FrostPattern::IceNeedles;
                            needles_settings.frost_blend_mode =
                                crate::settings::FrostBlendMode::ClearIceRelief;
                            needles_settings.frost_opacity = 0.88;
                            needles_settings.frost_refract = 1.15;
                            needles_settings.cond_style = crate::settings::CondensationStyle::ThawFilm;
                            needles_settings.cond_opacity = 0.35;
                            needles_settings.snow_glass_layer =
                                crate::settings::SnowGlassLayer::InFrontOfGlass;
                            needles_settings.lens_flare_style = crate::settings::LensFlareStyle::Star8;
                            needles_settings.lens_flare_angle = -135.0;
                            needles_settings.lens_flare_sharpness = 1.15;
                            needles_settings.lens_flare_strength = 0.80;
                            pv.state.backdrop = preview::PreviewBackdrop::Scene;
                            pv.gpu.render(
                                &rt.gpu.device,
                                &rt.gpu.queue,
                                &rt.gpu.overlay,
                                &pv.window,
                                &needles_settings,
                                rt.overlay_paused_by_user,
                                &mut pv.state,
                                Some(&dir.join("pv_8_ice_needles_front_snow.png")),
                            );

                            // 10) Act 3 verification: Photo-3 style HoarCrust + AdaptiveGlass on bright Light wallpaper + tilted Anamorphic flare
                            let mut hoar_settings = frost3_settings.clone();
                            hoar_settings.frost_mode = FrostMode::Frost;
                            hoar_settings.frost_pattern = crate::settings::FrostPattern::HoarCrust;
                            hoar_settings.frost_blend_mode =
                                crate::settings::FrostBlendMode::AdaptiveGlass;
                            hoar_settings.frost_opacity = 0.82;
                            hoar_settings.frost_width = 0.30;
                            hoar_settings.lens_flare_style =
                                crate::settings::LensFlareStyle::Anamorphic;
                            hoar_settings.lens_flare_angle = -145.0;
                            hoar_settings.lens_flare_strength = 0.75;
                            pv.state.backdrop = preview::PreviewBackdrop::Light;
                            pv.gpu.render(
                                &rt.gpu.device,
                                &rt.gpu.queue,
                                &rt.gpu.overlay,
                                &pv.window,
                                &hoar_settings,
                                rt.overlay_paused_by_user,
                                &mut pv.state,
                                Some(&dir.join("pv_9_hoar_crust_daylight.png")),
                            );

                            // 11) Act 4 verification: Frontal/radial Z-wind (toward viewer + radial motion blur + Z-corridor bokeh)
                            let mut zwind_settings = eff_preview.clone();
                            zwind_settings.snow_enabled = true;
                            zwind_settings.snow_amount = 2200;
                            zwind_settings.wind = 0.0;
                            zwind_settings.wind_wander_enabled = false;
                            zwind_settings.wind_z = 0.95;
                            zwind_settings.wind_z_radial = 1.25;
                            zwind_settings.wind_z_center_x = 0.50;
                            zwind_settings.wind_z_center_y = 0.44;
                            zwind_settings.motion_blur = 1.85;
                            zwind_settings.motion_blur_style =
                                crate::settings::MotionBlurStyle::BlizzardStreaks;
                            zwind_settings.depth_blur = 5.5;
                            zwind_settings.frost_mode = FrostMode::Off;
                            pv.state.backdrop = preview::PreviewBackdrop::Night;
                            pv.state.sim.wind_z_smooth = zwind_settings.wind_z;
                            for _ in 0..24 {
                                pv.gpu.render(
                                    &rt.gpu.device,
                                    &rt.gpu.queue,
                                    &rt.gpu.overlay,
                                    &pv.window,
                                    &zwind_settings,
                                    rt.overlay_paused_by_user,
                                    &mut pv.state,
                                    None,
                                );
                            }
                            pv.gpu.render(
                                &rt.gpu.device,
                                &rt.gpu.queue,
                                &rt.gpu.overlay,
                                &pv.window,
                                &zwind_settings,
                                rt.overlay_paused_by_user,
                                &mut pv.state,
                                Some(&dir.join("pv_10_frontal_z_wind.png")),
                            );

                            // 12) Stage D verification: Antigravity-style CornerDust frost (corner-anchored powder + hairline scratches)
                            let mut corner_settings = eff_preview.clone();
                            corner_settings.audio_react_enabled = false;
                            corner_settings.garland_enabled = false;
                            corner_settings.tree_enabled = false;
                            corner_settings.snow_amount = 180;
                            corner_settings.frost_mode = FrostMode::Frost;
                            corner_settings.frost_pattern = crate::settings::FrostPattern::CornerDust;
                            corner_settings.frost_blend_mode =
                                crate::settings::FrostBlendMode::AdaptiveGlass;
                            corner_settings.frost_width = 0.24;
                            corner_settings.frost_opacity = 0.84;
                            corner_settings.frost_crystal_scale = 1.0;
                            corner_settings.frost_crystal_detail = 0.85;
                            corner_settings.frost_prism_strength = 0.55;
                            pv.state.backdrop = preview::PreviewBackdrop::Night;
                            pv.state.pending_frost_action = FrostAction::RefreezeAll;
                            pv.gpu.render(
                                &rt.gpu.device,
                                &rt.gpu.queue,
                                &rt.gpu.overlay,
                                &pv.window,
                                &corner_settings,
                                rt.overlay_paused_by_user,
                                &mut pv.state,
                                Some(&dir.join("pv_11_corner_frost_antigravity.png")),
                            );

                            // 13) Stage D verification: Idle Freeze DeepGlaze scenario at progress=0.85 over Scene
                            let mut idle_base = eff_preview.clone();
                            idle_base.audio_react_enabled = false;
                            idle_base.frost_mode = FrostMode::Off;
                            idle_base.frost_pattern = crate::settings::FrostPattern::CornerDust;
                            idle_base.idle_freeze_scenario =
                                crate::settings::IdleFreezeScenario::DeepGlaze;
                            let idle_deep = apply_system_modulation(
                                &idle_base,
                                AudioLevels::default(),
                                None,
                                None,
                                0.85,
                            );
                            pv.state.backdrop = preview::PreviewBackdrop::Scene;
                            pv.state.pending_frost_action = FrostAction::RefreezeAll;
                            pv.gpu.render(
                                &rt.gpu.device,
                                &rt.gpu.queue,
                                &rt.gpu.overlay,
                                &pv.window,
                                &idle_deep,
                                rt.overlay_paused_by_user,
                                &mut pv.state,
                                Some(&dir.join("pv_12_idle_freeze_deep.png")),
                            );

                            pv.state.backdrop = saved_backdrop;
                            pv.state.loupe_enabled = saved_loupe;
                            pv.state.cursor_win_px = saved_cursor;
                            pv.state.cursor_in_stage = saved_in;
                        } else {
                            pv.gpu.render(
                                &rt.gpu.device,
                                &rt.gpu.queue,
                                &rt.gpu.overlay,
                                &pv.window,
                                &eff_preview,
                                rt.overlay_paused_by_user,
                                &mut pv.state,
                                None,
                            );
                        }
                        rt.frames_preview += 1;
                        let pv_now = Instant::now();
                        smooth_fps_ema(&mut rt.pv_fps_ema, &mut rt.last_pv_frame_ts, pv_now);
                        if rt.frames_preview == 1 && self.verify.seconds.is_some() {
                            eprintln!("[verify] first preview frame rendered");
                        }
                        if pv.state.want_toggle_overlay_pause {
                            pv.state.want_toggle_overlay_pause = false;
                            self.toggle_overlay_user_pause();
                        }
                    }
                    _ => {
                        if need_repaint && pv.visible {
                            pv.window.request_redraw();
                        }
                    }
                }
            }
            return;
        }

        if window_id == rt.overlay_window.id() {
            match event {
                WindowEvent::Resized(new_size) => {
                    rt.sim
                        .resize(new_size.width as f32, new_size.height as f32, &self.settings);
                    rt.gpu.resize_overlay(
                        new_size.width,
                        new_size.height,
                        rt.sim.bins_count,
                    );
                }
                WindowEvent::CursorMoved { position, .. } => {
                    rt.edit_cursor = (position.x as f32, position.y as f32);
                    if rt.edit_mode {
                        if let Some((dx, dy)) = rt.edit_drag_offset {
                            let max_x = (rt.sim.width - 40.0).max(0.0);
                            let max_y = (rt.sim.height - 40.0).max(0.0);
                            let min_x = -(self.settings.tree_width - 40.0);
                            let min_y = -(self.settings.tree_height - 40.0);
                            self.settings.tree_x = Some((rt.edit_cursor.0 - dx).clamp(min_x, max_x));
                            self.settings.tree_y = Some((rt.edit_cursor.1 - dy).clamp(min_y, max_y));
                            if matches!(
                                self.settings.garland_layout,
                                GarlandLayout::AroundTree | GarlandLayout::SpiralTree
                            ) {
                                rt.rebuild_garlands(&self.settings);
                            }
                            self.mark_dirty();
                        }
                    }
                }
                WindowEvent::MouseInput {
                    state,
                    button: WinitMouseButton::Left,
                    ..
                } => {
                    if let Some(rt) = &mut self.rt {
                        if rt.edit_mode {
                            match state {
                                ElementState::Pressed => {
                                    let tr = rt.sim.tree_rect(&self.settings);
                                    if rt.edit_cursor.0 >= tr.x - 16.0
                                        && rt.edit_cursor.0 <= tr.x + tr.w + 16.0
                                        && rt.edit_cursor.1 >= tr.y - 16.0
                                        && rt.edit_cursor.1 <= tr.y + tr.h + 16.0
                                    {
                                        rt.edit_drag_offset = Some((
                                            rt.edit_cursor.0 - tr.x,
                                            rt.edit_cursor.1 - tr.y,
                                        ));
                                    }
                                }
                                ElementState::Released => {
                                    rt.edit_drag_offset = None;
                                }
                            }
                        }
                    }
                }
                WindowEvent::MouseWheel { delta, .. } => {
                    let mut scaled = false;
                    if let Some(rt) = &mut self.rt {
                        if rt.edit_mode {
                            let lines = match delta {
                                MouseScrollDelta::LineDelta(_, y) => y,
                                MouseScrollDelta::PixelDelta(pos) => pos.y as f32 / 40.0,
                            };
                            let factor = (1.0 + lines * 0.06).clamp(0.75, 1.35);
                            let aspect = rt.ui_state.base_aspect.clamp(0.35, 3.0);
                            let old_w = self.settings.tree_width;
                            let old_h = self.settings.tree_height;
                            let new_w = (old_w * factor).clamp(120.0, 720.0);
                            let new_h = (new_w * aspect).clamp(120.0, 960.0);
                            let tr = rt.sim.tree_rect(&self.settings);
                            self.settings.tree_x = Some(tr.x + (old_w - new_w) * 0.5);
                            self.settings.tree_y = Some(tr.y + (old_h - new_h) * 0.5);
                            self.settings.tree_width = new_w;
                            self.settings.tree_height = new_h;
                            if matches!(
                                self.settings.garland_layout,
                                GarlandLayout::AroundTree | GarlandLayout::SpiralTree
                            ) {
                                rt.rebuild_garlands(&self.settings);
                            }
                            scaled = true;
                            if rt.ui_visible {
                                rt.next_ui_tick = Instant::now();
                                rt.ui_window.request_redraw();
                            }
                        }
                    }
                    if scaled {
                        self.mark_dirty();
                    }
                }
                WindowEvent::KeyboardInput { event, .. } => {
                    if event.state == ElementState::Pressed
                        && event.logical_key == Key::Named(NamedKey::Escape)
                    {
                        self.set_edit_mode(false);
                    }
                }
                WindowEvent::RedrawRequested => {
                    let now = Instant::now();
                    let elapsed = shader_time(now - rt.start_time);
                    let demo_ov = self.verify.audio_demo.then(|| demo_audio_levels(elapsed));
                    let (eff, audio_lv) = effective_settings(
                        &self.settings,
                        &rt.audio,
                        &rt.weather,
                        demo_ov,
                        rt.idle_freeze_progress,
                    );
                    rt.sim.set_audio_levels(audio_lv);
                    let exclude_wins: Vec<Arc<Window>> = rt.overlay_windows().cloned().collect();
                    let exclude_refs: Vec<&Window> = exclude_wins.iter().map(|w| &**w).collect();

                    let (status_updated, sim_ms, r_stats) = step_and_render_overlay_slot(
                        0,
                        now,
                        elapsed,
                        &rt.gpu.device,
                        &rt.gpu.queue,
                        &rt.primary_mon,
                        &rt.overlay_window,
                        &exclude_refs,
                        &mut rt.gpu.overlay,
                        &mut rt.sim,
                        &mut rt.last_sim_tick,
                        &mut rt.pending_frost_action,
                        &mut rt.wda_excluded,
                        &mut rt.backdrop_refresh_until,
                        &mut rt.last_ledge_poll,
                        &mut rt.prev_ledges_enabled,
                        &eff,
                        self.settings.desktop_blend_enabled,
                        self.settings.allow_capture,
                        self.settings.freeze_backdrop_for_capture,
                        self.settings.safe_gaming_overlay,
                        rt.paused_by_fullscreen || rt.overlay_paused_by_user,
                        rt.edit_mode,
                        self.verify.seconds,
                    );
                    let ov_now = Instant::now();
                    smooth_fps_ema(&mut rt.ov_fps_ema, &mut rt.last_ov_frame_ts, ov_now);
                    smooth_ms(&mut rt.last_sim_ms, sim_ms);
                    smooth_ms(&mut rt.last_cap_ms, r_stats.desktop_cap_ms);
                    smooth_ms(&mut rt.last_gpu_submit_ms, r_stats.gpu_submit_ms);
                    rt.last_render_stats = r_stats;
                    if status_updated {
                        rt.ui_state.status_message =
                            "Фон обновлён — оверлей видим на скриншотах и OBS".to_owned();
                        if rt.ui_visible {
                            rt.next_ui_tick = Instant::now();
                            rt.ui_window.request_redraw();
                        }
                    }

                    if !r_stats.compiling {
                        rt.frames_overlay += 1;
                        if rt.frames_overlay == 1 {
                            rt.verify_steady_start = Some(Instant::now());
                            if self.verify.seconds.is_some() {
                                eprintln!("[verify] first overlay frame rendered");
                            }
                        } else if rt.frames_overlay == 2 {
                            // Drop frame-1 lazy shader compile spike from steady-state submit timing.
                            rt.last_gpu_submit_ms = r_stats.gpu_submit_ms;
                        }
                    }

                    if let Some(limit) = self.verify.seconds {
                        let steady_elapsed = rt
                            .verify_steady_start
                            .map(|t| t.elapsed().as_secs_f32())
                            .unwrap_or(0.0);
                        if steady_elapsed >= limit {
                            self.write_verify_report();
                            self.should_exit = true;
                            event_loop.exit();
                        }
                    }
                }
                _ => {}
            }
            return;
        }

        if let Some(slot_idx) = rt
            .secondary_slots
            .iter()
            .position(|s| s.window.id() == window_id)
        {
            match event {
                WindowEvent::Resized(new_size) => {
                    let slot = &mut rt.secondary_slots[slot_idx];
                    slot.sim.resize(
                        new_size.width as f32,
                        new_size.height as f32,
                        &self.settings,
                    );
                    slot.gpu.resize(
                        &rt.gpu.device,
                        &rt.gpu.queue,
                        new_size.width,
                        new_size.height,
                        slot.sim.bins_count,
                    );
                }
                WindowEvent::RedrawRequested => {
                    let now = Instant::now();
                    let elapsed = shader_time(now - rt.start_time);
                    let demo_ov = self.verify.audio_demo.then(|| demo_audio_levels(elapsed));
                    let (mut eff, audio_lv) = effective_settings(
                        &self.settings,
                        &rt.audio,
                        &rt.weather,
                        demo_ov,
                        rt.idle_freeze_progress,
                    );
                    if !rt.secondary_slots[slot_idx].mon.is_primary {
                        eff = scale_settings_for_secondary(
                            &eff,
                            self.settings.secondary_monitor_scale,
                        );
                    } else {
                        eff.tree_enabled = false;
                    }
                    let exclude_wins: Vec<Arc<Window>> = rt.overlay_windows().cloned().collect();
                    let exclude_refs: Vec<&Window> = exclude_wins.iter().map(|w| &**w).collect();

                    let slot = &mut rt.secondary_slots[slot_idx];
                    slot.sim.set_audio_levels(audio_lv);
                    let _ = step_and_render_overlay_slot(
                        slot_idx + 1,
                        now,
                        elapsed,
                        &rt.gpu.device,
                        &rt.gpu.queue,
                        &slot.mon,
                        &slot.window,
                        &exclude_refs,
                        &mut slot.gpu,
                        &mut slot.sim,
                        &mut slot.last_sim_tick,
                        &mut slot.pending_frost_action,
                        &mut slot.wda_excluded,
                        &mut slot.backdrop_refresh_until,
                        &mut slot.last_ledge_poll,
                        &mut slot.prev_ledges_enabled,
                        &eff,
                        self.settings.desktop_blend_enabled,
                        self.settings.allow_capture,
                        self.settings.freeze_backdrop_for_capture,
                        self.settings.safe_gaming_overlay,
                        rt.paused_by_fullscreen || rt.overlay_paused_by_user,
                        false,
                        self.verify.seconds,
                    );
                }
                _ => {}
            }
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if self.should_exit {
            self.flush_settings_if_needed(true);
            event_loop.exit();
            return;
        }

        if let Some(limit) = self.verify.seconds {
            if let Some(rt) = &self.rt {
                let steady_done = rt
                    .verify_steady_start
                    .map(|t| t.elapsed().as_secs_f32() >= limit)
                    .unwrap_or(false);
                if steady_done || rt.start_time.elapsed().as_secs_f32() >= limit + 55.0 {
                    self.write_verify_report();
                    self.should_exit = true;
                    event_loop.exit();
                    return;
                }
            }
        }

        self.flush_settings_if_needed(false);

        // Windows does not resize the overlays on a resolution change or monitor hot-plug.
        if let Some(rt) = &mut self.rt
            && rt.last_monitor_poll.elapsed() >= Duration::from_secs(1)
        {
            rt.last_monitor_poll = Instant::now();
            if enumerate_monitors() != rt.monitors_catalog {
                rt.want_reconcile_monitors = true;
            }
        }

        if self
            .rt
            .as_ref()
            .is_some_and(|r| r.want_toggle_preview)
        {
            if let Some(r) = &mut self.rt {
                r.want_toggle_preview = false;
            }
            self.toggle_or_open_preview(event_loop);
        }
        if self
            .rt
            .as_ref()
            .is_some_and(|r| r.want_reconcile_monitors)
        {
            if let Some(r) = &mut self.rt {
                r.want_reconcile_monitors = false;
            }
            self.reconcile_monitors(event_loop);
        }

        let Some(rt) = &mut self.rt else {
            return;
        };

        notify_about_to_wait_alive();

        let now = Instant::now();
        if self.verify.seconds.is_none() {
            if self.settings.auto_pause_fullscreen {
                if now.duration_since(rt.last_fullscreen_check) >= Duration::from_millis(350) {
                    rt.last_fullscreen_check = now;
                    let pv_win = rt.preview.as_ref().map(|p| &*p.window);
                    let all_wins: Vec<&Window> = rt.overlay_windows().map(|w| &**w).collect();
                    let fs = is_fullscreen_app_active(&all_wins, &rt.ui_window, pv_win);
                    if fs != rt.paused_by_fullscreen {
                        let was_sleep = rt.paused_by_fullscreen || rt.overlay_paused_by_user;
                        rt.paused_by_fullscreen = fs;
                        rt.ui_state.status_message = if fs {
                            "Автопауза: обнаружено полноэкранное приложение".to_owned()
                        } else if rt.overlay_paused_by_user {
                            "Оверлей на паузе (режим предпросмотра)".to_owned()
                        } else {
                            "Возобновлено: полноэкранный режим закрыт".to_owned()
                        };
                        if rt.ui_visible {
                            rt.next_ui_tick = now;
                            rt.ui_window.request_redraw();
                        }
                        self.apply_overlay_sleep_state(was_sleep, now);
                    }
                }
            } else if rt.paused_by_fullscreen {
                let was_sleep = rt.paused_by_fullscreen || rt.overlay_paused_by_user;
                rt.paused_by_fullscreen = false;
                self.apply_overlay_sleep_state(was_sleep, now);
            }
        }

        let Some(rt) = &mut self.rt else {
            return;
        };
        if self.verify.seconds.is_none()
            && (self.settings.idle_freeze_enabled
                || rt.idle_freeze_test_mode
                || rt.idle_freeze_progress > 0.0)
        {
            if now.duration_since(rt.last_idle_poll) >= Duration::from_millis(100) {
                rt.last_idle_poll = now;
                rt.idle_seconds = system_idle_seconds();
            }
            let idle_dt = now.duration_since(rt.last_idle_step).as_secs_f32();
            rt.last_idle_step = now;
            rt.idle_freeze_progress = step_idle_freeze_progress(
                rt.idle_freeze_progress,
                rt.idle_seconds,
                idle_dt,
                &self.settings,
                rt.idle_freeze_test_mode,
                rt.paused_by_fullscreen,
            );
        } else {
            rt.last_idle_step = now;
            rt.idle_freeze_progress = 0.0;
        }
        let overlay_sleep = rt.paused_by_fullscreen || rt.overlay_paused_by_user;
        if !overlay_sleep
            && !rt.edit_mode
            && now.duration_since(rt.last_zorder_check) >= Duration::from_millis(350)
        {
            if self.settings.overlay_layer_mode == OverlayLayerMode::DesktopOnly {
                rt.last_zorder_check = now;
                let ov_wins: Vec<&Window> = rt.overlay_windows().map(|w| &**w).collect();
                ensure_overlays_desktop_only(&ov_wins);
            } else if self.settings.accumulate
                && self.settings.drift_taskbar_mode == DriftTaskbarMode::OverTaskbar
            {
                rt.last_zorder_check = now;
                let pv_win = rt.preview.as_ref().filter(|p| p.visible).map(|p| &*p.window);
                let ov_wins: Vec<&Window> = rt.overlay_windows().map(|w| &**w).collect();
                ensure_overlays_above_taskbar(
                    &ov_wins,
                    &rt.ui_window,
                    pv_win,
                    self.settings.always_on_top_ui,
                );
            }
        }
        let fps = self.settings.target_fps.clamp(24, 144) as f64;
        let frame_dt = Duration::from_secs_f64(1.0 / fps);

        if !overlay_sleep && now >= rt.next_overlay_tick {
            rt.overlay_window.request_redraw();
            let next = rt.next_overlay_tick + frame_dt;
            rt.next_overlay_tick = if next <= now { now + frame_dt } else { next };
        }
        for slot in &mut rt.secondary_slots {
            if !overlay_sleep && now >= slot.next_overlay_tick {
                slot.window.request_redraw();
                let next = slot.next_overlay_tick + frame_dt;
                slot.next_overlay_tick = if next <= now { now + frame_dt } else { next };
            }
        }
        if let Some(pv) = &mut rt.preview {
            if pv.visible && !pv.state.paused && now >= pv.next_tick {
                pv.window.request_redraw();
                let next = pv.next_tick + frame_dt;
                pv.next_tick = if next <= now { now + frame_dt } else { next };
            }
        }

        if rt.ui_visible && now >= rt.next_ui_tick {
            rt.ui_window.request_redraw();
            let ui_interval = desired_ui_idle_interval(&self.settings, rt);
            rt.next_ui_tick = now + ui_interval;
        }

        let next_fs_tick = if self.verify.seconds.is_none() && self.settings.auto_pause_fullscreen {
            rt.last_fullscreen_check + Duration::from_millis(350)
        } else {
            now + Duration::from_secs(60)
        };
        let mut wake_at = if overlay_sleep {
            next_fs_tick
        } else {
            let mut m = rt.next_overlay_tick.min(next_fs_tick);
            for slot in &rt.secondary_slots {
                m = m.min(slot.next_overlay_tick);
            }
            m
        };
        if let Some(pv) = &rt.preview {
            if pv.visible && !pv.state.paused {
                wake_at = wake_at.min(pv.next_tick);
            }
        }
        if rt.ui_visible {
            wake_at = wake_at.min(rt.next_ui_tick);
        }
        self.sync_modal_keepalive_targets();
        event_loop.set_control_flow(ControlFlow::WaitUntil(wake_at));
    }

    fn exiting(&mut self, _event_loop: &ActiveEventLoop) {
        uninstall_modal_keepalive_timer();
        self.flush_settings_if_needed(true);
    }
}

/// Target background refresh cadence for the settings window so live visualizers (equalizer,
/// idle-freeze bar, system telemetry) stay fluid without burning unnecessary CPU when static.
fn desired_ui_idle_interval(settings: &Settings, rt: &Runtime) -> Duration {
    if rt.gpu.overlay.shared.compiling_status().is_some() {
        Duration::from_millis(33)
    } else if settings.audio_react_enabled && rt.ui_state.active_tab == ui::UiTab::Lighting {
        Duration::from_millis(16)
    } else if rt.ui_state.active_tab == ui::UiTab::Frost
        && (rt.idle_freeze_test_mode || rt.idle_freeze_progress > 0.001)
    {
        Duration::from_millis(33)
    } else if rt.ui_state.active_tab == ui::UiTab::System {
        Duration::from_millis(180)
    } else {
        Duration::from_millis(250)
    }
}

/// The saved settings with this frame's audio, time-of-day, weather and idle-freeze influence applied.
fn effective_settings(
    settings: &Settings,
    audio: &AudioReactor,
    weather: &WeatherWorker,
    audio_override: Option<AudioLevels>,
    idle_freeze_progress: f32,
) -> (Settings, AudioLevels) {
    let audio_lv = if let Some(ov) = audio_override {
        ov
    } else if settings.audio_react_enabled {
        audio.sample()
    } else {
        AudioLevels::default()
    };
    let diurnal = settings.time_of_day_enabled.then(current_diurnal_mood);
    let weather_snap = settings.weather_sync_enabled.then(|| weather.snapshot().0);
    (
        apply_system_modulation(
            settings,
            audio_lv,
            diurnal,
            weather_snap.as_ref(),
            idle_freeze_progress,
        ),
        audio_lv,
    )
}

/// Shader clocks are f32: after a day of uptime raw seconds step by ~8 ms and the
/// animation stutters. Wrapping keeps sub-millisecond steps at the cost of one phase
/// jump every four hours.
const SHADER_TIME_WRAP_SECS: f32 = 14_400.0;

fn shader_time(since_start: Duration) -> f32 {
    (since_start.as_secs_f64() % SHADER_TIME_WRAP_SECS as f64) as f32
}

fn smooth_fps_ema(ema: &mut f32, prev_ts: &mut Instant, now: Instant) {
    let dt = (now - *prev_ts).as_secs_f32();
    *prev_ts = now;
    if dt > 0.0005 && dt < 1.0 {
        let inst = 1.0 / dt;
        *ema = if *ema <= 0.1 {
            inst
        } else {
            *ema * 0.86 + inst * 0.14
        };
    }
}

fn smooth_ms(ema: &mut f32, sample: f32) {
    *ema = if *ema <= 0.0001 {
        sample
    } else {
        *ema * 0.85 + sample * 0.15
    };
}

#[allow(clippy::too_many_arguments)]
fn step_and_render_overlay_slot(
    slot_idx: usize,
    now: Instant,
    elapsed: f32,
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    mon: &MonitorInfo,
    window: &Window,
    exclude_overlays: &[&Window],
    gpu_overlay: &mut OverlayGpu,
    sim: &mut Simulation,
    last_sim_tick: &mut Instant,
    pending_frost_action: &mut FrostAction,
    wda_excluded: &mut bool,
    backdrop_refresh_until: &mut Option<Instant>,
    last_ledge_poll: &mut Instant,
    prev_ledges_enabled: &mut bool,
    eff_settings: &Settings,
    desktop_blend_enabled: bool,
    allow_capture: bool,
    freeze_backdrop_for_capture: bool,
    safe_gaming_overlay: bool,
    paused_by_fullscreen: bool,
    edit_mode: bool,
    verify_sec: Option<f32>,
) -> (bool, f32, OverlayRenderStats) {
    let sim_t0 = Instant::now();
    let dt = (now - *last_sim_tick).as_secs_f32().clamp(0.001, 0.05);
    *last_sim_tick = now;

    let global_cursor = cursor_screen_pos();
    let (cx, cy) = cursor_local_pos(global_cursor, mon);
    let left_down = if safe_gaming_overlay {
        false
    } else {
        is_left_mouse_down()
    };
    sim.update_cursor(cx, cy, dt, left_down, edit_mode, eff_settings);

    if slot_idx == 0 {
        if let Some(vsec) = verify_sec {
            if elapsed > vsec * 0.25 && elapsed < vsec * 0.65 {
                let t = (elapsed - vsec * 0.25) / (vsec * 0.40).max(0.01);
                let sx = sim.width * (0.04 + 0.22 * t);
                let sy = sim.height * (0.12 + 0.15 * (t * 6.0).sin().abs());
                sim.prev_cursor_x = sim.cursor_x;
                sim.prev_cursor_y = sim.cursor_y;
                sim.cursor_x = sx;
                sim.cursor_y = sy;
                sim.wipe_active = true;
            }
        }
    }

    sim.update(dt, elapsed, edit_mode, eff_settings);

    if !paused_by_fullscreen {
        let poll_elapsed = (now - *last_ledge_poll).as_secs_f32();
        let ledge_poll_interval = if is_in_modal_loop() { 0.14 } else { 0.045 };
        let ledges_wanted = eff_settings.snow_window_ledges && !safe_gaming_overlay;
        if ledges_wanted && poll_elapsed >= ledge_poll_interval {
            *last_ledge_poll = now;
            let raw = collect_window_ledges(
                exclude_overlays,
                mon.x as f32,
                mon.y as f32,
                sim.width,
                sim.height,
                MAX_LEDGES,
                eff_settings.accumulate,
            );
            sim.update_window_ledges(&raw, poll_elapsed, true);
        } else if !ledges_wanted && *prev_ledges_enabled {
            *last_ledge_poll = now;
            sim.update_window_ledges(&[], poll_elapsed.max(0.016), false);
        }
        *prev_ledges_enabled = ledges_wanted;
        sim.update_glass_drops(dt, elapsed, eff_settings);
    }
    let sim_ms = sim_t0.elapsed().as_secs_f32() * 1000.0;

    let eff_desktop_blend = desktop_blend_enabled && !safe_gaming_overlay;
    let eff_allow_capture = allow_capture || safe_gaming_overlay;
    let eff_freeze_backdrop = freeze_backdrop_for_capture && !safe_gaming_overlay;

    let mut refreshed_status = false;
    if let Some(deadline) = *backdrop_refresh_until {
        if now >= deadline {
            *backdrop_refresh_until = None;
            let want_exclude = eff_desktop_blend && !eff_allow_capture;
            let ok = set_exclude_from_capture(window, want_exclude);
            *wda_excluded = want_exclude && ok;
            if slot_idx == 0 && eff_allow_capture {
                refreshed_status = true;
            }
        }
    }

    let mut backdrop_mode = if !eff_desktop_blend {
        DesktopBackdropMode::Disabled
    } else if backdrop_refresh_until.is_some() || !eff_allow_capture {
        if *wda_excluded {
            DesktopBackdropMode::LiveCapture
        } else {
            DesktopBackdropMode::Disabled
        }
    } else if eff_freeze_backdrop {
        DesktopBackdropMode::FrozenForScreenshot
    } else {
        DesktopBackdropMode::Disabled
    };
    // Pause live DXGI Desktop Duplication & cross-API D3D11<->DX12 fence sync while Windows
    // runs a modal SC_MOVE / menu loop so dragging windows stays light and never deadlocks DWM.
    if is_in_modal_loop() && backdrop_mode == DesktopBackdropMode::LiveCapture {
        backdrop_mode = DesktopBackdropMode::FrozenForScreenshot;
    }

    let r_stats = gpu_overlay.render(
        device,
        queue,
        sim,
        eff_settings,
        elapsed,
        dt,
        paused_by_fullscreen,
        edit_mode,
        *pending_frost_action,
        backdrop_mode,
    );
    // Keep the request for the next frame if this one could not be drawn.
    if r_stats.rendered {
        *pending_frost_action = FrostAction::None;
    }
    (refreshed_status, sim_ms, r_stats)
}

/// The release build has no console, so a panic would close the app without a trace:
/// append it to crash.log next to the config and tell the user.
fn install_panic_hook(show_box: bool) {
    std::panic::set_hook(Box::new(move |info| {
        use std::io::Write;
        let text = info.to_string();
        let path = settings::config_path().with_file_name("crash.log");
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(mut log) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
        {
            let _ = writeln!(log, "{text}\n");
        }
        eprintln!("{text}");
        if show_box {
            show_message_box(
                &format!(
                    "Внутренняя ошибка AmbientDesk:\n\n{text}\n\nЗаписано в {}",
                    path.display()
                ),
                true,
            );
        }
    }));
}

fn main() {
    let verify = parse_verify_args();
    install_panic_hook(verify.seconds.is_none());
    // Smoke-test runs may overlap a normal copy; two normal copies would double the snow,
    // fight over hotkeys and overwrite each other's config.
    if verify.seconds.is_none() && !acquire_single_instance("AmbientDesk_single_instance") {
        show_message_box(
            "AmbientDesk уже запущен — значок в трее рядом с часами.",
            false,
        );
        return;
    }
    let (settings, startup_notice) = if verify.seconds.is_some() {
        let mut s = if verify.clean_start {
            Settings::clean_first_launch()
        } else {
            Settings::default()
        };
        if verify.low_end {
            s.apply_low_end_preset();
        }
        if let Some(n) = verify.snow_amount {
            s.snow_amount = n;
            if n > 0 && !verify.clean_start {
                s.snow_enabled = true;
            }
        }
        if let Some(q) = verify.quality {
            s.render_quality = q;
        }
        if let Some(theme) = verify.ui_theme {
            s.ui_theme = theme;
        }
        if verify.all_monitors {
            s.monitor_mode = settings::MonitorMode::All;
        }
        if verify.desktop_only {
            s.overlay_layer_mode = OverlayLayerMode::DesktopOnly;
        }
        if verify.audio_demo {
            s.audio_react_enabled = true;
            s.audio_react_mode = settings::AudioReactMode::Spectrum;
        }
        (s, None)
    } else {
        load_settings()
    };

    let event_loop = EventLoop::<UserEvent>::with_user_event()
        .build()
        .expect("create event loop");

    let proxy_tray = event_loop.create_proxy();
    TrayIconEvent::set_event_handler(Some(move |ev| {
        let _ = proxy_tray.send_event(UserEvent::TrayIcon(ev));
    }));

    let proxy_menu = event_loop.create_proxy();
    MenuEvent::set_event_handler(Some(move |ev| {
        let _ = proxy_menu.send_event(UserEvent::TrayMenu(ev));
    }));

    let proxy_app = event_loop.create_proxy();
    let mut app = App::new(settings, startup_notice, verify, proxy_app);
    let _ = event_loop.run_app(&mut app);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shader_time_keeps_frame_steps_after_days_of_uptime() {
        let uptime = Duration::from_secs(3 * 86_400 + 3 * 3_600);
        let step = shader_time(uptime + Duration::from_millis(16)) - shader_time(uptime);
        assert!((step - 0.016).abs() < 0.002, "step was {step}");
    }
}
