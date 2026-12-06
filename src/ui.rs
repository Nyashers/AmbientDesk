use crate::audio_react::{AudioLevels, AUDIO_BANDS};
use crate::gpu::FrostAction;
use crate::hotkeys::{HotkeyAction, HOTKEY_COMBO_CHOICES};
use crate::settings::{
    AudioEqColorMode, AudioEqLayout, AudioReactMode, BokehShape, CondensationStyle, CursorSnowMode,
    DriftTaskbarMode, FlakeShape, FocusPlane, FrostBlendMode, FrostEraseMode, FrostMode,
    FrostPattern, GarlandLayout, GarlandMode, GarlandPalette, GarlandStyle, GlowBlendMode,
    IdleFreezeScenario, LensFlareStyle, MonitorMode, MotionBlurStyle, OverlayLayerMode,
    is_portable_mode, PhysicsDetail, RenderQuality, Settings, SnowGlassLayer, UiTheme,
    WireMaterial, WireStyle, APP_NAME, APP_RELEASES_URL, APP_SUBTITLE, APP_VERSION,
    MAX_CUSTOM_PALETTE_COLORS,
};
use crate::sys_events::{DiurnalMood, UpdateSnapshot, WeatherSnapshot};
use crate::win_util::{load_cyrillic_font_bytes, MonitorInfo};
use std::path::Path;
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UiTab {
    #[default]
    Snow,
    Frost,
    Garland,
    Lighting,
    System,
}

pub struct UiState {
    pub active_tab: UiTab,
    pub status_message: String,
    pub base_aspect: f32,
    pub profile_name_input: String,
    pub profiles_cache: Vec<String>,
    /// Inline quick-save bar toggled from the preset strip at the top of the window.
    pub save_preset_open: bool,
    /// Pending confirmation before deleting a saved profile from disk.
    pub confirm_delete_profile: Option<String>,
    /// "Сбросить настройки" waits for a second, explicit confirmation.
    pub confirm_reset: bool,
    /// Windows 11 rounds the frameless window and draws its border; on Windows 10 the
    /// window draws its own square border.
    pub window_rounded: bool,
    /// Theme the native window border was last coloured for.
    /// Signature of the theme/custom colours last painted onto the native Win11 border.
    pub frame_theme_applied: Option<u64>,
    /// Hides the in-app GitHub update notice for the current session.
    pub update_banner_dismissed: bool,
}

impl Default for UiState {
    fn default() -> Self {
        Self {
            active_tab: UiTab::Snow,
            status_message: String::new(),
            base_aspect: 370.0 / 280.0,
            profile_name_input: String::new(),
            profiles_cache: Vec::new(),
            save_preset_open: false,
            confirm_delete_profile: None,
            confirm_reset: false,
            window_rounded: false,
            frame_theme_applied: None,
            update_banner_dismissed: false,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct MonitorCapStatus {
    pub label: String,
    pub status: &'static str,
    pub rotation_deg: u32,
    pub size: (u32, u32),
}

#[derive(Debug, Clone, Default)]
pub struct SystemLoadInfo {
    pub gpu_name: String,
    pub gpu_kind: &'static str,
    pub backend: &'static str,
    pub ov_present_mode: String,
    pub cpu_percent: f32,
    pub logical_cpus: u32,
    pub ram_mb: f32,
    pub vram_app_mb: f32,
    pub vram_used_mb: Option<f32>,
    pub vram_budget_mb: Option<f32>,
    pub measured_ov_fps: f32,
    pub measured_pv_fps: f32,
    pub cpu_sim_ms: f32,
    pub cpu_cap_ms: f32,
    pub cpu_gpu_submit_ms: f32,
    pub cpu_total_frame_ms: f32,
    pub overlay_paused: bool,
    pub paused_by_fullscreen: bool,
    pub active_monitors: usize,
    pub total_overlay_pixels_mp: f32,
    pub primary_size: (u32, u32),
    pub glow_size: (u32, u32),
    pub desktop_tex_size: (u32, u32),
    pub desktop_cap_status: &'static str,
    pub monitor_caps: Vec<MonitorCapStatus>,
    pub active_snow_particles: u32,
    pub active_bulbs: u32,
    pub active_ledges: u32,
    pub active_drops: u32,
    pub blur_active: bool,
    pub preview_open: bool,
    pub preview_paused: bool,
    pub preview_particles: u32,
    pub hotkeys_active: usize,
}

pub struct UiLiveTelemetry<'a> {
    pub monitors: &'a [MonitorInfo],
    pub audio: AudioLevels,
    pub audio_status: &'a str,
    pub diurnal: DiurnalMood,
    pub weather: &'a WeatherSnapshot,
    pub weather_fetching: bool,
    pub hotkey_errors: &'a [Option<String>; 4],
    pub system_load: &'a SystemLoadInfo,
    pub idle_seconds: f32,
    pub idle_freeze_progress: f32,
    pub idle_freeze_test_active: bool,
    pub update: &'a UpdateSnapshot,
    pub compiling_shaders: Option<(usize, &'static str)>,
}

#[derive(Default)]
pub struct UiAction {
    pub settings_changed: bool,
    pub rebuild_garland: bool,
    pub toggle_frost_master: bool,
    pub pick_tree_png: bool,
    pub clear_tree_png: bool,
    pub reset_tree_pos: bool,
    pub toggle_edit_mode: bool,
    pub melt_snow: bool,
    pub frost_action: Option<FrostAction>,
    pub always_on_top_changed: bool,
    pub overlay_layer_changed: bool,
    pub zorder_refresh: bool,
    pub render_quality_changed: bool,
    pub desktop_blend_changed: bool,
    pub refresh_backdrop: bool,
    pub refresh_monitors: bool,
    pub monitors_changed: bool,
    pub audio_changed: bool,
    pub weather_changed: bool,
    pub refresh_weather: bool,
    pub hotkeys_changed: bool,
    pub save_profile_name: Option<String>,
    pub load_profile_name: Option<String>,
    pub delete_profile_name: Option<String>,
    pub export_profile: bool,
    pub import_profile: bool,
    pub reset_defaults: bool,
    pub hide_to_tray: bool,
    pub toggle_preview: bool,
    pub toggle_overlay_pause: bool,
    pub toggle_idle_freeze_test: bool,
    pub check_updates_now: bool,
    pub open_github_url: Option<String>,
    pub quit: bool,
    /// Custom window frame: start moving or resizing the settings window, or minimise it.
    pub drag_window: bool,
    pub resize_window: Option<ResizeEdge>,
    pub minimize_window: bool,
}

/// Edge or corner of the settings window grabbed for resizing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResizeEdge {
    North,
    South,
    East,
    West,
    NorthEast,
    NorthWest,
    SouthEast,
    SouthWest,
}

pub(crate) mod palette {
    //! Colours of the settings and preview windows for the current `UiTheme`.
    //! Supports four curated themes plus a fully user-customisable theme with automatic contrast.
    use egui::Color32;
    use std::sync::atomic::{AtomicU32, AtomicU8, Ordering};

    static THEME: AtomicU8 = AtomicU8::new(0);
    static CUSTOM_BG: AtomicU32 = AtomicU32::new(0x0017_1421);
    static CUSTOM_SURFACE: AtomicU32 = AtomicU32::new(0x0021_1F2E);
    static CUSTOM_ACCENT: AtomicU32 = AtomicU32::new(0x00A8_7AFA);

    fn pack_rgb_f32(rgb: [f32; 3]) -> u32 {
        let r = (rgb[0].clamp(0.0, 1.0) * 255.0).round() as u32;
        let g = (rgb[1].clamp(0.0, 1.0) * 255.0).round() as u32;
        let b = (rgb[2].clamp(0.0, 1.0) * 255.0).round() as u32;
        (r << 16) | (g << 8) | b
    }

    fn unpack_rgb(packed: u32) -> [u8; 3] {
        [
            ((packed >> 16) & 0xFF) as u8,
            ((packed >> 8) & 0xFF) as u8,
            (packed & 0xFF) as u8,
        ]
    }

    fn luma_u8(c: [u8; 3]) -> f32 {
        (0.2126 * c[0] as f32 + 0.7152 * c[1] as f32 + 0.0722 * c[2] as f32) / 255.0
    }

    fn mix_rgb(a: [u8; 3], b: [u8; 3], t: f32) -> [u8; 3] {
        let t = t.clamp(0.0, 1.0);
        [
            (a[0] as f32 + (b[0] as f32 - a[0] as f32) * t).round().clamp(0.0, 255.0) as u8,
            (a[1] as f32 + (b[1] as f32 - a[1] as f32) * t).round().clamp(0.0, 255.0) as u8,
            (a[2] as f32 + (b[2] as f32 - a[2] as f32) * t).round().clamp(0.0, 255.0) as u8,
        ]
    }

    fn shift_rgb(c: [u8; 3], delta: f32) -> [u8; 3] {
        if delta >= 0.0 {
            mix_rgb(c, [255, 255, 255], delta)
        } else {
            mix_rgb(c, [0, 0, 0], -delta)
        }
    }

    pub fn derive_custom_surface(bg: [f32; 3]) -> [f32; 3] {
        let luma = 0.2126 * bg[0] + 0.7152 * bg[1] + 0.0722 * bg[2];
        if luma > 0.52 {
            if luma > 0.92 {
                [
                    (bg[0] * 0.95).clamp(0.0, 1.0),
                    (bg[1] * 0.95).clamp(0.0, 1.0),
                    (bg[2] * 0.96).clamp(0.0, 1.0),
                ]
            } else {
                [
                    (bg[0] + (1.0 - bg[0]) * 0.58).clamp(0.0, 1.0),
                    (bg[1] + (1.0 - bg[1]) * 0.58).clamp(0.0, 1.0),
                    (bg[2] + (1.0 - bg[2]) * 0.58).clamp(0.0, 1.0),
                ]
            }
        } else {
            [
                (bg[0] + 0.042 + (1.0 - bg[0]) * 0.025).clamp(0.0, 1.0),
                (bg[1] + 0.042 + (1.0 - bg[1]) * 0.025).clamp(0.0, 1.0),
                (bg[2] + 0.046 + (1.0 - bg[2]) * 0.025).clamp(0.0, 1.0),
            ]
        }
    }

    pub fn set_from_settings(settings: &crate::settings::Settings) {
        THEME.store(settings.ui_theme as u8, Ordering::Relaxed);
        CUSTOM_BG.store(pack_rgb_f32(settings.ui_custom_bg), Ordering::Relaxed);
        let surf = if settings.ui_custom_surface_auto {
            derive_custom_surface(settings.ui_custom_bg)
        } else {
            settings.ui_custom_surface
        };
        CUSTOM_SURFACE.store(pack_rgb_f32(surf), Ordering::Relaxed);
        CUSTOM_ACCENT.store(pack_rgb_f32(settings.ui_custom_accent), Ordering::Relaxed);
    }

    pub fn theme_signature(settings: &crate::settings::Settings) -> u64 {
        let t = settings.ui_theme as u64;
        if settings.ui_theme != crate::settings::UiTheme::Custom {
            return t;
        }
        let bg = pack_rgb_f32(settings.ui_custom_bg) as u64;
        let surf = pack_rgb_f32(if settings.ui_custom_surface_auto {
            derive_custom_surface(settings.ui_custom_bg)
        } else {
            settings.ui_custom_surface
        }) as u64;
        let acc = pack_rgb_f32(settings.ui_custom_accent) as u64;
        (t << 60) ^ (bg << 36) ^ (surf << 18) ^ acc
    }

    fn custom_bg() -> [u8; 3] { unpack_rgb(CUSTOM_BG.load(Ordering::Relaxed)) }
    fn custom_surf() -> [u8; 3] { unpack_rgb(CUSTOM_SURFACE.load(Ordering::Relaxed)) }
    fn custom_acc() -> [u8; 3] { unpack_rgb(CUSTOM_ACCENT.load(Ordering::Relaxed)) }

    pub fn is_light() -> bool {
        match THEME.load(Ordering::Relaxed) {
            2 => true,
            4 => luma_u8(custom_bg()) > 0.52,
            _ => false,
        }
    }

    fn pick(
        warm: [u8; 3],
        frost: [u8; 3],
        morning: [u8; 3],
        crimson: [u8; 3],
        custom: impl FnOnce([u8; 3], [u8; 3], [u8; 3], bool) -> [u8; 3],
    ) -> Color32 {
        let c = match THEME.load(Ordering::Relaxed) {
            1 => frost,
            2 => morning,
            3 => crimson,
            4 => {
                let bg = custom_bg();
                custom(bg, custom_surf(), custom_acc(), luma_u8(bg) > 0.52)
            }
            _ => warm,
        };
        Color32::from_rgb(c[0], c[1], c[2])
    }

    pub fn bg_window() -> Color32 {
        pick([23, 19, 16], [12, 13, 16], [242, 244, 247], [24, 15, 17], |bg, _, _, _| bg)
    }
    pub fn bg_surface() -> Color32 {
        pick([32, 27, 23], [20, 21, 25], [255, 255, 255], [34, 21, 24], |_, surf, _, _| surf)
    }
    pub fn bg_well() -> Color32 {
        pick([18, 15, 13], [9, 10, 12], [233, 237, 242], [19, 12, 14], |bg, _, _, light| {
            shift_rgb(bg, if light { -0.045 } else { -0.24 })
        })
    }
    pub fn bg_elevated() -> Color32 {
        pick([52, 43, 36], [36, 38, 43], [255, 255, 255], [56, 33, 38], |_, surf, _, light| {
            shift_rgb(surf, if light { 0.35 } else { 0.085 })
        })
    }
    pub fn bg_control() -> Color32 {
        pick([45, 38, 32], [30, 32, 37], [229, 233, 239], [48, 28, 33], |bg, surf, _, light| {
            if light { shift_rgb(bg, -0.065) } else { shift_rgb(surf, 0.055) }
        })
    }
    pub fn bg_control_hover() -> Color32 {
        pick([58, 49, 41], [41, 44, 50], [218, 224, 232], [62, 36, 42], |bg, surf, _, light| {
            if light { shift_rgb(bg, -0.115) } else { shift_rgb(surf, 0.11) }
        })
    }

    pub fn border_subtle() -> Color32 {
        pick([44, 37, 31], [31, 33, 38], [223, 228, 235], [49, 30, 35], |bg, surf, _, light| {
            if light { shift_rgb(bg, -0.095) } else { shift_rgb(surf, 0.065) }
        })
    }
    pub fn border_control() -> Color32 {
        pick([70, 58, 48], [52, 56, 64], [200, 208, 219], [78, 46, 53], |bg, surf, acc, light| {
            if light {
                mix_rgb(shift_rgb(bg, -0.18), acc, 0.12)
            } else {
                mix_rgb(shift_rgb(surf, 0.15), acc, 0.18)
            }
        })
    }
    pub fn card_border() -> Color32 {
        pick([40, 34, 29], [26, 28, 32], [224, 229, 236], [44, 26, 31], |bg, surf, _, light| {
            if light { shift_rgb(bg, -0.085) } else { shift_rgb(surf, 0.045) }
        })
    }
    pub fn nest_line() -> Color32 {
        pick([76, 62, 49], [58, 63, 72], [205, 213, 224], [84, 48, 56], |bg, surf, acc, light| {
            if light {
                mix_rgb(shift_rgb(bg, -0.16), acc, 0.15)
            } else {
                mix_rgb(shift_rgb(surf, 0.16), acc, 0.22)
            }
        })
    }

    pub fn accent() -> Color32 {
        pick([238, 166, 78], [160, 214, 250], [30, 134, 98], [228, 70, 82], |_, _, acc, _| acc)
    }
    pub fn accent_fill() -> Color32 {
        pick([196, 126, 48], [70, 118, 152], [34, 140, 102], [192, 48, 60], |_, _, acc, light| {
            shift_rgb(acc, if light { -0.10 } else { -0.18 })
        })
    }
    pub fn accent_text() -> Color32 {
        pick([246, 196, 128], [178, 222, 250], [20, 112, 80], [248, 138, 144], |_, _, acc, light| {
            if light { shift_rgb(acc, -0.25) } else { shift_rgb(acc, 0.22) }
        })
    }
    /// Text and glyphs drawn on an `accent_fill` background.
    pub fn on_accent() -> Color32 {
        pick([34, 22, 10], [248, 250, 252], [255, 255, 255], [255, 248, 248], |_, _, acc, light| {
            let fill = shift_rgb(acc, if light { -0.10 } else { -0.18 });
            if luma_u8(fill) > 0.56 { [20, 22, 26] } else { [252, 252, 254] }
        })
    }
    pub fn chip_on() -> Color32 {
        pick([58, 42, 26], [30, 44, 58], [224, 242, 234], [64, 26, 32], |_, surf, acc, light| {
            if light { mix_rgb([255, 255, 255], acc, 0.18) } else { mix_rgb(surf, acc, 0.22) }
        })
    }
    pub fn chip_on_hover() -> Color32 {
        pick([70, 51, 31], [38, 55, 72], [210, 235, 224], [80, 33, 40], |_, surf, acc, light| {
            if light { mix_rgb([255, 255, 255], acc, 0.28) } else { mix_rgb(surf, acc, 0.32) }
        })
    }

    pub fn text_primary() -> Color32 {
        pick([246, 237, 224], [237, 240, 245], [24, 30, 38], [248, 238, 236], |_, _, _, light| {
            if light { [22, 26, 34] } else { [244, 244, 248] }
        })
    }
    pub fn text_secondary() -> Color32 {
        pick([216, 202, 184], [196, 203, 212], [58, 66, 78], [216, 194, 192], |_, _, _, light| {
            if light { [56, 62, 74] } else { [206, 208, 216] }
        })
    }
    pub fn text_muted() -> Color32 {
        pick([164, 148, 128], [134, 142, 153], [102, 111, 125], [164, 136, 136], |_, _, _, light| {
            if light { [98, 106, 120] } else { [148, 152, 164] }
        })
    }
    pub fn text_dim() -> Color32 {
        pick([116, 102, 88], [88, 94, 104], [152, 160, 172], [116, 92, 94], |_, _, _, light| {
            if light { [146, 154, 166] } else { [102, 106, 118] }
        })
    }
    /// Hovered or selected text: the strongest contrast to the background.
    pub fn text_strong() -> Color32 {
        pick([255, 250, 242], [255, 255, 255], [8, 12, 18], [255, 250, 250], |_, _, _, light| {
            if light { [8, 12, 18] } else { [255, 255, 255] }
        })
    }

    pub fn knob_off() -> Color32 {
        pick([214, 202, 188], [196, 203, 212], [255, 255, 255], [218, 198, 198], |_, _, _, light| {
            if light { [255, 255, 255] } else { [208, 210, 218] }
        })
    }
    pub fn knob_on() -> Color32 {
        pick([255, 250, 242], [255, 255, 255], [255, 255, 255], [255, 248, 248], |_, _, _, _| {
            [255, 255, 255]
        })
    }
    /// Ring around slider and switch knobs, so a white knob stays visible on a light track.
    pub fn knob_ring() -> Color32 {
        pick([23, 19, 16], [12, 13, 16], [168, 178, 192], [24, 15, 17], |bg, _, _, light| {
            if light { [164, 172, 186] } else { bg }
        })
    }

    pub fn ok() -> Color32 {
        pick([150, 212, 140], [122, 216, 166], [28, 140, 88], [124, 206, 146], |_, _, _, light| {
            if light { [26, 138, 86] } else { [126, 214, 158] }
        })
    }
    pub fn warn() -> Color32 {
        pick([242, 132, 96], [238, 188, 96], [184, 108, 16], [244, 196, 102], |_, _, _, light| {
            if light { [184, 108, 16] } else { [242, 192, 96] }
        })
    }
    pub fn danger_text() -> Color32 {
        pick([250, 160, 150], [245, 165, 168], [184, 36, 52], [255, 172, 140], |_, _, _, light| {
            if light { [184, 36, 52] } else { [248, 162, 164] }
        })
    }
    pub fn danger_bg() -> Color32 {
        pick([92, 34, 30], [92, 34, 40], [252, 228, 231], [96, 36, 26], |_, _, _, light| {
            if light { [252, 228, 231] } else { [92, 34, 38] }
        })
    }
    pub fn danger_border() -> Color32 {
        pick([160, 66, 58], [160, 66, 74], [226, 150, 160], [176, 78, 56], |_, _, _, light| {
            if light { [226, 150, 160] } else { [162, 66, 72] }
        })
    }
}

/// Font family with Segoe UI Semibold for titles; egui's `.strong()` only changes colour.
pub(crate) const HEADING_FAMILY: &str = "winter_heading";

pub(crate) fn heading_family() -> egui::FontFamily {
    egui::FontFamily::Name(HEADING_FAMILY.into())
}

/// Loads the Windows fonts and applies the current theme. Call once per egui context.
pub fn apply_winter_theme(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();

    if let Some(bytes) = load_cyrillic_font_bytes() {
        fonts.font_data.insert(
            "win_cyrillic".to_owned(),
            Arc::new(egui::FontData::from_owned(bytes)),
        );
        if let Some(list) = fonts.families.get_mut(&egui::FontFamily::Proportional) {
            list.insert(0, "win_cyrillic".to_owned());
        }
        if let Some(list) = fonts.families.get_mut(&egui::FontFamily::Monospace) {
            list.push("win_cyrillic".to_owned());
        }
    }

    let symbol_font_path = r"C:\Windows\Fonts\seguisym.ttf";
    if Path::new(symbol_font_path).exists() {
        if let Ok(sym_bytes) = std::fs::read(symbol_font_path) {
            fonts.font_data.insert(
                "win_symbols".to_owned(),
                Arc::new(egui::FontData::from_owned(sym_bytes)),
            );
            if let Some(list) = fonts.families.get_mut(&egui::FontFamily::Proportional) {
                list.push("win_symbols".to_owned());
            }
        }
    }

    // The heading family must always exist (egui panics on an unknown family): it falls
    // back to the regular fonts when Segoe UI Semibold is missing.
    let mut heading = fonts
        .families
        .get(&egui::FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    if let Ok(bytes) = std::fs::read(r"C:\Windows\Fonts\seguisb.ttf") {
        fonts.font_data.insert(
            "win_semibold".to_owned(),
            Arc::new(egui::FontData::from_owned(bytes)),
        );
        heading.insert(0, "win_semibold".to_owned());
    }
    fonts.families.insert(heading_family(), heading);

    ctx.set_fonts(fonts);
    apply_theme_visuals(ctx);
}

/// Switches the palette to `settings` and restyles `ctx` whenever the theme or custom colours change.
pub fn sync_theme(ctx: &egui::Context, settings: &crate::settings::Settings) {
    palette::set_from_settings(settings);
    let sig = palette::theme_signature(settings);
    let key = egui::Id::unique("winter_applied_theme_sig");
    if ctx.data(|d| d.get_temp::<u64>(key)) != Some(sig) {
        apply_theme_visuals(ctx);
        ctx.data_mut(|d| d.insert_temp(key, sig));
        ctx.request_repaint();
    }
}

fn apply_theme_visuals(ctx: &egui::Context) {
    let mut style = (*ctx.global_style()).clone();
    style.spacing.item_spacing = egui::vec2(8.0, 6.0);
    style.spacing.button_padding = egui::vec2(10.0, 5.0);
    style.spacing.slider_width = 180.0;
    style.spacing.interact_size = egui::vec2(36.0, 22.0);
    // Selectable text would grab drags on the title bar meant to move the frameless window.
    style.interaction.selectable_labels = false;

    let mut v = if palette::is_light() {
        egui::Visuals::light()
    } else {
        egui::Visuals::dark()
    };
    v.window_fill = palette::bg_surface();
    v.panel_fill = palette::bg_window();
    v.faint_bg_color = palette::bg_surface();
    v.extreme_bg_color = palette::bg_well();
    v.window_stroke = egui::Stroke::new(1.0, palette::border_control());

    v.widgets.noninteractive.bg_fill = palette::bg_surface();
    v.widgets.noninteractive.weak_bg_fill = palette::bg_surface();
    v.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0, palette::border_subtle());
    v.widgets.noninteractive.corner_radius = egui::CornerRadius::same(7);
    v.widgets.noninteractive.fg_stroke = egui::Stroke::new(1.0, palette::text_secondary());

    v.widgets.inactive.bg_fill = palette::bg_control();
    v.widgets.inactive.weak_bg_fill = palette::bg_control();
    v.widgets.inactive.bg_stroke = egui::Stroke::new(1.0, palette::border_control());
    v.widgets.inactive.corner_radius = egui::CornerRadius::same(6);
    v.widgets.inactive.fg_stroke = egui::Stroke::new(1.0, palette::text_primary());

    v.widgets.hovered.bg_fill = palette::bg_control_hover();
    v.widgets.hovered.weak_bg_fill = palette::bg_control_hover();
    v.widgets.hovered.bg_stroke = egui::Stroke::new(1.0, palette::accent().gamma_multiply(0.55));
    v.widgets.hovered.corner_radius = egui::CornerRadius::same(6);
    v.widgets.hovered.fg_stroke = egui::Stroke::new(1.0, palette::text_strong());

    v.widgets.active.bg_fill = palette::accent_fill();
    v.widgets.active.weak_bg_fill = palette::accent_fill();
    v.widgets.active.bg_stroke = egui::Stroke::new(1.0, palette::accent());
    v.widgets.active.corner_radius = egui::CornerRadius::same(6);
    v.widgets.active.fg_stroke = egui::Stroke::new(1.0, palette::on_accent());

    v.widgets.open.bg_fill = palette::bg_control_hover();
    v.widgets.open.weak_bg_fill = palette::bg_control_hover();
    v.widgets.open.bg_stroke = egui::Stroke::new(1.0, palette::accent().gamma_multiply(0.55));
    v.widgets.open.fg_stroke = egui::Stroke::new(1.0, palette::text_strong());

    v.selection.bg_fill = palette::accent_fill().gamma_multiply(0.85);
    v.selection.stroke = egui::Stroke::new(1.0, palette::accent_text());
    v.hyperlink_color = palette::accent_text();
    v.popup_shadow = egui::epaint::Shadow {
        offset: [0, 6],
        blur: 16,
        spread: 0,
        color: egui::Color32::from_black_alpha(if palette::is_light() { 40 } else { 120 }),
    };

    style.visuals = v;
    ctx.set_global_style(style);
}

fn section_card(ui: &mut egui::Ui, title: &str, body: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new()
        .fill(palette::bg_surface())
        .stroke(egui::Stroke::new(1.0, palette::card_border()))
        .corner_radius(egui::CornerRadius::same(10))
        .inner_margin(egui::Margin::symmetric(14, 11))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                egui::RichText::new(title)
                    .size(13.5)
                    .family(heading_family())
                    .color(palette::text_primary()),
            );
            ui.add_space(5.0);
            body(ui);
        });
}

fn nested_group(ui: &mut egui::Ui, body: impl FnOnce(&mut egui::Ui)) {
    ui.add_space(2.0);
    let inner_res = ui.horizontal(|ui| {
        ui.add_space(4.0);
        let top = ui.cursor().top();
        let line_x = ui.cursor().left();
        ui.add_space(10.0);
        ui.vertical(|ui| {
            ui.set_width(ui.available_width());
            body(ui);
        });
        let bottom = ui.min_rect().bottom();
        (line_x, top, bottom)
    });
    let (line_x, top, bottom) = inner_res.inner;
    if bottom > top + 2.0 {
        ui.painter().line_segment(
            [egui::pos2(line_x, top + 2.0), egui::pos2(line_x, bottom - 2.0)],
            egui::Stroke::new(2.0, palette::nest_line()),
        );
    }
    ui.add_space(2.0);
}

fn subtle_hint(ui: &mut egui::Ui, text: &str) {
    ui.label(
        egui::RichText::new(text)
            .size(11.0)
            .color(palette::text_muted()),
    );
}

fn subtle_divider(ui: &mut egui::Ui) {
    ui.add_space(4.0);
    let rect = ui.available_rect_before_wrap();
    let y = rect.top();
    ui.painter().line_segment(
        [egui::pos2(rect.left(), y), egui::pos2(rect.right(), y)],
        egui::Stroke::new(1.0, palette::border_subtle()),
    );
    ui.add_space(6.0);
}

/// Set in egui temp data by the UI dump (`--verify-ui-expand-all`) and the UI test to open
/// every collapsible block.
pub(crate) const UI_EXPAND_ALL_ID: &str = "winter_ui_expand_all";

fn expand_all(ui: &egui::Ui) -> bool {
    ui.ctx()
        .data(|d| d.get_temp::<bool>(egui::Id::unique(UI_EXPAND_ALL_ID)))
        .unwrap_or(false)
}

/// Clickable row with a triangle that opens and closes the content under it. The open state
/// lives in egui memory for the session; closed by default.
fn disclosure_row(ui: &mut egui::Ui, id: egui::Id, title: &str, strong: bool) -> bool {
    let mut open = ui.ctx().data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
    let width = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(width, 22.0), egui::Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    if resp.clicked() {
        open = !open;
        ui.ctx().data_mut(|d| d.insert_temp(id, open));
    }
    let shown = open || expand_all(ui);
    if ui.is_rect_visible(rect) {
        let color = match (strong, resp.hovered()) {
            (_, true) => palette::text_strong(),
            (true, false) => palette::text_primary(),
            (false, false) => palette::accent_text(),
        };
        let (font, tri_x) = if strong {
            (egui::FontId::new(13.5, heading_family()), rect.right() - 8.0)
        } else {
            (egui::FontId::proportional(11.5), rect.left() + 6.0)
        };
        let c = egui::pos2(tri_x, rect.center().y);
        let tri = if shown {
            vec![c + egui::vec2(-4.0, -2.0), c + egui::vec2(4.0, -2.0), c + egui::vec2(0.0, 3.0)]
        } else {
            vec![c + egui::vec2(-2.0, -4.0), c + egui::vec2(-2.0, 4.0), c + egui::vec2(3.0, 0.0)]
        };
        ui.painter()
            .add(egui::Shape::convex_polygon(tri, color, egui::Stroke::NONE));
        let text_x = if strong { rect.left() } else { rect.left() + 16.0 };
        ui.painter().text(
            egui::pos2(text_x, rect.center().y),
            egui::Align2::LEFT_CENTER,
            title,
            font,
            color,
        );
    }
    shown
}

/// Rarely needed controls of a card, behind a "▸ title" row so the card shows essentials first.
fn advanced_block(ui: &mut egui::Ui, id: &str, title: &str, body: impl FnOnce(&mut egui::Ui)) {
    ui.add_space(2.0);
    if disclosure_row(ui, egui::Id::unique(("advanced_block", id)), title, false) {
        nested_group(ui, body);
    }
}

/// A card whose body opens on a click on its title; `summary` stays visible while closed.
fn collapsible_card(
    ui: &mut egui::Ui,
    id: &str,
    title: &str,
    summary: &str,
    body: impl FnOnce(&mut egui::Ui),
) {
    egui::Frame::new()
        .fill(palette::bg_surface())
        .stroke(egui::Stroke::new(1.0, palette::card_border()))
        .corner_radius(egui::CornerRadius::same(10))
        .inner_margin(egui::Margin::symmetric(14, 11))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let shown = disclosure_row(ui, egui::Id::unique(("collapsible_card", id)), title, true);
            subtle_hint(ui, summary);
            if shown {
                ui.add_space(4.0);
                body(ui);
            }
        });
}

/// One-line coloured notice with action buttons on the right.
fn notice_banner(
    ui: &mut egui::Ui,
    accent: egui::Color32,
    text: &str,
    actions: impl FnOnce(&mut egui::Ui),
) {
    egui::Frame::new()
        .fill(accent.gamma_multiply(0.12))
        .stroke(egui::Stroke::new(1.0, accent.gamma_multiply(0.75)))
        .corner_radius(egui::CornerRadius::same(7))
        .inner_margin(egui::Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(text).size(11.5).color(accent));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), actions);
            });
        });
}

fn danger_button(text: &str) -> egui::Button<'_> {
    egui::Button::new(
        egui::RichText::new(text)
            .size(11.5)
            .color(palette::danger_text()),
    )
    .fill(palette::danger_bg())
    .stroke(egui::Stroke::new(1.0, palette::danger_border()))
    .corner_radius(egui::CornerRadius::same(6))
    .min_size(egui::vec2(0.0, 26.0))
}

#[derive(Clone, Copy)]
enum WindowGlyph {
    Minimize,
    Close,
}

/// Minimise / close buttons of the frameless settings window, drawn as lines.
fn window_button(ui: &mut egui::Ui, glyph: WindowGlyph) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(30.0, 26.0), egui::Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    if ui.is_rect_visible(rect) {
        let (fill, fg) = match (glyph, resp.hovered()) {
            (WindowGlyph::Close, true) => (palette::danger_bg(), palette::danger_text()),
            (_, true) => (palette::bg_control_hover(), palette::text_strong()),
            _ => (egui::Color32::TRANSPARENT, palette::text_muted()),
        };
        ui.painter().rect_filled(rect, 6.0, fill);
        let c = rect.center();
        let stroke = egui::Stroke::new(1.4, fg);
        match glyph {
            WindowGlyph::Minimize => {
                ui.painter()
                    .line_segment([c + egui::vec2(-5.0, 0.5), c + egui::vec2(5.0, 0.5)], stroke);
            }
            WindowGlyph::Close => {
                let d = 4.5;
                ui.painter()
                    .line_segment([c + egui::vec2(-d, -d), c + egui::vec2(d, d)], stroke);
                ui.painter()
                    .line_segment([c + egui::vec2(-d, d), c + egui::vec2(d, -d)], stroke);
            }
        }
    }
    resp
}

/// Small round button that cycles the four looks.
fn theme_button(ui: &mut egui::Ui, theme: &mut crate::settings::UiTheme) -> bool {
    use crate::settings::UiTheme;
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(30.0, 26.0), egui::Sense::click());
    let name = match theme {
        UiTheme::WarmEvening => "Тёплый вечер",
        UiTheme::FrostNight => "Морозная ночь",
        UiTheme::WinterMorning => "Зимнее утро",
        UiTheme::FestiveCrimson => "Новогодний красный",
        UiTheme::Custom => "Свои цвета",
    };
    let resp = resp
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(format!("Оформление: {name} — нажмите, чтобы сменить"));
    if ui.is_rect_visible(rect) {
        if resp.hovered() {
            ui.painter().rect_filled(rect, 6.0, palette::bg_control_hover());
        }
        // Half-filled circle: the usual "appearance" sign.
        let c = rect.center();
        let r = 6.5;
        let col = if resp.hovered() { palette::text_strong() } else { palette::text_muted() };
        ui.painter().circle_stroke(c, r, egui::Stroke::new(1.4, col));
        let half: Vec<egui::Pos2> = (0..=16)
            .map(|i| {
                let a = -std::f32::consts::FRAC_PI_2 + std::f32::consts::PI * i as f32 / 16.0;
                c + egui::vec2(a.cos(), a.sin()) * r
            })
            .collect();
        ui.painter()
            .add(egui::Shape::convex_polygon(half, col, egui::Stroke::NONE));
    }
    if resp.clicked() {
        *theme = match theme {
            UiTheme::WarmEvening => UiTheme::FrostNight,
            UiTheme::FrostNight => UiTheme::FestiveCrimson,
            UiTheme::FestiveCrimson => UiTheme::WinterMorning,
            UiTheme::WinterMorning => UiTheme::Custom,
            UiTheme::Custom => UiTheme::WarmEvening,
        };
        true
    } else {
        false
    }
}

/// The app mark: a six-armed snowflake in the accent colour.
fn paint_logo(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(24.0, 24.0), egui::Sense::hover());
    let c = rect.center();
    let stroke = egui::Stroke::new(1.6, palette::accent());
    let rot = |v: egui::Vec2, a: f32| egui::vec2(v.x * a.cos() - v.y * a.sin(), v.x * a.sin() + v.y * a.cos());
    for k in 0..6 {
        let arm = rot(egui::vec2(0.0, -9.0), k as f32 * std::f32::consts::FRAC_PI_3);
        ui.painter().line_segment([c, c + arm], stroke);
        let fork = c + arm * 0.62;
        let twig = arm * 0.32;
        ui.painter().line_segment([fork, fork + rot(twig, 0.75)], stroke);
        ui.painter().line_segment([fork, fork + rot(twig, -0.75)], stroke);
    }
}

/// Lets the frameless window be resized from a thin band along its edges.
fn handle_resize_edges(ctx: &egui::Context, action: &mut UiAction) {
    const BAND: f32 = 6.0;
    let rect = ctx.content_rect();
    let (pos, pressed) = ctx.input(|i| (i.pointer.hover_pos(), i.pointer.primary_pressed()));
    let Some(p) = pos else {
        return;
    };
    let left = p.x - rect.left() <= BAND;
    let right = rect.right() - p.x <= BAND;
    let top = p.y - rect.top() <= BAND;
    let bottom = rect.bottom() - p.y <= BAND;
    let edge = match (left, right, top, bottom) {
        (true, _, true, _) => ResizeEdge::NorthWest,
        (_, true, true, _) => ResizeEdge::NorthEast,
        (true, _, _, true) => ResizeEdge::SouthWest,
        (_, true, _, true) => ResizeEdge::SouthEast,
        (true, _, _, _) => ResizeEdge::West,
        (_, true, _, _) => ResizeEdge::East,
        (_, _, true, _) => ResizeEdge::North,
        (_, _, _, true) => ResizeEdge::South,
        _ => return,
    };
    ctx.set_cursor_icon(match edge {
        ResizeEdge::West | ResizeEdge::East => egui::CursorIcon::ResizeHorizontal,
        ResizeEdge::North | ResizeEdge::South => egui::CursorIcon::ResizeVertical,
        ResizeEdge::NorthWest | ResizeEdge::SouthEast => egui::CursorIcon::ResizeNwSe,
        ResizeEdge::NorthEast | ResizeEdge::SouthWest => egui::CursorIcon::ResizeNeSw,
    });
    if pressed {
        action.resize_window = Some(edge);
    }
}

/// Status line under the app name: running, paused, or paused by a fullscreen app.
fn header_status(
    settings: &Settings,
    live: &UiLiveTelemetry<'_>,
    overlay_paused: bool,
) -> (String, egui::Color32) {
    let load = live.system_load;
    if load.paused_by_fullscreen {
        return (format!("{APP_SUBTITLE} · Автопауза"), palette::warn());
    }
    if overlay_paused {
        return (format!("{APP_SUBTITLE} · На паузе"), palette::warn());
    }
    let fps = if load.measured_ov_fps > 1.0 {
        load.measured_ov_fps.round() as u32
    } else {
        settings.target_fps
    };
    let screens = if live.monitors.len() > 1 && settings.monitor_mode == MonitorMode::All {
        format!(" · экр: {}", live.monitors.len())
    } else {
        String::new()
    };
    (format!("{APP_SUBTITLE} · {fps} FPS{screens}"), palette::text_muted())
}

pub(crate) fn compact_pill_button(ui: &mut egui::Ui, label: &str, active: bool) -> egui::Response {
    let text_col = if active {
        palette::on_accent()
    } else {
        palette::text_secondary()
    };
    let fill = if active {
        palette::accent_fill()
    } else {
        palette::bg_control()
    };
    let stroke = if active {
        egui::Stroke::new(1.0, palette::accent())
    } else {
        egui::Stroke::new(1.0, palette::border_control())
    };
    ui.add(
        egui::Button::new(egui::RichText::new(label).size(11.5).color(text_col))
            .fill(fill)
            .stroke(stroke)
            .corner_radius(egui::CornerRadius::same(6))
            .min_size(egui::vec2(0.0, 26.0)),
    )
}

fn toggle_switch(ui: &mut egui::Ui, on: &mut bool) -> egui::Response {
    let size = egui::vec2(36.0, 20.0);
    let (rect, mut resp) = ui.allocate_exact_size(size, egui::Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    if ui.is_rect_visible(rect) {
        let how_on = ui.ctx().animate_bool_responsive(resp.id, *on);
        let hovered = resp.hovered();
        let bg_off = if hovered {
            palette::bg_control_hover()
        } else {
            palette::bg_control()
        };
        let bg_on = if hovered {
            palette::accent()
        } else {
            palette::accent_fill()
        };
        let bg = bg_off.lerp_to_gamma(bg_on, how_on);
        let border = if *on {
            palette::accent()
        } else if hovered {
            palette::text_dim()
        } else {
            palette::border_control()
        };

        let radius = rect.height() * 0.5;
        ui.painter().rect(
            rect,
            radius,
            bg,
            egui::Stroke::new(1.0, border),
            egui::StrokeKind::Inside,
        );

        let travel = rect.width() - rect.height();
        let cx = rect.left() + radius + how_on * travel;
        let cy = rect.center().y;
        let knob_col = palette::knob_off().lerp_to_gamma(palette::knob_on(), how_on);
        ui.painter().circle(
            egui::pos2(cx, cy),
            (radius - 3.0).max(4.0),
            knob_col,
            egui::Stroke::new(if palette::is_light() { 1.0 } else { 0.0 }, palette::knob_ring()),
        );
    }
    resp
}

fn ui_toggle_row(
    ui: &mut egui::Ui,
    label: &str,
    hint: Option<&str>,
    value: &mut bool,
) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.set_max_width((ui.available_width() - 48.0).max(120.0));
            let lbl_resp = ui.add(
                egui::Label::new(
                    egui::RichText::new(label)
                        .size(12.5)
                        .color(palette::text_primary()),
                )
                .sense(egui::Sense::click()),
            );
            if lbl_resp.clicked() {
                *value = !*value;
                changed = true;
            }
            if let Some(h) = hint {
                subtle_hint(ui, h);
            }
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if toggle_switch(ui, value).changed() {
                changed = true;
            }
        });
    });
    changed
}

fn paint_full_width_slider(
    ui: &mut egui::Ui,
    id_salt: &str,
    norm: &mut f32,
    center_zero: Option<f32>,
    default_norm: Option<f32>,
) -> (bool, bool) {
    let width = ui.available_width().max(60.0);
    let height = 18.0;
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::click_and_drag());

    let pad_x = 7.0;
    let track_left = rect.left() + pad_x;
    let track_right = (rect.right() - pad_x).max(track_left + 1.0);
    let track_w = track_right - track_left;

    let mut changed = false;
    if resp.double_clicked() {
        if let Some(def) = default_norm {
            let clamped = def.clamp(0.0, 1.0);
            if (*norm - clamped).abs() > 1e-5 {
                *norm = clamped;
                changed = true;
            }
        }
    } else if resp.dragged() || (resp.clicked() && !resp.double_clicked()) {
        if let Some(pos) = resp.interact_pointer_pos() {
            let new_t = ((pos.x - track_left) / track_w).clamp(0.0, 1.0);
            if (*norm - new_t).abs() > 1e-5 {
                *norm = new_t;
                changed = true;
            }
        }
    }

    let hovered = resp.hovered() || resp.dragged();
    if ui.is_rect_visible(rect) {
        let cy = rect.center().y;
        let track_h = 4.0;
        let track_rect = egui::Rect::from_min_max(
            egui::pos2(track_left, cy - track_h * 0.5),
            egui::pos2(track_right, cy + track_h * 0.5),
        );
        ui.painter()
            .rect_filled(track_rect, 2.0, palette::bg_control());

        let val_x = track_left + norm.clamp(0.0, 1.0) * track_w;
        let fill_color = if hovered {
            palette::accent()
        } else {
            palette::accent_fill()
        };

        if let Some(z) = center_zero {
            let zx = track_left + z.clamp(0.0, 1.0) * track_w;
            let (fl, fr) = if val_x >= zx { (zx, val_x) } else { (val_x, zx) };
            if fr - fl > 0.5 {
                ui.painter().rect_filled(
                    egui::Rect::from_min_max(
                        egui::pos2(fl, cy - track_h * 0.5),
                        egui::pos2(fr, cy + track_h * 0.5),
                    ),
                    2.0,
                    fill_color,
                );
            }
            ui.painter().line_segment(
                [egui::pos2(zx, cy - 4.0), egui::pos2(zx, cy + 4.0)],
                egui::Stroke::new(1.0, palette::text_dim()),
            );
        } else if val_x - track_left > 0.5 {
            ui.painter().rect_filled(
                egui::Rect::from_min_max(
                    egui::pos2(track_left, cy - track_h * 0.5),
                    egui::pos2(val_x, cy + track_h * 0.5),
                ),
                2.0,
                fill_color,
            );
        }

        let hover_t = ui
            .ctx()
            .animate_bool_responsive(ui.make_persistent_id(id_salt), hovered);
        let knob_r = 5.5 + hover_t * 1.4;
        let knob_pos = egui::pos2(val_x, cy);
        ui.painter().circle(
            knob_pos,
            knob_r,
            if hovered {
                palette::knob_on()
            } else {
                palette::knob_off()
            },
            egui::Stroke::new(1.5, palette::knob_ring()),
        );
    }

    (changed, hovered)
}

fn slider_header_row(ui: &mut egui::Ui, label: &str, value_text: &str, active: bool) {
    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new(label)
                .size(12.0)
                .color(palette::text_secondary()),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(
                egui::RichText::new(value_text)
                    .size(11.5)
                    .color(if active {
                        palette::accent_text()
                    } else {
                        palette::text_muted()
                    }),
            );
        });
    });
}

fn ui_percent_slider(
    ui: &mut egui::Ui,
    id: &str,
    label: &str,
    value: &mut f32,
    min: f32,
    max: f32,
    default_val: f32,
) -> bool {
    let span = (max - min).max(0.0001);
    let mut norm = ((*value - min) / span).clamp(0.0, 1.0);
    let pct = ((*value) * 100.0).round() as i32;
    let val_str = format!("{pct}%");

    let mut changed = false;
    let hovered_id = ui.make_persistent_id((id, "hov"));
    let was_hov = ui.data(|d| d.get_temp::<bool>(hovered_id)).unwrap_or(false);

    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        slider_header_row(ui, label, &val_str, was_hov);
        let def_norm = ((default_val - min) / span).clamp(0.0, 1.0);
        let zero_norm = if min < 0.0 && max > 0.0 {
            Some((-min / span).clamp(0.0, 1.0))
        } else {
            None
        };
        let (c, hov) = paint_full_width_slider(ui, id, &mut norm, zero_norm, Some(def_norm));
        ui.data_mut(|d| d.insert_temp(hovered_id, hov));
        if c {
            let quantized = ((min + norm * span) * 100.0).round() / 100.0;
            let clamped = quantized.clamp(min, max);
            if (*value - clamped).abs() > 1e-4 {
                *value = clamped;
                changed = true;
            }
        }
    });
    changed
}

fn ui_float_slider(
    ui: &mut egui::Ui,
    id: &str,
    label: &str,
    value: &mut f32,
    min: f32,
    max: f32,
    default_val: f32,
    step: f32,
    fmt: impl Fn(f32) -> String,
) -> bool {
    let span = (max - min).max(0.0001);
    let mut norm = ((*value - min) / span).clamp(0.0, 1.0);
    let val_str = fmt(*value);

    let mut changed = false;
    let hovered_id = ui.make_persistent_id((id, "hov"));
    let was_hov = ui.data(|d| d.get_temp::<bool>(hovered_id)).unwrap_or(false);

    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        slider_header_row(ui, label, &val_str, was_hov);
        let def_norm = ((default_val - min) / span).clamp(0.0, 1.0);
        let zero_norm = if min < 0.0 && max > 0.0 {
            Some((-min / span).clamp(0.0, 1.0))
        } else {
            None
        };
        let (c, hov) = paint_full_width_slider(ui, id, &mut norm, zero_norm, Some(def_norm));
        ui.data_mut(|d| d.insert_temp(hovered_id, hov));
        if c {
            let raw = min + norm * span;
            let q = if step > 0.0 {
                (raw / step).round() * step
            } else {
                raw
            };
            let clamped = q.clamp(min, max);
            if (*value - clamped).abs() > 1e-4 {
                *value = clamped;
                changed = true;
            }
        }
    });
    changed
}

fn ui_u32_slider(
    ui: &mut egui::Ui,
    id: &str,
    label: &str,
    value: &mut u32,
    min: u32,
    max: u32,
    default_val: u32,
    suffix: &str,
) -> bool {
    let span = (max.saturating_sub(min)).max(1) as f32;
    let mut norm = ((*value).saturating_sub(min) as f32 / span).clamp(0.0, 1.0);
    let val_str = format!("{} {suffix}", *value);

    let mut changed = false;
    let hovered_id = ui.make_persistent_id((id, "hov"));
    let was_hov = ui.data(|d| d.get_temp::<bool>(hovered_id)).unwrap_or(false);

    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        slider_header_row(ui, label, &val_str, was_hov);
        let def_norm = ((default_val.saturating_sub(min) as f32) / span).clamp(0.0, 1.0);
        let (c, hov) = paint_full_width_slider(ui, id, &mut norm, None, Some(def_norm));
        ui.data_mut(|d| d.insert_temp(hovered_id, hov));
        if c {
            let next = (min as f32 + norm * span).round().clamp(min as f32, max as f32) as u32;
            if *value != next {
                *value = next;
                changed = true;
            }
        }
    });
    changed
}

fn ui_wind_slider(ui: &mut egui::Ui, value: &mut f32, default_val: f32) -> bool {
    let min = -160.0f32;
    let max = 160.0f32;
    let span = max - min;
    let mut norm = ((*value - min) / span).clamp(0.0, 1.0);
    let rounded = value.round() as i32;
    let val_str = if rounded.abs() <= 1 {
        "Штиль".to_string()
    } else if rounded < 0 {
        format!("← {} px/с", -rounded)
    } else {
        format!("→ {rounded} px/с")
    };

    let mut changed = false;
    let hovered_id = ui.make_persistent_id("wind_hov");
    let was_hov = ui.data(|d| d.get_temp::<bool>(hovered_id)).unwrap_or(false);

    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        slider_header_row(ui, "Боковой ветер", &val_str, was_hov);
        let def_norm = ((default_val - min) / span).clamp(0.0, 1.0);
        let (c, hov) =
            paint_full_width_slider(ui, "wind_slider", &mut norm, Some(0.5), Some(def_norm));
        ui.data_mut(|d| d.insert_temp(hovered_id, hov));
        if c {
            let next = (min + norm * span).round().clamp(min, max);
            if (*value - next).abs() > 0.5 {
                *value = if next.abs() < 2.5 { 0.0 } else { next };
                changed = true;
            }
        }
    });
    changed
}

fn ui_z_wind_slider(ui: &mut egui::Ui, value: &mut f32, default_val: f32) -> bool {
    let min = -1.0f32;
    let max = 1.0f32;
    let span = max - min;
    let mut norm = ((*value - min) / span).clamp(0.0, 1.0);
    let pct = (*value * 100.0).round() as i32;
    let val_str = if pct.abs() <= 1 {
        "Выкл".to_string()
    } else if pct > 0 {
        format!("↗ На зрителя +{pct}%")
    } else {
        format!("↙ Вглубь {pct}%")
    };

    let mut changed = false;
    let hovered_id = ui.make_persistent_id("wind_z_hov");
    let was_hov = ui.data(|d| d.get_temp::<bool>(hovered_id)).unwrap_or(false);

    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        slider_header_row(ui, "Фронтальный ветер (глубина)", &val_str, was_hov);
        let def_norm = ((default_val - min) / span).clamp(0.0, 1.0);
        let (c, hov) =
            paint_full_width_slider(ui, "wind_z_slider", &mut norm, Some(0.5), Some(def_norm));
        ui.data_mut(|d| d.insert_temp(hovered_id, hov));
        if c {
            let raw = (min + norm * span).clamp(min, max);
            let snapped = if raw.abs() < 0.025 {
                0.0
            } else {
                (raw * 100.0).round() * 0.01
            };
            if (*value - snapped).abs() > 0.004 {
                *value = snapped;
                changed = true;
            }
        }
    });
    changed
}

fn ui_combo_row<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    id: &str,
    label: &str,
    current: &mut T,
    options: &[(T, &str)],
) -> bool {
    let mut changed = false;
    let current_name = options
        .iter()
        .find(|(val, _)| val == current)
        .map(|(_, name)| *name)
        .unwrap_or("—");
    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new(label)
                .size(12.0)
                .color(palette::text_secondary()),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            egui::ComboBox::from_id_salt(id)
                .width(196.0)
                .selected_text(current_name)
                .show_ui(ui, |ui| {
                    for &(val, text) in options {
                        if ui.selectable_value(current, val, text).changed() {
                            changed = true;
                        }
                    }
                });
        });
    });
    changed
}

fn ui_segmented_full<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    label: Option<&str>,
    current: &mut T,
    options: &[(T, &str)],
) -> bool {
    let mut changed = false;
    if let Some(lbl) = label {
        ui.label(
            egui::RichText::new(lbl)
                .size(12.0)
                .color(palette::text_secondary()),
        );
    }
    egui::Frame::new()
        .fill(palette::bg_well())
        .stroke(egui::Stroke::new(1.0, palette::border_subtle()))
        .corner_radius(egui::CornerRadius::same(7))
        .inner_margin(egui::Margin::same(3))
        .show(ui, |ui| {
            ui.columns(options.len().max(1), |cols| {
                for (i, &(val, text)) in options.iter().enumerate() {
                    let selected = *current == val;
                    let fill = if selected {
                        palette::bg_elevated()
                    } else {
                        egui::Color32::TRANSPARENT
                    };
                    let stroke = if selected {
                        egui::Stroke::new(1.0, palette::border_control())
                    } else {
                        egui::Stroke::NONE
                    };
                    let text_col = if selected {
                        palette::text_primary()
                    } else {
                        palette::text_muted()
                    };
                    cols[i].vertical_centered_justified(|ui| {
                        let btn = egui::Button::new(
                            egui::RichText::new(text).size(11.5).color(text_col),
                        )
                        .fill(fill)
                        .stroke(stroke)
                        .corner_radius(egui::CornerRadius::same(5))
                        .min_size(egui::vec2(0.0, 24.0));
                        if ui.add(btn).clicked() && !selected {
                            *current = val;
                            changed = true;
                        }
                    });
                }
            });
        });
    changed
}

fn draw_layer_chips(ui: &mut egui::Ui, settings: &mut Settings, action: &mut UiAction) {
    let frost_on = settings.frost_mode != FrostMode::Off;
    ui.columns(4, |cols| {
        let items: [(&str, bool, usize); 4] = [
            ("Снег", settings.snow_enabled, 0),
            ("Гирлянда", settings.garland_enabled, 1),
            ("Стекло", frost_on, 2),
            ("Ёлка", settings.tree_enabled, 3),
        ];
        for (i, (label, active, idx)) in items.into_iter().enumerate() {
            cols[i].vertical_centered_justified(|ui| {
                let desired_w = ui.available_width();
                let (rect, resp) =
                    ui.allocate_exact_size(egui::vec2(desired_w, 30.0), egui::Sense::click());
                let resp = resp
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text(if active {
                        "Включено — нажмите, чтобы выключить"
                    } else {
                        "Выключено — нажмите, чтобы включить"
                    });
                let hovered = resp.hovered();
                let fill = match (active, hovered) {
                    (true, true) => palette::chip_on_hover(),
                    (true, false) => palette::chip_on(),
                    (false, true) => palette::bg_surface(),
                    (false, false) => palette::bg_window(),
                };
                let stroke = if active {
                    egui::Stroke::new(1.0, palette::accent().gamma_multiply(0.6))
                } else {
                    egui::Stroke::new(1.0, palette::border_control())
                };
                ui.painter()
                    .rect(rect, 7.0, fill, stroke, egui::StrokeKind::Inside);

                // Filled glowing dot = on, hollow ring = off: readable without colour alone.
                let dot = egui::pos2(rect.left() + 12.0, rect.center().y);
                if active {
                    ui.painter().circle_filled(
                        dot,
                        6.0,
                        palette::accent().gamma_multiply(0.18),
                    );
                    ui.painter().circle_filled(dot, 3.6, palette::accent());
                } else {
                    ui.painter()
                        .circle_stroke(dot, 3.4, egui::Stroke::new(1.3, palette::text_dim()));
                }

                let text_col = if active {
                    palette::text_primary()
                } else {
                    palette::text_muted()
                };
                let family = if active {
                    heading_family()
                } else {
                    egui::FontFamily::Proportional
                };
                let galley = ui.painter().layout_no_wrap(
                    label.to_owned(),
                    egui::FontId::new(12.0, family),
                    text_col,
                );
                let text_x = dot.x + 9.0;
                let text_y = rect.center().y - galley.size().y * 0.5;
                ui.painter()
                    .galley(egui::pos2(text_x, text_y), galley, text_col);

                if resp.clicked() {
                    action.settings_changed = true;
                    match idx {
                        0 => settings.snow_enabled = !settings.snow_enabled,
                        1 => {
                            settings.garland_enabled = !settings.garland_enabled;
                            action.rebuild_garland = true;
                        }
                        2 => {
                            action.toggle_frost_master = true;
                        }
                        _ => settings.tree_enabled = !settings.tree_enabled,
                    }
                }
            });
        }
    });
}

fn draw_main_tabs(ui: &mut egui::Ui, active_tab: &mut UiTab) {
    let tabs = [
        (UiTab::Snow, "Снег"),
        (UiTab::Frost, "Стекло"),
        (UiTab::Garland, "Гирлянда"),
        (UiTab::Lighting, "Свет"),
        (UiTab::System, "Система"),
    ];

    egui::Frame::new()
        .fill(palette::bg_well())
        .stroke(egui::Stroke::new(1.0, palette::border_subtle()))
        .corner_radius(egui::CornerRadius::same(8))
        .inner_margin(egui::Margin::same(3))
        .show(ui, |ui| {
            ui.columns(tabs.len(), |cols| {
                for (i, (tab, title)) in tabs.into_iter().enumerate() {
                    let selected = *active_tab == tab;
                    let fill = if selected {
                        palette::bg_elevated()
                    } else {
                        egui::Color32::TRANSPARENT
                    };
                    let stroke = if selected {
                        egui::Stroke::new(1.0, palette::border_control())
                    } else {
                        egui::Stroke::NONE
                    };
                    let text_col = if selected {
                        palette::text_strong()
                    } else {
                        palette::text_muted()
                    };
                    let family = if selected {
                        heading_family()
                    } else {
                        egui::FontFamily::Proportional
                    };
                    cols[i].vertical_centered_justified(|ui| {
                        let btn = egui::Button::new(
                            egui::RichText::new(title)
                                .size(12.0)
                                .family(family)
                                .color(text_col),
                        )
                        .fill(fill)
                        .stroke(stroke)
                        .corner_radius(egui::CornerRadius::same(6))
                        .min_size(egui::vec2(0.0, 26.0));
                        if ui.add(btn).clicked() {
                            *active_tab = tab;
                        }
                    });
                }
            });
        });
}

pub fn draw_settings_ui(
    ui: &mut egui::Ui,
    settings: &mut Settings,
    state: &mut UiState,
    edit_mode: bool,
    preview_open: bool,
    overlay_paused: bool,
    live: &UiLiveTelemetry<'_>,
) -> UiAction {
    let mut action = UiAction::default();
    sync_theme(ui.ctx(), settings);

    // Windows 10 cannot round the frameless window, so the window draws its own edge there.
    let edge = if state.window_rounded {
        egui::Stroke::NONE
    } else {
        egui::Stroke::new(1.0, palette::border_control())
    };
    egui::CentralPanel::default()
        .frame(
            egui::Frame::new()
                .fill(palette::bg_window())
                .stroke(edge)
                .inner_margin(egui::Margin::symmetric(14, 10)),
        )
        .show(ui, |ui| {
            // 1. Title bar of the frameless window: drag it to move the window. Name and live
            // status on the left; theme, pause, preview and the window buttons on the right.
            let (bar_rect, _) = ui.allocate_exact_size(
                egui::vec2(ui.available_width(), 40.0),
                egui::Sense::hover(),
            );
            let bar = ui.interact(
                bar_rect,
                egui::Id::unique("settings_title_bar"),
                egui::Sense::click_and_drag(),
            );
            if bar.drag_started_by(egui::PointerButton::Primary) {
                action.drag_window = true;
            }
            ui.scope_builder(
                egui::UiBuilder::new()
                    .max_rect(bar_rect)
                    .layout(egui::Layout::left_to_right(egui::Align::Center)),
                |ui| {
                    paint_logo(ui);
                    ui.add_space(2.0);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        ui.label(
                            egui::RichText::new(APP_NAME)
                                .size(15.5)
                                .family(heading_family())
                                .color(palette::text_primary()),
                        );
                        let (status_text, status_color) =
                            header_status(settings, live, overlay_paused);
                        ui.label(
                            egui::RichText::new(status_text)
                                .size(11.0)
                                .color(status_color),
                        );
                    });

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        if window_button(ui, WindowGlyph::Close)
                            .on_hover_text("Скрыть в трей — эффекты продолжат работать")
                            .clicked()
                        {
                            action.hide_to_tray = true;
                        }
                        if window_button(ui, WindowGlyph::Minimize)
                            .on_hover_text("Свернуть")
                            .clicked()
                        {
                            action.minimize_window = true;
                        }
                        ui.add_space(6.0);
                        if compact_pill_button(ui, "Превью", preview_open)
                            .on_hover_text("Окно живого предпросмотра с лупой")
                            .clicked()
                        {
                            action.toggle_preview = true;
                        }
                        let (pause_lbl, pause_hint) = if overlay_paused {
                            ("Продолжить", "Вернуть снег и эффекты на рабочий стол")
                        } else {
                            (
                                "Пауза",
                                "Временно убрать эффекты с рабочего стола — настраивать можно в «Превью»",
                            )
                        };
                        if compact_pill_button(ui, pause_lbl, overlay_paused)
                            .on_hover_text(pause_hint)
                            .clicked()
                        {
                            action.toggle_overlay_pause = true;
                        }
                        if theme_button(ui, &mut settings.ui_theme) {
                            action.settings_changed = true;
                        }
                    });
                },
            );

            if !settings.welcome_dismissed {
                ui.add_space(6.0);
                egui::Frame::new()
                    .fill(palette::chip_on())
                    .stroke(egui::Stroke::new(
                        1.0,
                        palette::accent().gamma_multiply(0.55),
                    ))
                    .corner_radius(egui::CornerRadius::same(9))
                    .inner_margin(egui::Margin::symmetric(11, 9))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new(format!("{APP_NAME} · {APP_SUBTITLE}"))
                                    .size(13.0)
                                    .family(heading_family())
                                    .color(palette::text_primary()),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    egui::Frame::new()
                                        .fill(palette::accent_fill())
                                        .corner_radius(egui::CornerRadius::same(5))
                                        .inner_margin(egui::Margin::symmetric(6, 2))
                                        .show(ui, |ui| {
                                            ui.label(
                                                egui::RichText::new(APP_VERSION)
                                                    .size(10.0)
                                                    .family(heading_family())
                                                    .color(palette::on_accent()),
                                            );
                                        });
                                },
                            );
                        });
                        ui.add_space(4.0);
                        ui.label(
                            egui::RichText::new(
                                "Эффекты пока выключены для быстрого старта на любом ПК. Выберите режим ниже или включайте слои вручную.",
                            )
                            .size(11.5)
                            .color(palette::text_secondary()),
                        );
                        ui.add_space(3.0);
                        ui.label(
                            egui::RichText::new(
                                "- Крестик (x) сворачивает окно в трей - эффекты остаются активны.\n- Вернуть подсказку можно на вкладке \"Система\".",
                            )
                            .size(11.0)
                            .color(palette::text_muted()),
                        );
                        ui.add_space(6.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            if compact_pill_button(ui, "Стандарт", true)
                                .on_hover_text("Включить снег, гирлянду, стекло и елку (60 FPS)")
                                .clicked()
                            {
                                settings.apply_standard_preset();
                                action.settings_changed = true;
                                action.render_quality_changed = true;
                                action.desktop_blend_changed = true;
                                action.rebuild_garland = true;
                            }
                            if compact_pill_button(ui, "Слабый ПК", false)
                                .on_hover_text("Легкий снег (450), 30 FPS, эконом-буферы 1/4, без захвата экрана и стекла")
                                .clicked()
                            {
                                settings.apply_low_end_preset();
                                action.settings_changed = true;
                                action.render_quality_changed = true;
                                action.desktop_blend_changed = true;
                                action.rebuild_garland = true;
                                action.audio_changed = true;
                            }
                            if compact_pill_button(ui, "Настрою сам", false)
                                .on_hover_text("Закрыть подсказку и включать слои вручную")
                                .clicked()
                            {
                                settings.welcome_dismissed = true;
                                action.settings_changed = true;
                            }
                        });
                    });
            }

            if let Some((rem, what)) = live.compiling_shaders {
                ui.add_space(6.0);
                egui::Frame::new()
                    .fill(palette::chip_on())
                    .stroke(egui::Stroke::new(
                        1.0,
                        palette::accent().gamma_multiply(0.55),
                    ))
                    .corner_radius(egui::CornerRadius::same(8))
                    .inner_margin(egui::Margin::symmetric(10, 7))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.add(egui::Spinner::new().size(13.0).color(palette::accent()));
                            ui.add_space(4.0);
                            let txt = if rem > 1 {
                                format!("Подготовка эффектов ({what})... осталось {rem}")
                            } else {
                                format!("Подготовка эффектов ({what})...")
                            };
                            ui.label(
                                egui::RichText::new(txt)
                                    .size(11.5)
                                    .color(palette::text_primary()),
                            );
                        });
                    });
            }

            if live.update.update_available && !state.update_banner_dismissed {
                ui.add_space(6.0);
                notice_banner(
                    ui,
                    palette::ok(),
                    &format!("Доступно обновление: {}", live.update.latest_tag),
                    |ui| {
                        if compact_pill_button(ui, "Скачать с GitHub", true).clicked() {
                            let url = if live.update.release_url.is_empty() {
                                APP_RELEASES_URL.to_owned()
                            } else {
                                live.update.release_url.clone()
                            };
                            action.open_github_url = Some(url);
                        }
                        if compact_pill_button(ui, "Позже", false).clicked() {
                            state.update_banner_dismissed = true;
                        }
                    },
                );
            }

            if edit_mode {
                ui.add_space(6.0);
                notice_banner(
                    ui,
                    palette::accent_text(),
                    "Перемещение ёлки: тащите мышью, колесо — размер",
                    |ui| {
                        if compact_pill_button(ui, "Готово", true).clicked() {
                            action.toggle_edit_mode = true;
                        }
                    },
                );
            }

            if overlay_paused {
                ui.add_space(6.0);
                notice_banner(ui, palette::warn(), "Эффекты убраны с рабочего стола", |ui| {
                    if !preview_open && compact_pill_button(ui, "Открыть Превью", false).clicked() {
                        action.toggle_preview = true;
                    }
                });
            }

            ui.add_space(8.0);

            // 2. Quick Master Layers (4 equal pill switches)
            draw_layer_chips(ui, settings, &mut action);

            ui.add_space(6.0);

            // 2B. Compact Preset Switcher & Quick Save Strip
            draw_preset_quick_bar(ui, settings, state, &mut action);

            ui.add_space(6.0);

            // 3. Segmented Tab Bar
            draw_main_tabs(ui, &mut state.active_tab);

            ui.add_space(8.0);

            // 5. Tab Content Area (reserve footer space at bottom cleanly)
            let footer_reserve = 26.0;
            let scroll_h = (ui.available_height() - footer_reserve).max(120.0);
            egui::ScrollArea::vertical()
                .max_height(scroll_h)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    match state.active_tab {
                        UiTab::Snow => draw_snow_tab(ui, settings, &mut action),
                        UiTab::Frost => draw_frost_tab(ui, settings, live, &mut action),
                        UiTab::Garland => {
                            draw_garland_tab(ui, settings, state, edit_mode, &mut action)
                        }
                        UiTab::Lighting => draw_lighting_tab(ui, settings, live, &mut action),
                        UiTab::System => draw_system_tab(ui, settings, state, live, &mut action),
                    }
                    ui.add_space(6.0);
                });

            // 6. Calm Footer Bar
            ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
                ui.add_space(1.0);
                ui.horizontal(|ui| {
                    let footer_text = if !state.status_message.is_empty() {
                        egui::RichText::new(&state.status_message)
                            .size(11.0)
                            .color(palette::accent_text())
                    } else {
                        egui::RichText::new("Двойной клик по ползунку сбрасывает значение")
                            .size(10.5)
                            .color(palette::text_dim())
                    };
                    ui.label(footer_text);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            egui::RichText::new(APP_VERSION)
                                .size(10.5)
                                .color(palette::text_dim()),
                        );
                    });
                });
            });
        });

    handle_resize_edges(ui.ctx(), &mut action);
    action
}

fn draw_snow_tab(ui: &mut egui::Ui, settings: &mut Settings, action: &mut UiAction) {
    let def = Settings::default();

    section_card(ui, "Снежинки", |ui| {
        if ui_toggle_row(ui, "Снегопад", None, &mut settings.snow_enabled) {
            action.settings_changed = true;
        }
        ui.add_space(4.0);

        if ui_combo_row(
            ui,
            "flake_shape",
            "Форма снежинок",
            &mut settings.flake_shape,
            &[
                (FlakeShape::Natural, "Натуральные хлопья"),
                (FlakeShape::Bokeh, "Оптическое боке"),
                (FlakeShape::Classic6, "6-лучевые резные"),
                (FlakeShape::Crystal, "Кристаллы"),
                (FlakeShape::Star, "Звёздочки"),
            ],
        ) {
            action.settings_changed = true;
        }

        ui.add_space(4.0);
        if ui_u32_slider(
            ui,
            "snow_amount",
            "Количество частиц",
            &mut settings.snow_amount,
            0,
            6000,
            def.snow_amount,
            "шт",
        ) {
            action.settings_changed = true;
        }
        if ui_percent_slider(
            ui,
            "snow_opacity",
            "Непрозрачность",
            &mut settings.snow_opacity,
            0.05,
            1.0,
            def.snow_opacity,
        ) {
            action.settings_changed = true;
        }
        advanced_block(ui, "snow_look", "Фактура и искрение", |ui| {
            if settings.flake_shape == FlakeShape::Natural {
                ui.add_space(2.0);
                if ui_toggle_row(
                    ui,
                    "Живой микс (хлопья + ледяная пыль + кристаллы)",
                    Some("Естественная смесь пушистых хлопьев, мелкой ледяной пыли и резных снежинок"),
                    &mut settings.snow_natural_mix,
                ) {
                    action.settings_changed = true;
                }
            }

            if settings.flake_shape != FlakeShape::Bokeh {
                ui.add_space(2.0);
                if ui_toggle_row(
                    ui,
                    "Объём и пушистая фактура (3D)",
                    Some("Многозёрнистый пушистый объём и мягкий рельеф хлопьев; выкл = гладкий вид"),
                    &mut settings.snow_3d_volume,
                ) {
                    action.settings_changed = true;
                }
            }

            if settings.flake_shape != FlakeShape::Bokeh {
                if ui_percent_slider(
                    ui,
                    "snow_crystal_twinkle",
                    "Искрение граней (4-лучевые блики)",
                    &mut settings.snow_crystal_twinkle,
                    0.0,
                    1.0,
                    def.snow_crystal_twinkle,
                ) {
                    action.settings_changed = true;
                }
            }
        });
    });

    ui.add_space(8.0);

    section_card(ui, "Ветер", |ui| {
        if ui_float_slider(
            ui,
            "snow_speed",
            "Скорость падения",
            &mut settings.snow_speed,
            0.2,
            3.0,
            def.snow_speed,
            0.05,
            |v| format!("{v:.2}×"),
        ) {
            action.settings_changed = true;
        }
        if ui_wind_slider(ui, &mut settings.wind, def.wind) {
            action.settings_changed = true;
        }
        if ui_z_wind_slider(ui, &mut settings.wind_z, def.wind_z) {
            action.settings_changed = true;
        }
        if settings.wind_z.abs() > 0.01 || settings.wind_z_gusts_enabled {
            nested_group(ui, |ui| {
                if ui_percent_slider(
                    ui,
                    "wind_z_radial",
                    "Радиальный разлёт (перспектива)",
                    &mut settings.wind_z_radial,
                    0.0,
                    1.5,
                    def.wind_z_radial,
                ) {
                    action.settings_changed = true;
                }
                if ui_percent_slider(
                    ui,
                    "wind_z_center_x",
                    "Точка схода по X",
                    &mut settings.wind_z_center_x,
                    0.10,
                    0.90,
                    def.wind_z_center_x,
                ) {
                    action.settings_changed = true;
                }
                if ui_percent_slider(
                    ui,
                    "wind_z_center_y",
                    "Точка схода по Y",
                    &mut settings.wind_z_center_y,
                    0.10,
                    0.90,
                    def.wind_z_center_y,
                ) {
                    action.settings_changed = true;
                }
            });
        }
        if ui_float_slider(
            ui,
            "turbulence",
            "Турбулентность",
            &mut settings.turbulence,
            0.0,
            120.0,
            def.turbulence,
            1.0,
            |v| format!("{}", v.round() as i32),
        ) {
            action.settings_changed = true;
        }
        advanced_block(ui, "wind_extra", "Порывы, вихри и стихия", |ui| {
            if ui_percent_slider(
                ui,
                "wind_depth_shear",
                "Разнонаправленные слои ветра (3D)",
                &mut settings.wind_depth_shear,
                0.0,
                1.0,
                def.wind_depth_shear,
            ) {
                action.settings_changed = true;
            }

            ui.add_space(2.0);
            if ui_toggle_row(
                ui,
                "Живая смена направления ветра",
                Some("Ветер сам плавно меняет сторону, затихает и налетает с другой стороны"),
                &mut settings.wind_wander_enabled,
            ) {
                action.settings_changed = true;
            }
            if settings.wind_wander_enabled {
                nested_group(ui, |ui| {
                    if ui_percent_slider(
                        ui,
                        "wind_wander_strength",
                        "Амплитуда смены ветра",
                        &mut settings.wind_wander_strength,
                        0.0,
                        1.5,
                        def.wind_wander_strength,
                    ) {
                        action.settings_changed = true;
                    }
                    if ui_float_slider(
                        ui,
                        "wind_wander_speed",
                        "Темп смены направления",
                        &mut settings.wind_wander_speed,
                        0.2,
                        2.0,
                        def.wind_wander_speed,
                        0.05,
                        |v| format!("{v:.2}×"),
                    ) {
                        action.settings_changed = true;
                    }
                });
            }

            ui.add_space(2.0);
            if ui_toggle_row(
                ui,
                "Порывы по глубине (в экран / от экрана)",
                Some("Плавные волны фронтального ветра — снег сам налетает на зрителя и откатывается вглубь"),
                &mut settings.wind_z_gusts_enabled,
            ) {
                action.settings_changed = true;
            }

            subtle_divider(ui);

            if ui_toggle_row(
                ui,
                "Вихревые порывы и восходящие потоки",
                Some("Закручивание в спирали, порывы и уход вверх"),
                &mut settings.wind_gusts_enabled,
            ) {
                action.settings_changed = true;
            }
            if settings.wind_gusts_enabled {
                nested_group(ui, |ui| {
                    if ui_percent_slider(
                        ui,
                        "wind_gust_strength",
                        "Сила порывов и вихрей",
                        &mut settings.wind_gust_strength,
                        0.0,
                        2.0,
                        def.wind_gust_strength,
                    ) {
                        action.settings_changed = true;
                    }
                    if ui_percent_slider(
                        ui,
                        "wind_updraft_strength",
                        "Подхват вверх и петли",
                        &mut settings.wind_updraft_strength,
                        0.0,
                        2.0,
                        def.wind_updraft_strength,
                    ) {
                        action.settings_changed = true;
                    }
                });
            }

            ui.add_space(2.0);
            if ui_toggle_row(
                ui,
                "Блуждающие вихри (снежные смерчи)",
                Some("Локальные воронки дрейфуют по экрану, закручивают снег и рассыпают веером"),
                &mut settings.snow_vortices_enabled,
            ) {
                action.settings_changed = true;
            }
            if settings.snow_vortices_enabled {
                nested_group(ui, |ui| {
                    if ui_percent_slider(
                        ui,
                        "snow_vortex_strength",
                        "Сила воронок",
                        &mut settings.snow_vortex_strength,
                        0.1,
                        2.0,
                        def.snow_vortex_strength,
                    ) {
                        action.settings_changed = true;
                    }
                    if ui_float_slider(
                        ui,
                        "snow_vortex_frequency",
                        "Частота появления вихрей",
                        &mut settings.snow_vortex_frequency,
                        0.2,
                        2.0,
                        def.snow_vortex_frequency,
                        0.05,
                        |v| format!("{v:.2}×"),
                    ) {
                        action.settings_changed = true;
                    }
                });
            }

            ui.add_space(2.0);
            if ui_toggle_row(
                ui,
                "Волны шквала и позёмка с сугробов",
                Some("Периодический порыв метели пробегает по экрану и срывает снежную пыль с сугробов"),
                &mut settings.snow_squalls_enabled,
            ) {
                action.settings_changed = true;
            }
            if settings.snow_squalls_enabled {
                nested_group(ui, |ui| {
                    if ui_percent_slider(
                        ui,
                        "snow_squall_strength",
                        "Сила шквала и позёмки",
                        &mut settings.snow_squall_strength,
                        0.1,
                        2.0,
                        def.snow_squall_strength,
                    ) {
                        action.settings_changed = true;
                    }
                });
            }

            ui.add_space(2.0);
            if ui_toggle_row(
                ui,
                "Островки затишья в воздухе",
                Some("Случайные карманы тишины, где снежинки на мгновение невесомо зависают"),
                &mut settings.snow_calm_pockets_enabled,
            ) {
                action.settings_changed = true;
            }

            ui.add_space(2.0);
            if ui_toggle_row(
                ui,
                "Тёплый поток от лампочек гирлянды",
                Some("Горящие лампы слегка замедляют и поднимают снег мягкой конвекцией"),
                &mut settings.snow_thermal_updraft_enabled,
            ) {
                action.settings_changed = true;
            }
            if settings.snow_thermal_updraft_enabled {
                nested_group(ui, |ui| {
                    if ui_percent_slider(
                        ui,
                        "snow_thermal_strength",
                        "Сила теплового подъёма",
                        &mut settings.snow_thermal_strength,
                        0.0,
                        2.0,
                        def.snow_thermal_strength,
                    ) {
                        action.settings_changed = true;
                    }
                });
            }

            ui.add_space(4.0);
            if ui_segmented_full(
                ui,
                Some("Точность симуляции"),
                &mut settings.physics_detail,
                &[
                    (PhysicsDetail::Detailed, "Детальная (порывы и вихри)"),
                    (PhysicsDetail::Standard, "Стандартная"),
                ],
            ) {
                action.settings_changed = true;
            }
        });
    });

    ui.add_space(8.0);

    section_card(ui, "Курсор и сугробы", |ui| {
        if ui_toggle_row(
            ui,
            "Взаимодействие снега с курсором",
            None,
            &mut settings.mouse_interaction,
        ) {
            action.settings_changed = true;
        }
        if settings.mouse_interaction {
            nested_group(ui, |ui| {
                if ui_segmented_full(
                    ui,
                    Some("Режим воздействия курсора"),
                    &mut settings.cursor_snow_mode,
                    &[
                        (CursorSnowMode::Repel, "Раздувать"),
                        (CursorSnowMode::Vortex, "Водоворот"),
                        (CursorSnowMode::Attract, "Магнит"),
                    ],
                ) {
                    action.settings_changed = true;
                }
                ui.add_space(3.0);
                if ui_float_slider(
                    ui,
                    "mouse_radius",
                    "Радиус влияния курсора",
                    &mut settings.mouse_radius,
                    40.0,
                    420.0,
                    def.mouse_radius,
                    2.0,
                    |v| format!("{} px", v.round() as i32),
                ) {
                    action.settings_changed = true;
                }
                if ui_toggle_row(
                    ui,
                    "Воздушная волна от клика",
                    Some("Клик мышью пускает кольцевой хлопок, разбрасывая снег и пушок с сугробов"),
                    &mut settings.cursor_click_shockwave,
                ) {
                    action.settings_changed = true;
                }
                if ui_toggle_row(
                    ui,
                    "Сметать снежную пыль с сугробов",
                    Some("Движение курсора по сугробу или крыше окна поднимает облачко снега"),
                    &mut settings.cursor_drift_brush,
                ) {
                    action.settings_changed = true;
                }
            });
        }

        subtle_divider(ui);

        ui.horizontal(|ui| {
            if ui_toggle_label_clickable(ui, "Сугробы у нижнего края", &mut settings.accumulate) {
                action.settings_changed = true;
                if settings.accumulate && settings.drift_taskbar_mode == DriftTaskbarMode::OverTaskbar {
                    action.zorder_refresh = true;
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if toggle_switch(ui, &mut settings.accumulate).changed() {
                    action.settings_changed = true;
                    if settings.accumulate && settings.drift_taskbar_mode == DriftTaskbarMode::OverTaskbar {
                        action.zorder_refresh = true;
                    }
                }
                if compact_pill_button(ui, "Растопить", false).clicked() {
                    action.melt_snow = true;
                }
            });
        });

        if settings.accumulate {
            nested_group(ui, |ui| {
                if ui_segmented_full(
                    ui,
                    Some("Позиция у нижней панели задач"),
                    &mut settings.drift_taskbar_mode,
                    &[
                        (DriftTaskbarMode::AboveTaskbar, "Над панелью"),
                        (DriftTaskbarMode::OverTaskbar, "Слоем выше"),
                    ],
                ) {
                    action.settings_changed = true;
                    if settings.drift_taskbar_mode == DriftTaskbarMode::OverTaskbar {
                        action.zorder_refresh = true;
                    }
                }
                let drift_hint = if settings.overlay_layer_mode == OverlayLayerMode::DesktopOnly
                    && settings.drift_taskbar_mode == DriftTaskbarMode::OverTaskbar
                {
                    "В режиме «Только на рабочем столе» панель задач всегда выше оверлея, поэтому сугробы строятся над ней."
                } else {
                    match settings.drift_taskbar_mode {
                        DriftTaskbarMode::AboveTaskbar => {
                            "Сугробы ложатся прямо на верхний край нижней панели задач и не перекрывают её."
                        }
                        DriftTaskbarMode::OverTaskbar => {
                            "Сугробы лежат у самого низа экрана слоем поверх панели задач (клики проходят насквозь)."
                        }
                    }
                };
                subtle_hint(ui, drift_hint);
            });
        }

        ui.add_space(2.0);
        if ui_toggle_row(
            ui,
            "Снег на окнах и панели задач",
            Some("Осыпается при перетаскивании окон"),
            &mut settings.snow_window_ledges,
        ) {
            action.settings_changed = true;
        }
    });

    ui.add_space(8.0);

    section_card(ui, "Глубина и оптика", |ui| {
        if ui_percent_slider(
            ui,
            "depth_scale",
            "Параллакс и размер",
            &mut settings.depth_scale,
            0.40,
            2.20,
            def.depth_scale,
        ) {
            action.settings_changed = true;
        }
        if ui_toggle_row(
            ui,
            "Воздушная перспектива по слоям",
            Some("Лёгкий прохладный дымчатый тон на дальних слоях усиливает глубину сцены"),
            &mut settings.snow_air_perspective,
        ) {
            action.settings_changed = true;
        }

        subtle_divider(ui);

        if ui_float_slider(
            ui,
            "depth_blur",
            "Глубина резкости (боке)",
            &mut settings.depth_blur,
            0.0,
            12.0,
            def.depth_blur,
            0.2,
            |v| format!("{v:.1} px"),
        ) {
            action.settings_changed = true;
        }
        if settings.depth_blur > 0.05 || settings.flake_shape == FlakeShape::Bokeh {
            advanced_block(ui, "snow_bokeh", "Фокус и форма боке", |ui| {
                if ui_segmented_full(
                    ui,
                    Some("Плоскость фокуса"),
                    &mut settings.focus_plane,
                    &[
                        (FocusPlane::Near, "Ближний"),
                        (FocusPlane::Mid, "Средний"),
                        (FocusPlane::Far, "Дальний"),
                    ],
                ) {
                    action.settings_changed = true;
                }
                ui.add_space(3.0);
                if ui_segmented_full(
                    ui,
                    Some("Форма диафрагмы боке"),
                    &mut settings.bokeh_shape,
                    &[
                        (BokehShape::Circle, "Круг"),
                        (BokehShape::Hexagon, "6-угольник"),
                        (BokehShape::Octagon, "8-угольник"),
                    ],
                ) {
                    action.settings_changed = true;
                }
                ui.add_space(3.0);
                if ui_percent_slider(
                    ui,
                    "bokeh_ring_strength",
                    "Характер боке (кремовое ↔ кольцо линзы)",
                    &mut settings.bokeh_ring_strength,
                    0.0,
                    1.0,
                    def.bokeh_ring_strength,
                ) {
                    action.settings_changed = true;
                }
                if ui_percent_slider(
                    ui,
                    "bokeh_chromatic_fringe",
                    "Хроматическая кайма оптики",
                    &mut settings.bokeh_chromatic_fringe,
                    0.0,
                    1.0,
                    def.bokeh_chromatic_fringe,
                ) {
                    action.settings_changed = true;
                }
                if ui_toggle_row(
                    ui,
                    "«Кошачий глаз» по краям экрана",
                    Some("Лёгкое светосильное виньетирование дисков боке в углах кадра"),
                    &mut settings.bokeh_cats_eye,
                ) {
                    action.settings_changed = true;
                }
            });
        }

        subtle_divider(ui);

        if ui_percent_slider(
            ui,
            "motion_blur",
            "Смазывание в полёте",
            &mut settings.motion_blur,
            0.0,
            2.5,
            def.motion_blur,
        ) {
            action.settings_changed = true;
        }
        if settings.motion_blur > 0.02 {
            nested_group(ui, |ui| {
                if ui_segmented_full(
                    ui,
                    Some("Стиль размытия движения"),
                    &mut settings.motion_blur_style,
                    &[
                        (MotionBlurStyle::NaturalShutter, "Естественный затвор"),
                        (MotionBlurStyle::BlizzardStreaks, "Метель (штрихи)"),
                    ],
                ) {
                    action.settings_changed = true;
                }
            });
        }
    });
}

fn format_duration_ru(sec: u32) -> String {
    if sec < 60 {
        format!("{sec} с")
    } else if sec % 60 == 0 {
        format!("{} мин", sec / 60)
    } else {
        format!("{} мин {} с", sec / 60, sec % 60)
    }
}

fn draw_frost_tab(
    ui: &mut egui::Ui,
    settings: &mut Settings,
    live: &UiLiveTelemetry<'_>,
    action: &mut UiAction,
) {
    let def = Settings::default();
    let frost_on = settings.frost_mode.has_frost();
    let cond_on = settings.frost_mode.has_condensation();

    section_card(ui, "Режим стекла", |ui| {
        if ui_segmented_full(
            ui,
            None,
            &mut settings.frost_mode,
            &[
                (FrostMode::Off, "Выкл"),
                (FrostMode::Frost, "Иней"),
                (FrostMode::Condensation, "Пар"),
                (FrostMode::Both, "Оба"),
            ],
        ) {
            action.settings_changed = true;
        }
        ui.add_space(4.0);
        let desc = match settings.frost_mode {
            FrostMode::Off => "Морозные узоры и запотевание отключены.",
            FrostMode::Frost => "Активен только кристаллический иней. Настройки пара скрыты.",
            FrostMode::Condensation => "Активен только тёплый пар, капельки и подтёки.",
            FrostMode::Both => {
                "Иней и запотевание работают вместе — каждый эффект настраивается отдельно."
            }
        };
        subtle_hint(ui, desc);

        if settings.frost_mode != FrostMode::Off {
            subtle_divider(ui);
            if ui_segmented_full(
                ui,
                Some("Снег относительно стекла"),
                &mut settings.snow_glass_layer,
                &[
                    (SnowGlassLayer::BehindGlass, "За стеклом"),
                    (SnowGlassLayer::SplitByDepth, "По глубине"),
                    (SnowGlassLayer::InFrontOfGlass, "Поверх стекла"),
                ],
            ) {
                action.settings_changed = true;
            }
            let layer_desc = match settings.snow_glass_layer {
                SnowGlassLayer::BehindGlass => {
                    "Весь снег падает за окном — иней и пар размывают и преломляют снежинки."
                }
                SnowGlassLayer::SplitByDepth => {
                    "Дальний и средний снег летит за стеклом, а ближние снежинки и боке — перед стеклом."
                }
                SnowGlassLayer::InFrontOfGlass => {
                    "Весь снег падает слоем выше стекла, прямо поверх морозных узоров и пара."
                }
            };
            subtle_hint(ui, layer_desc);
        }
    });

    ui.add_space(8.0);

    section_card(ui, "Иней", |ui| {
        if !frost_on {
            ui.horizontal(|ui| {
                subtle_hint(ui, "Слой инея сейчас выключен");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if compact_pill_button(ui, "Включить иней", false).clicked() {
                        settings.frost_mode = FrostMode::from_parts(true, cond_on);
                        action.settings_changed = true;
                    }
                });
            });
            return;
        }

        if ui_combo_row(
            ui,
            "frost_pattern",
            "Узор кристаллов",
            &mut settings.frost_pattern,
            &[
                (FrostPattern::FernCrystals, "Морозные папоротники"),
                (FrostPattern::IceNeedles, "Ледяные клинья и рельеф"),
                (FrostPattern::HoarCrust, "Кристаллическая изморозь"),
                (FrostPattern::ClassicMarble, "Мягкий классический иней"),
                (FrostPattern::CornerDust, "Угловая дымка и царапины"),
            ],
        ) {
            action.settings_changed = true;
        }
        if ui_percent_slider(
            ui,
            "frost_opacity",
            "Интенсивность инея",
            &mut settings.frost_opacity,
            0.0,
            1.0,
            def.frost_opacity,
        ) {
            action.settings_changed = true;
        }
        if ui_percent_slider(
            ui,
            "frost_width",
            "Ширина каймы от краёв",
            &mut settings.frost_width,
            0.06,
            0.50,
            def.frost_width,
        ) {
            action.settings_changed = true;
        }
        if ui_percent_slider(
            ui,
            "frost_crystal_scale",
            "Размер узоров и кристаллов",
            &mut settings.frost_crystal_scale,
            0.50,
            2.0,
            def.frost_crystal_scale,
        ) {
            action.settings_changed = true;
        }
        advanced_block(ui, "frost_extra", "Тонкая настройка инея", |ui| {
            if ui_combo_row(
                ui,
                "frost_blend_mode",
                "Режим наложения инея",
                &mut settings.frost_blend_mode,
                &[
                    (FrostBlendMode::AdaptiveGlass, "Живое стекло (по фону)"),
                    (FrostBlendMode::ClearIceRelief, "Хрустальный рельеф (прозрачный лёд)"),
                    (FrostBlendMode::OverlayContrast, "Перекрытие (контраст)"),
                    (FrostBlendMode::ScreenLuminous, "Светящийся (Screen)"),
                    (FrostBlendMode::ClassicFrosted, "Плотный матовый (классический)"),
                ],
            ) {
                action.settings_changed = true;
            }
            if ui_percent_slider(
                ui,
                "frost_crystal_detail",
                "Детализация кристаллов",
                &mut settings.frost_crystal_detail,
                0.10,
                1.0,
                def.frost_crystal_detail,
            ) {
                action.settings_changed = true;
            }
            if ui_percent_slider(
                ui,
                "frost_blur",
                "Матовость фона под льдом",
                &mut settings.frost_blur,
                0.0,
                1.5,
                def.frost_blur,
            ) {
                action.settings_changed = true;
            }
            if ui_percent_slider(
                ui,
                "frost_refract",
                "Преломление ледяных граней",
                &mut settings.frost_refract,
                0.0,
                1.5,
                def.frost_refract,
            ) {
                action.settings_changed = true;
            }
            if ui_percent_slider(
                ui,
                "frost_light_response",
                "Отклик кристаллов на гирлянду",
                &mut settings.frost_light_response,
                0.0,
                1.5,
                def.frost_light_response,
            ) {
                action.settings_changed = true;
            }
            if ui_percent_slider(
                ui,
                "frost_prism_strength",
                "Радужная дисперсия граней",
                &mut settings.frost_prism_strength,
                0.0,
                1.5,
                def.frost_prism_strength,
            ) {
                action.settings_changed = true;
            }
        });
    });

    ui.add_space(8.0);

    section_card(ui, "Запотевание и пар", |ui| {
        if !cond_on {
            ui.horizontal(|ui| {
                subtle_hint(ui, "Слой пара и водяных капель выключен");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if compact_pill_button(ui, "Включить пар", false).clicked() {
                        settings.frost_mode = FrostMode::from_parts(frost_on, true);
                        action.settings_changed = true;
                    }
                });
            });
            return;
        }

        if ui_combo_row(
            ui,
            "cond_style",
            "Тип конденсата",
            &mut settings.cond_style,
            &[
                (CondensationStyle::DewBeads, "Роса (капельки-бусинки)"),
                (CondensationStyle::FineMist, "Мелкий туман (дымка)"),
                (CondensationStyle::HeavyStreams, "Крупные капли и потёки"),
                (CondensationStyle::ThawFilm, "Влажная плёнка (оттепель)"),
            ],
        ) {
            action.settings_changed = true;
        }
        if ui_percent_slider(
            ui,
            "cond_opacity",
            "Интенсивность пара",
            &mut settings.cond_opacity,
            0.0,
            1.0,
            def.cond_opacity,
        ) {
            action.settings_changed = true;
        }
        if ui_percent_slider(
            ui,
            "cond_width",
            "Зона запотевания от краёв",
            &mut settings.cond_width,
            0.06,
            0.75,
            def.cond_width,
        ) {
            action.settings_changed = true;
        }
        advanced_block(ui, "cond_extra", "Тонкая настройка пара", |ui| {
            if ui_percent_slider(
                ui,
                "cond_blur",
                "Размытие окон под паром",
                &mut settings.cond_blur,
                0.0,
                1.5,
                def.cond_blur,
            ) {
                action.settings_changed = true;
            }
            if ui_percent_slider(
                ui,
                "cond_beads",
                "Плотность капелек",
                &mut settings.cond_beads,
                0.0,
                1.5,
                def.cond_beads,
            ) {
                action.settings_changed = true;
            }
            if ui_percent_slider(
                ui,
                "cond_drop_scale",
                "Размер капелек",
                &mut settings.cond_drop_scale,
                0.45,
                1.80,
                def.cond_drop_scale,
            ) {
                action.settings_changed = true;
            }
            if ui_percent_slider(
                ui,
                "cond_refract",
                "Преломление водяных капель",
                &mut settings.cond_refract,
                0.0,
                1.5,
                def.cond_refract,
            ) {
                action.settings_changed = true;
            }
            if ui_percent_slider(
                ui,
                "cond_light_response",
                "Подсветка пара гирляндой",
                &mut settings.cond_light_response,
                0.0,
                1.5,
                def.cond_light_response,
            ) {
                action.settings_changed = true;
            }
            if ui_percent_slider(
                ui,
                "cond_glare_strength",
                "Блики на вспотевшем стекле",
                &mut settings.cond_glare_strength,
                0.0,
                1.5,
                def.cond_glare_strength,
            ) {
                action.settings_changed = true;
            }
        });
        subtle_divider(ui);

        if ui_toggle_row(
            ui,
            "Стекающие капли конденсата",
            None,
            &mut settings.frost_drips_enabled,
        ) {
            action.settings_changed = true;
        }
        if settings.frost_drips_enabled {
            nested_group(ui, |ui| {
                if ui_percent_slider(
                    ui,
                    "frost_drips_amount",
                    "Активность капель и дорожек",
                    &mut settings.frost_drips_amount,
                    0.0,
                    1.5,
                    def.frost_drips_amount,
                ) {
                    action.settings_changed = true;
                }
            });
        }
    });

    if settings.frost_mode != FrostMode::Off {
        if !settings.desktop_blend_enabled {
            ui.add_space(6.0);
            section_card(ui, "Оптическое преломление", |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new("Для блюра и преломления нужен захват фона")
                            .size(11.0)
                            .color(palette::warn()),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if compact_pill_button(ui, "Включить", false).clicked() {
                            settings.desktop_blend_enabled = true;
                            action.settings_changed = true;
                            action.desktop_blend_changed = true;
                        }
                    });
                });
            });
        } else if settings.allow_capture {
            ui.add_space(4.0);
            let msg = if settings.freeze_backdrop_for_capture {
                "Для стрима и скриншотов используется замороженный фон под стеклом."
            } else {
                "В живом режиме OBS/Discord размытие и преломление фона отключены."
            };
            subtle_hint(ui, msg);
        }

        ui.add_space(8.0);

        section_card(ui, "Очистка стекла курсором", |ui| {
            if ui_toggle_row(
                ui,
                "Протирать стекло мышкой",
                None,
                &mut settings.frost_erase_enabled,
            ) {
                action.settings_changed = true;
            }

            if settings.frost_erase_enabled {
                nested_group(ui, |ui| {
                    if ui_segmented_full(
                        ui,
                        None,
                        &mut settings.frost_erase_mode,
                        &[
                            (FrostEraseMode::Motion, "Движением"),
                            (FrostEraseMode::FastSwipe, "Взмахом"),
                            (FrostEraseMode::HoldLeftButton, "Зажав ЛКМ"),
                        ],
                    ) {
                        action.settings_changed = true;
                    }
                    ui.add_space(4.0);
                    if ui_float_slider(
                        ui,
                        "frost_brush_radius",
                        "Размер кисти",
                        &mut settings.frost_brush_radius,
                        20.0,
                        220.0,
                        def.frost_brush_radius,
                        2.0,
                        |v| format!("{} px", v.round() as i32),
                    ) {
                        action.settings_changed = true;
                    }
                    if ui_percent_slider(
                        ui,
                        "frost_regrow_speed",
                        "Скорость повторного замерзания",
                        &mut settings.frost_regrow_speed,
                        0.0,
                        0.60,
                        def.frost_regrow_speed,
                    ) {
                        action.settings_changed = true;
                    }
                });
            }

            ui.add_space(4.0);
            ui.columns(2, |cols| {
                cols[0].vertical_centered_justified(|ui| {
                    if compact_pill_button(ui, "Заморозить стекло", false).clicked() {
                        action.frost_action = Some(FrostAction::RefreezeAll);
                    }
                });
                cols[1].vertical_centered_justified(|ui| {
                    if compact_pill_button(ui, "Протереть полностью", false).clicked() {
                        action.frost_action = Some(FrostAction::ClearAll);
                    }
                });
            });
        });
    }

    ui.add_space(8.0);

    section_card(ui, "Замерзание при бездействии", |ui| {
        let delay = settings.idle_freeze_delay_sec.clamp(10, 900);
        let pct = (live.idle_freeze_progress.clamp(0.0, 1.0) * 100.0).round() as u32;
        let idle_status = if live.idle_freeze_test_active {
            format!("Тест сценария: {pct}%")
        } else if !settings.idle_freeze_enabled {
            "Рабочий стол сам покрывается инеем, когда вы отходите от ПК".to_string()
        } else if live.system_load.paused_by_fullscreen {
            "Пауза (полноэкранное приложение)".to_string()
        } else if pct > 0 {
            format!("Промерзание экрана: {pct}%")
        } else {
            let rem = (delay as f32 - live.idle_seconds).max(0.0).ceil() as u32;
            format!("Ожидание бездействия · старт через {}", format_duration_ru(rem))
        };

        if ui_toggle_row(
            ui,
            "Таймер замерзания рабочего стола",
            Some(&idle_status),
            &mut settings.idle_freeze_enabled,
        ) {
            action.settings_changed = true;
        }

        if settings.idle_freeze_enabled || live.idle_freeze_test_active {
            nested_group(ui, |ui| {
                if ui_segmented_full(
                    ui,
                    Some("Сценарий замерзания"),
                    &mut settings.idle_freeze_scenario,
                    &[
                        (IdleFreezeScenario::CornerFrost, "Угловой иней"),
                        (IdleFreezeScenario::DeepGlaze, "Наледь и пар"),
                        (IdleFreezeScenario::BlizzardFreeze, "Ледяная вьюга"),
                    ],
                ) {
                    action.settings_changed = true;
                }
                let sc_hint = match settings.idle_freeze_scenario {
                    IdleFreezeScenario::CornerFrost => {
                        "Кристаллы плавно ползут от 4 углов и краёв к центру экрана — работает даже если иней обычно выключен."
                    }
                    IdleFreezeScenario::DeepGlaze => {
                        "Глубокий иней по всему стеклу вместе с влажным паром, каплями и медленными потёками."
                    }
                    IdleFreezeScenario::BlizzardFreeze => {
                        "Экран постепенно затягивается инеем от углов, а снегопад и порывы ветра усиливаются в метель."
                    }
                };
                subtle_hint(ui, sc_hint);

                ui.add_space(4.0);
                let mut delay_f = settings.idle_freeze_delay_sec as f32;
                if ui_float_slider(
                    ui,
                    "idle_freeze_delay_sec",
                    "Ждать бездействия",
                    &mut delay_f,
                    10.0,
                    900.0,
                    def.idle_freeze_delay_sec as f32,
                    5.0,
                    |v| format_duration_ru(v.round() as u32),
                ) {
                    settings.idle_freeze_delay_sec = (delay_f.round() as u32).clamp(10, 900);
                    action.settings_changed = true;
                }
                let mut dur_f = settings.idle_freeze_duration_sec as f32;
                if ui_float_slider(
                    ui,
                    "idle_freeze_duration_sec",
                    "Время полного промерзания",
                    &mut dur_f,
                    10.0,
                    180.0,
                    def.idle_freeze_duration_sec as f32,
                    5.0,
                    |v| format_duration_ru(v.round() as u32),
                ) {
                    settings.idle_freeze_duration_sec = (dur_f.round() as u32).clamp(10, 180);
                    action.settings_changed = true;
                }

                if ui_toggle_row(
                    ui,
                    "Быстро оттаивать при возврате активности",
                    Some("Если выключить — лёд держится дольше, чтобы его можно было стереть мышкой"),
                    &mut settings.idle_freeze_thaw_on_input,
                ) {
                    action.settings_changed = true;
                }

                ui.add_space(4.0);
                let test_lbl = if live.idle_freeze_test_active {
                    "Остановить тест сценария"
                } else {
                    "Проверить сценарий сейчас (8 с)"
                };
                if compact_pill_button(ui, test_lbl, live.idle_freeze_test_active).clicked() {
                    action.toggle_idle_freeze_test = true;
                }
            });
        }
    });
}

fn draw_garland_tab(
    ui: &mut egui::Ui,
    settings: &mut Settings,
    state: &mut UiState,
    edit_mode: bool,
    action: &mut UiAction,
) {
    let def = Settings::default();

    section_card(ui, "Гирлянда", |ui| {
        if ui_toggle_row(ui, "Показывать гирлянду", None, &mut settings.garland_enabled) {
            action.settings_changed = true;
            action.rebuild_garland = true;
        }
        ui.add_space(2.0);
        if ui_combo_row(
            ui,
            "garland_layout",
            "Расположение",
            &mut settings.garland_layout,
            &[
                (GarlandLayout::TopDraped, "Сверху волнами"),
                (GarlandLayout::TopIcicles, "Шторка-сосульки"),
                (GarlandLayout::TopStraight, "Прямая сверху"),
                (GarlandLayout::Perimeter, "По периметру экрана"),
                (GarlandLayout::AroundTree, "На ёлке (змейка)"),
                (GarlandLayout::SpiralTree, "На ёлке (спираль)"),
            ],
        ) {
            action.settings_changed = true;
            action.rebuild_garland = true;
        }

        if ui_combo_row(
            ui,
            "garland_style",
            "Форма лампочек",
            &mut settings.garland_style,
            &[
                (GarlandStyle::Vintage, "Винтаж (ретро-капля)"),
                (GarlandStyle::Dewdrop, "Роса (микро-LED)"),
                (GarlandStyle::Globe, "Матовые шары"),
                (GarlandStyle::Crystal, "Кристаллы / звёздочки"),
                (GarlandStyle::Icicle, "Стеклянные сосульки"),
                (GarlandStyle::LedStrip, "Светодиодная лента (LED)"),
                (GarlandStyle::NeonTube, "Лента в тубусе (неон)"),
            ],
        ) {
            if matches!(
                settings.garland_style,
                GarlandStyle::LedStrip | GarlandStyle::NeonTube
            ) && settings.garland_wire_style == WireStyle::Hidden
            {
                settings.garland_wire_style = WireStyle::Normal;
            }
            action.settings_changed = true;
            action.rebuild_garland = true;
        }

        ui.add_space(2.0);
        if ui_percent_slider(
            ui,
            "garland_bulb_scale",
            "Размер лампочек",
            &mut settings.garland_bulb_scale,
            0.50,
            2.20,
            def.garland_bulb_scale,
        ) {
            action.settings_changed = true;
            action.rebuild_garland = true;
        }
        if ui_percent_slider(
            ui,
            "garland_density",
            "Плотность лампочек",
            &mut settings.garland_density,
            0.40,
            2.0,
            def.garland_density,
        ) {
            action.settings_changed = true;
            action.rebuild_garland = true;
        }
        if matches!(
            settings.garland_layout,
            GarlandLayout::TopDraped | GarlandLayout::Perimeter
        ) {
            if ui_percent_slider(
                ui,
                "garland_sag",
                "Провисание дуг",
                &mut settings.garland_sag,
                0.0,
                2.0,
                def.garland_sag,
            ) {
                action.settings_changed = true;
                action.rebuild_garland = true;
            }
        }
        if settings.garland_layout == GarlandLayout::TopIcicles {
            ui.add_space(3.0);
            nested_group(ui, |ui| {
                if ui_u32_slider(
                    ui,
                    "garland_icicle_min_bulbs",
                    "Мин. длина нитей",
                    &mut settings.garland_icicle_min_bulbs,
                    1,
                    12,
                    def.garland_icicle_min_bulbs,
                    "ламп",
                ) {
                    if settings.garland_icicle_max_bulbs < settings.garland_icicle_min_bulbs {
                        settings.garland_icicle_max_bulbs = settings.garland_icicle_min_bulbs;
                    }
                    action.settings_changed = true;
                    action.rebuild_garland = true;
                }
                if ui_u32_slider(
                    ui,
                    "garland_icicle_max_bulbs",
                    "Макс. длина нитей",
                    &mut settings.garland_icicle_max_bulbs,
                    1,
                    14,
                    def.garland_icicle_max_bulbs,
                    "ламп",
                ) {
                    if settings.garland_icicle_min_bulbs > settings.garland_icicle_max_bulbs {
                        settings.garland_icicle_min_bulbs = settings.garland_icicle_max_bulbs;
                    }
                    action.settings_changed = true;
                    action.rebuild_garland = true;
                }
                if ui_percent_slider(
                    ui,
                    "garland_icicle_randomness",
                    "Разброс длин (рандом)",
                    &mut settings.garland_icicle_randomness,
                    0.0,
                    1.0,
                    def.garland_icicle_randomness,
                ) {
                    action.settings_changed = true;
                    action.rebuild_garland = true;
                }
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new("0% — волна, 100% — живой дождик")
                            .size(10.5)
                            .color(palette::text_dim()),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if compact_pill_button(ui, "Перемешать", false).clicked() {
                            settings.garland_icicle_seed = settings
                                .garland_icicle_seed
                                .wrapping_mul(1_664_525)
                                .wrapping_add(1_013_904_223);
                            action.settings_changed = true;
                            action.rebuild_garland = true;
                        }
                    });
                });
            });
        }
        advanced_block(ui, "garland_details", "Провод, объём и движение", |ui| {
            if ui_combo_row(
                ui,
                "garland_wire_material",
                "Тип провода / оболочки",
                &mut settings.garland_wire_material,
                &[
                    (WireMaterial::Black, "Чёрный кабель"),
                    (WireMaterial::DarkGreen, "Тёмно-зелёный (хвойный)"),
                    (WireMaterial::Translucent, "Полупрозрачный (силикон)"),
                    (WireMaterial::MicroLeads, "Тонкие полупрозрачные нити"),
                    (WireMaterial::Copper, "Медная проволока"),
                ],
            ) {
                action.settings_changed = true;
                action.rebuild_garland = true;
            }

            ui.add_space(2.0);
            let is_ribbon_style = matches!(
                settings.garland_style,
                GarlandStyle::LedStrip | GarlandStyle::NeonTube
            );
            let wire_title = match settings.garland_style {
                GarlandStyle::NeonTube => "Толщина тубуса",
                GarlandStyle::LedStrip => "Толщина ленты",
                _ => "Толщина провода",
            };
            let wire_opts: &[(WireStyle, &str)] = if is_ribbon_style {
                &[
                    (WireStyle::Normal, "Стандартная"),
                    (WireStyle::Thin, "Тонкая"),
                ]
            } else {
                &[
                    (WireStyle::Normal, "Обычный"),
                    (WireStyle::Thin, "Тонкий"),
                    (WireStyle::Hidden, "Скрыть"),
                ]
            };
            if ui_segmented_full(ui, Some(wire_title), &mut settings.garland_wire_style, wire_opts) {
                action.settings_changed = true;
                action.rebuild_garland = true;
            }

            if !is_ribbon_style && settings.garland_wire_style != WireStyle::Hidden {
                ui.add_space(4.0);
                if ui_toggle_row(
                    ui,
                    "Плетение провода (витая пара)",
                    Some("Две спирально переплетённые жилы по всей длине гирлянды (работает с любым материалом)"),
                    &mut settings.garland_wire_braided,
                ) {
                    action.settings_changed = true;
                    action.rebuild_garland = true;
                }
                if settings.garland_wire_braided {
                    nested_group(ui, |ui| {
                        if ui_float_slider(
                            ui,
                            "garland_wire_twist_density",
                            "Плотность плетения",
                            &mut settings.garland_wire_twist_density,
                            0.50,
                            2.0,
                            def.garland_wire_twist_density,
                            0.05,
                            |v| format!("{v:.2}×"),
                        ) {
                            action.settings_changed = true;
                        }
                    });
                }
            }

            if is_ribbon_style || settings.garland_wire_style != WireStyle::Hidden {
                ui.add_space(4.0);
                let wire_color_label = match settings.garland_style {
                    GarlandStyle::NeonTube => "Свой цвет оболочки тубуса",
                    GarlandStyle::LedStrip => "Свой цвет основы ленты",
                    _ => "Свой цвет проводов и патронов",
                };
                ui.horizontal(|ui| {
                    if ui_toggle_label_clickable(
                        ui,
                        wire_color_label,
                        &mut settings.garland_wire_custom_color_enabled,
                    ) {
                        action.settings_changed = true;
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if toggle_switch(ui, &mut settings.garland_wire_custom_color_enabled).changed()
                        {
                            action.settings_changed = true;
                        }
                        if settings.garland_wire_custom_color_enabled
                            && ui
                                .color_edit_button_rgb(&mut settings.garland_wire_color)
                                .changed()
                        {
                            action.settings_changed = true;
                        }
                    });
                });
            }

            ui.add_space(4.0);
            if ui_toggle_row(
                ui,
                "Объёмное стекло и блики (3D)",
                Some("Стеклянный блик, ободок, ребристый цоколь и нить накаливания; выкл = плоский минимализм"),
                &mut settings.garland_bulb_3d_volume,
            ) {
                action.settings_changed = true;
            }

            if ui_percent_slider(
                ui,
                "garland_wind_sway",
                "Качание на ветру",
                &mut settings.garland_wind_sway,
                0.0,
                1.5,
                def.garland_wind_sway,
            ) {
                action.settings_changed = true;
            }

            subtle_divider(ui);

            if ui_toggle_row(
                ui,
                "Маятниковый наклон ламп",
                Some("Лампочки слегка наклоняются по ветру и при касании курсором"),
                &mut settings.garland_pendulum_tilt,
            ) {
                action.settings_changed = true;
            }
            if ui_toggle_row(
                ui,
                "Реакция гирлянды на курсор",
                Some("Провод мягко качается, а ближайшие лампы вспыхивают от мыши"),
                &mut settings.garland_cursor_react,
            ) {
                action.settings_changed = true;
            }
        });
    });

    ui.add_space(8.0);

    section_card(ui, "Цвет и анимация", |ui| {
        if ui_combo_row(
            ui,
            "garland_palette",
            "Цветовая палитра",
            &mut settings.garland_palette,
            &[
                (GarlandPalette::WarmVintage, "Тёплое золото"),
                (GarlandPalette::Multicolor, "Праздничное ассорти"),
                (GarlandPalette::ColdIce, "Ледяной голубой"),
                (GarlandPalette::Cyberpunk, "Неон / Киберпанк"),
                (GarlandPalette::NeonPink, "Неон-розовый и лаванда"),
                (GarlandPalette::AuroraBorealis, "Северное сияние"),
                (GarlandPalette::CandleAmber, "Свечи и янтарь"),
                (GarlandPalette::GoldRuby, "Золото и рубин"),
                (GarlandPalette::EmeraldGold, "Изумруд и золото"),
                (GarlandPalette::CustomPair, "Свои 1–6 цветов"),
            ],
        ) {
            action.settings_changed = true;
        }

        if settings.garland_palette == GarlandPalette::CustomPair {
            nested_group(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new("Цветов в палитре")
                            .size(12.0)
                            .color(palette::text_secondary()),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        for n in (1..=(MAX_CUSTOM_PALETTE_COLORS as u32)).rev() {
                            let lbl = match n {
                                1 => "1",
                                2 => "2",
                                3 => "3",
                                4 => "4",
                                5 => "5",
                                _ => "6",
                            };
                            if compact_pill_button(ui, lbl, settings.custom_palette_count == n)
                                .clicked()
                            {
                                settings.custom_palette_count = n;
                                settings.custom_palette_two_colors = n >= 2;
                                action.settings_changed = true;
                            }
                        }
                    });
                });

                ui.add_space(3.0);
                let count = (settings.custom_palette_count as usize)
                    .clamp(1, MAX_CUSTOM_PALETTE_COLORS);
                let rows = count.div_ceil(2);
                for row in 0..rows {
                    ui.columns(2, |cols| {
                        for col in 0..2 {
                            let idx = row * 2 + col;
                            if idx < count {
                                cols[col].horizontal(|ui| {
                                    ui.label(
                                        egui::RichText::new(format!("Цвет {}", idx + 1))
                                            .size(11.5)
                                            .color(palette::text_secondary()),
                                    );
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if ui
                                                .color_edit_button_rgb(
                                                    &mut settings.custom_palette_colors[idx],
                                                )
                                                .changed()
                                            {
                                                if idx == 0 {
                                                    settings.custom_palette_a =
                                                        settings.custom_palette_colors[0];
                                                } else if idx == 1 {
                                                    settings.custom_palette_b =
                                                        settings.custom_palette_colors[1];
                                                }
                                                action.settings_changed = true;
                                            }
                                        },
                                    );
                                });
                            }
                        }
                    });
                }
            });
        }

        if ui_combo_row(
            ui,
            "garland_mode",
            "Эффект свечения",
            &mut settings.garland_mode,
            &[
                (GarlandMode::Wave, "Плавная волна"),
                (GarlandMode::Aurora, "Северное сияние (перелив)"),
                (GarlandMode::CandleFlame, "Живое пламя свечей"),
                (GarlandMode::Twinkle, "Искристый твинкл"),
                (GarlandMode::Comet, "Бегущая комета"),
                (GarlandMode::Breathing, "Спокойное дыхание"),
                (GarlandMode::Fireflies, "Светлячки"),
                (GarlandMode::ColorShift, "Плавный сдвиг палитры"),
                (GarlandMode::Steady, "Ровный свет"),
                (GarlandMode::Combo, "Автосмена эффектов"),
            ],
        ) {
            action.settings_changed = true;
        }

        ui.add_space(2.0);
        if ui_float_slider(
            ui,
            "garland_anim_speed",
            "Скорость анимации",
            &mut settings.garland_anim_speed,
            0.15,
            3.0,
            def.garland_anim_speed,
            0.05,
            |v| format!("{v:.2}×"),
        ) {
            action.settings_changed = true;
        }
    });

    ui.add_space(8.0);

    section_card(ui, "Новогодняя ёлка", |ui| {
        if ui_toggle_row(ui, "Показывать ёлку", None, &mut settings.tree_enabled) {
            action.settings_changed = true;
        }
        ui.add_space(2.0);
        if ui_percent_slider(
            ui,
            "tree_opacity",
            "Прозрачность ёлки",
            &mut settings.tree_opacity,
            0.10,
            1.0,
            def.tree_opacity,
        ) {
            action.settings_changed = true;
        }

        let mut width = settings.tree_width;
        if ui_float_slider(
            ui,
            "tree_width",
            "Размер (ширина)",
            &mut width,
            120.0,
            720.0,
            def.tree_width,
            4.0,
            |v| {
                let h = (v * state.base_aspect.clamp(0.35, 3.0)).round() as i32;
                format!("{} × {} px", v.round() as i32, h)
            },
        ) {
            let aspect = state.base_aspect.clamp(0.35, 3.0);
            settings.tree_width = width;
            settings.tree_height = (width * aspect).round().clamp(120.0, 960.0);
            action.settings_changed = true;
            action.rebuild_garland = true;
        }

        ui.add_space(4.0);
        ui.columns(2, |cols| {
            cols[0].vertical_centered_justified(|ui| {
                let lbl = if edit_mode { "Завершить (Esc)" } else { "Переместить ёлку" };
                if compact_pill_button(ui, lbl, edit_mode).clicked() {
                    action.toggle_edit_mode = true;
                }
            });
            cols[1].vertical_centered_justified(|ui| {
                if compact_pill_button(ui, "Сбросить позицию", false).clicked() {
                    action.reset_tree_pos = true;
                }
            });
        });

        ui.add_space(4.0);
        ui.columns(2, |cols| {
            cols[0].vertical_centered_justified(|ui| {
                if compact_pill_button(ui, "Своя картинка...", false).clicked() {
                    action.pick_tree_png = true;
                }
            });
            cols[1].vertical_centered_justified(|ui| {
                if ui
                    .add_enabled(
                        !settings.tree_custom_path.trim().is_empty(),
                        egui::Button::new(
                            egui::RichText::new("Встроенная ёлка")
                                .size(11.5)
                                .color(palette::text_secondary()),
                        )
                        .fill(palette::bg_control())
                        .stroke(egui::Stroke::new(1.0, palette::border_control()))
                        .min_size(egui::vec2(0.0, 26.0)),
                    )
                    .clicked()
                {
                    action.clear_tree_png = true;
                }
            });
        });

        if !settings.tree_custom_path.trim().is_empty() {
            ui.add_space(2.0);
            ui.label(
                egui::RichText::new(format!("Файл: {}", settings.tree_custom_path))
                    .size(10.5)
                    .color(palette::accent_text()),
            );
        }
    });
}

fn draw_lighting_tab(
    ui: &mut egui::Ui,
    settings: &mut Settings,
    live: &UiLiveTelemetry<'_>,
    action: &mut UiAction,
) {
    let def = Settings::default();

    section_card(ui, "Свечение", |ui| {
        if ui_percent_slider(
            ui,
            "scene_glow",
            "Яркость свечения",
            &mut settings.scene_glow,
            0.0,
            1.5,
            def.scene_glow,
        ) {
            action.settings_changed = true;
        }
        if ui_percent_slider(
            ui,
            "glow_scale",
            "Радиус ореола ламп",
            &mut settings.glow_scale,
            0.30,
            2.0,
            def.glow_scale,
        ) {
            action.settings_changed = true;
        }
        if ui_percent_slider(
            ui,
            "halo_opacity",
            "Свет ламп на фоне экрана",
            &mut settings.halo_opacity,
            0.0,
            1.0,
            def.halo_opacity,
        ) {
            action.settings_changed = true;
        }

        ui.add_space(2.0);
        if ui_combo_row(
            ui,
            "glow_blend_mode",
            "Режим наложения света",
            &mut settings.glow_blend_mode,
            &[
                (GlowBlendMode::Screen, "Screen (мягкий экран)"),
                (GlowBlendMode::Lighter, "Additive (яркий блеск)"),
                (GlowBlendMode::SoftLight, "Soft-Light (полутон)"),
                (GlowBlendMode::ColorDodge, "Color-Dodge (блики)"),
                (GlowBlendMode::Overlay, "Overlay (перекрытие)"),
                (GlowBlendMode::HardLight, "Hard-Light (жёсткий свет)"),
                (GlowBlendMode::VividLight, "Vivid-Light (сочный свет)"),
                (GlowBlendMode::SourceOver, "Обычное альфа"),
            ],
        ) {
            action.settings_changed = true;
        }
    });

    ui.add_space(8.0);

    section_card(ui, "Лучи от лампочек", |ui| {
        if ui_combo_row(
            ui,
            "lens_flare_style",
            "Вид лучей",
            &mut settings.lens_flare_style,
            &[
                (LensFlareStyle::Off, "Выкл"),
                (LensFlareStyle::Star4, "Крест (4 луча)"),
                (LensFlareStyle::Star6, "Звезда (6 лучей + призмы)"),
                (LensFlareStyle::Star8, "Снежинка (8 лучей)"),
                (LensFlareStyle::Anamorphic, "Кино-блик (Anamorphic)"),
                (LensFlareStyle::HaloRing, "Кольцо объектива и блики"),
                (LensFlareStyle::CineCombo, "Кино + Звезда (комбо)"),
            ],
        ) {
            action.settings_changed = true;
        }

        if settings.lens_flare_style != LensFlareStyle::Off {
            nested_group(ui, |ui| {
                if ui_percent_slider(
                    ui,
                    "lens_flare_strength",
                    "Яркость лучей / бликов",
                    &mut settings.lens_flare_strength,
                    0.0,
                    1.5,
                    def.lens_flare_strength,
                ) {
                    action.settings_changed = true;
                }
                if ui_percent_slider(
                    ui,
                    "lens_flare_scale",
                    "Размер лучей",
                    &mut settings.lens_flare_scale,
                    0.40,
                    2.4,
                    def.lens_flare_scale,
                ) {
                    action.settings_changed = true;
                }
                advanced_block(ui, "flare_extra", "Форма и цвет лучей", |ui| {
                    if ui_percent_slider(
                        ui,
                        "lens_flare_sharpness",
                        "Острота лучей",
                        &mut settings.lens_flare_sharpness,
                        0.15,
                        1.5,
                        def.lens_flare_sharpness,
                    ) {
                        action.settings_changed = true;
                    }
                    if ui_float_slider(
                        ui,
                        "lens_flare_angle",
                        "Угол поворота лучей",
                        &mut settings.lens_flare_angle,
                        -180.0,
                        180.0,
                        def.lens_flare_angle,
                        1.0,
                        |v| {
                            let deg = v.round() as i32;
                            if deg > 0 {
                                format!("+{deg}°")
                            } else {
                                format!("{deg}°")
                            }
                        },
                    ) {
                        action.settings_changed = true;
                    }
                    if ui_percent_slider(
                        ui,
                        "lens_flare_chroma",
                        "Радужная призма (дисперсия)",
                        &mut settings.lens_flare_chroma,
                        0.0,
                        1.5,
                        def.lens_flare_chroma,
                    ) {
                        action.settings_changed = true;
                    }
                    if ui_percent_slider(
                        ui,
                        "lens_flare_ghosts",
                        "Отражения линзы (блики-круги)",
                        &mut settings.lens_flare_ghosts,
                        0.0,
                        1.5,
                        def.lens_flare_ghosts,
                    ) {
                        action.settings_changed = true;
                    }
                    if ui_percent_slider(
                        ui,
                        "lens_flare_shimmer",
                        "Живое мерцание лучей",
                        &mut settings.lens_flare_shimmer,
                        0.0,
                        1.0,
                        def.lens_flare_shimmer,
                    ) {
                        action.settings_changed = true;
                    }
                    if ui_percent_slider(
                        ui,
                        "lens_flare_threshold",
                        "Порог яркости блика",
                        &mut settings.lens_flare_threshold,
                        0.0,
                        0.85,
                        def.lens_flare_threshold,
                    ) {
                        action.settings_changed = true;
                    }
                });
            });
        }
    });

    ui.add_space(8.0);

    section_card(ui, "Свет на снеге и атмосфера", |ui| {
        if ui_percent_slider(
            ui,
            "snow_light_reactivity",
            "Контурный свет и пушок снега",
            &mut settings.snow_light_reactivity,
            0.0,
            1.5,
            def.snow_light_reactivity,
        ) {
            action.settings_changed = true;
        }
        if ui_percent_slider(
            ui,
            "snow_ice_core",
            "Белое ядро льда под цветным светом",
            &mut settings.snow_ice_core,
            0.0,
            1.0,
            def.snow_ice_core,
        ) {
            action.settings_changed = true;
        }

        subtle_divider(ui);

        if ui_toggle_row(
            ui,
            "Фонарик курсора для снега",
            Some("Мягкий свет вокруг мыши подсвечивает снежинки и сугробы"),
            &mut settings.cursor_light_enabled,
        ) {
            action.settings_changed = true;
        }
        if settings.cursor_light_enabled {
            nested_group(ui, |ui| {
                if ui_float_slider(
                    ui,
                    "cursor_light_radius",
                    "Радиус фонарика",
                    &mut settings.cursor_light_radius,
                    60.0,
                    380.0,
                    def.cursor_light_radius,
                    4.0,
                    |v| format!("{} px", v.round() as i32),
                ) {
                    action.settings_changed = true;
                }
                if ui_percent_slider(
                    ui,
                    "cursor_light_strength",
                    "Яркость фонарика",
                    &mut settings.cursor_light_strength,
                    0.10,
                    1.5,
                    def.cursor_light_strength,
                ) {
                    action.settings_changed = true;
                }
            });
        }

        subtle_divider(ui);

        if ui_toggle_row(
            ui,
            "Ловить свет с экрана",
            Some("Снежинки окрашиваются от ярких окон и видео"),
            &mut settings.snow_screen_light_enabled,
        ) {
            action.settings_changed = true;
        }
        if settings.snow_screen_light_enabled {
            nested_group(ui, |ui| {
                if !settings.desktop_blend_enabled {
                    ui.label(
                        egui::RichText::new("Включите захват фона на вкладке «Система»")
                            .size(11.0)
                            .color(palette::warn()),
                    );
                } else {
                    if ui_percent_slider(
                        ui,
                        "snow_screen_light_strength",
                        "Сила света от экрана",
                        &mut settings.snow_screen_light_strength,
                        0.0,
                        1.5,
                        def.snow_screen_light_strength,
                    ) {
                        action.settings_changed = true;
                    }
                    if ui_percent_slider(
                        ui,
                        "snow_screen_light_threshold",
                        "Порог яркости экрана",
                        &mut settings.snow_screen_light_threshold,
                        0.10,
                        0.92,
                        def.snow_screen_light_threshold,
                    ) {
                        action.settings_changed = true;
                    }
                }
            });
        }

        subtle_divider(ui);

        if ui_toggle_row(
            ui,
            "Затухание снега в тени",
            Some("Вне источников света снег темнеет и становится прозрачнее"),
            &mut settings.snow_shadow_enabled,
        ) {
            action.settings_changed = true;
        }
        if settings.snow_shadow_enabled {
            nested_group(ui, |ui| {
                if ui_percent_slider(
                    ui,
                    "snow_shadow_darken",
                    "Затемнение без света",
                    &mut settings.snow_shadow_darken,
                    0.0,
                    0.92,
                    def.snow_shadow_darken,
                ) {
                    action.settings_changed = true;
                }
                if ui_percent_slider(
                    ui,
                    "snow_shadow_fade",
                    "Растворение в тени",
                    &mut settings.snow_shadow_fade,
                    0.0,
                    1.0,
                    def.snow_shadow_fade,
                ) {
                    action.settings_changed = true;
                }
            });
        }

        subtle_divider(ui);

        ui.horizontal(|ui| {
            if ui_toggle_label_clickable(ui, "Общий оттенок атмосферы", &mut settings.custom_light_enabled) {
                action.settings_changed = true;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if toggle_switch(ui, &mut settings.custom_light_enabled).changed() {
                    action.settings_changed = true;
                }
                if ui
                    .color_edit_button_rgb(&mut settings.custom_light_color)
                    .changed()
                {
                    settings.custom_light_enabled = true;
                    action.settings_changed = true;
                }
            });
        });
        if settings.custom_light_enabled {
            nested_group(ui, |ui| {
                if ui_percent_slider(
                    ui,
                    "custom_light_mix",
                    "Подмешивать к гирлянде",
                    &mut settings.custom_light_mix,
                    0.0,
                    1.0,
                    def.custom_light_mix,
                ) {
                    action.settings_changed = true;
                }
                if ui_percent_slider(
                    ui,
                    "scene_tint_strength",
                    "Тон атмосферы сцены",
                    &mut settings.scene_tint_strength,
                    0.0,
                    1.0,
                    def.scene_tint_strength,
                ) {
                    action.settings_changed = true;
                }
            });
        }
    });

    ui.add_space(8.0);

    section_card(ui, "Живые реакции", |ui| {
        // Audio reactivity — consistent right-aligned toggle + inline status pill
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.set_max_width((ui.available_width() - 50.0).max(140.0));
                if ui_toggle_label_clickable(
                    ui,
                    "Реакция на музыку",
                    &mut settings.audio_react_enabled,
                ) {
                    action.settings_changed = true;
                    action.audio_changed = true;
                }
                ui.label(
                    egui::RichText::new(live.audio_status)
                        .size(11.0)
                        .color(if live.audio.active {
                            palette::ok()
                        } else {
                            palette::text_muted()
                        }),
                );
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if toggle_switch(ui, &mut settings.audio_react_enabled).changed() {
                    action.settings_changed = true;
                    action.audio_changed = true;
                }
            });
        });
        if settings.audio_react_enabled {
            nested_group(ui, |ui| {
                draw_audio_spectrum_widget(ui, live.audio);
                ui.add_space(3.0);

                if ui_segmented_full(
                    ui,
                    Some("Режим реакции"),
                    &mut settings.audio_react_mode,
                    &[
                        (AudioReactMode::Ambient, "Спокойно"),
                        (AudioReactMode::Rhythm, "Ритм и бит"),
                        (AudioReactMode::Spectrum, "Эквалайзер"),
                    ],
                ) {
                    action.settings_changed = true;
                }
                let mode_hint = match settings.audio_react_mode {
                    AudioReactMode::Ambient => {
                        "Мягкое дыхание света и инея в такт музыке без резких вспышек."
                    }
                    AudioReactMode::Rhythm => {
                        "Волны света и вспышки лучей на ударных, отскок снега и вихри на припевах."
                    }
                    AudioReactMode::Spectrum => {
                        "Гирлянда работает как живой 16-полосный эквалайзер или VU-шкала с пиками на лампах."
                    }
                };
                subtle_hint(ui, mode_hint);

                if settings.audio_react_mode == AudioReactMode::Spectrum
                    && settings.audio_react_garland
                {
                    ui.add_space(3.0);
                    nested_group(ui, |ui| {
                        if ui_combo_row(
                            ui,
                            "audio_eq_layout",
                            "Раскладка эквалайзера",
                            &mut settings.audio_eq_layout,
                            &[
                                (AudioEqLayout::CenterSym, "От центра (бас → края)"),
                                (AudioEqLayout::LeftToRight, "Слева направо (36 Гц → 14 кГц)"),
                                (AudioEqLayout::StereoSplit, "Стерео L / R (два канала)"),
                                (AudioEqLayout::VuMeter, "VU-шкала громкости"),
                            ],
                        ) {
                            action.settings_changed = true;
                        }
                        if ui_combo_row(
                            ui,
                            "audio_eq_color_mode",
                            "Окраска полос",
                            &mut settings.audio_eq_color_mode,
                            &[
                                (AudioEqColorMode::GarlandPalette, "Палитра гирлянды"),
                                (AudioEqColorMode::FrequencyGradient, "Частотный спектр"),
                                (AudioEqColorMode::ThermalVu, "Студийный VU (зелёный → красный)"),
                            ],
                        ) {
                            action.settings_changed = true;
                        }
                        if ui_toggle_row(
                            ui,
                            "Пики на лампах (Peak-Hold)",
                            Some("Яркие «зависающие» лампочки на верхушках пиков и на «лианах»"),
                            &mut settings.audio_eq_peak_hold,
                        ) {
                            action.settings_changed = true;
                        }
                    });
                }

                ui.add_space(2.0);
                if ui_percent_slider(
                    ui,
                    "audio_react_sensitivity",
                    "Чувствительность",
                    &mut settings.audio_react_sensitivity,
                    0.10,
                    1.50,
                    def.audio_react_sensitivity,
                ) {
                    action.settings_changed = true;
                }
                if ui_percent_slider(
                    ui,
                    "audio_beat_threshold",
                    "Порог бита и дропа",
                    &mut settings.audio_beat_threshold,
                    0.15,
                    0.90,
                    def.audio_beat_threshold,
                ) {
                    action.settings_changed = true;
                    action.audio_changed = true;
                }
                if ui_toggle_row(
                    ui,
                    "Авто-громкость (AGC)",
                    Some("Сама подстраивает отклик и под тихий фон, и под громкую музыку"),
                    &mut settings.audio_agc_enabled,
                ) {
                    action.settings_changed = true;
                    action.audio_changed = true;
                }

                subtle_divider(ui);

                if ui_toggle_row(
                    ui,
                    "Гирлянда, спектр и лучи",
                    Some("Волны по биту, эквалайзер, вспышки лучей и покачивание провода"),
                    &mut settings.audio_react_garland,
                ) {
                    action.settings_changed = true;
                }
                if ui_toggle_row(
                    ui,
                    "Снег, сугробы и дроп-вихри",
                    Some("Подскок снежинок и пороши с сугробов, снежные вихри на припевах"),
                    &mut settings.audio_react_snow,
                ) {
                    action.settings_changed = true;
                }
                if ui_toggle_row(
                    ui,
                    "Искрение снега под верха",
                    Some("4-лучевые бриллиантовые блики снежинок в такт тарелкам и хай-хэтам"),
                    &mut settings.audio_react_sparkle,
                ) {
                    action.settings_changed = true;
                }
                if ui_toggle_row(
                    ui,
                    "Стерео-ветер (лево / право)",
                    Some("Баланс L/R каналов мягко уводит поток снега в сторону звука"),
                    &mut settings.audio_react_stereo_wind,
                ) {
                    action.settings_changed = true;
                }
                if ui_toggle_row(
                    ui,
                    "Перелив инея и капли на стекле",
                    Some("Призма на морозных узорах и срыв тяжёлых капель на басовых ударах"),
                    &mut settings.audio_react_glass,
                ) {
                    action.settings_changed = true;
                }
            });
        }

        subtle_divider(ui);

        // Time of day — consistent right-aligned toggle
        let time_hint = format!(
            "{:02}:{:02} · {} (свет ×{:.2}, иней ×{:.2})",
            live.diurnal.hour,
            live.diurnal.minute,
            live.diurnal.phase_label,
            live.diurnal.glow_mult,
            live.diurnal.frost_mult,
        );
        if ui_toggle_row(
            ui,
            "Время суток",
            Some(&time_hint),
            &mut settings.time_of_day_enabled,
        ) {
            action.settings_changed = true;
        }
        if settings.time_of_day_enabled {
            nested_group(ui, |ui| {
                if ui_percent_slider(
                    ui,
                    "time_of_day_strength",
                    "Глубина адаптации",
                    &mut settings.time_of_day_strength,
                    0.0,
                    1.0,
                    def.time_of_day_strength,
                ) {
                    action.settings_changed = true;
                }
            });
        }

        subtle_divider(ui);

        // Live Weather
        if ui_toggle_row(
            ui,
            "Живая погода за окном",
            Some("Подстраивает ветер, интенсивность снега и иней по Open-Meteo"),
            &mut settings.weather_sync_enabled,
        ) {
            action.settings_changed = true;
            action.weather_changed = true;
        }
        if settings.weather_sync_enabled {
            nested_group(ui, |ui| {
                ui.horizontal(|ui| {
                    let btn_w = 88.0;
                    let field_w = (ui.available_width() - btn_w - 8.0).max(120.0);
                    let te = ui.add(
                        egui::TextEdit::singleline(&mut settings.weather_city)
                            .desired_width(field_w)
                            .hint_text("Город (пусто = авто по IP)"),
                    );
                    // Clicking away applies the city too; Enter also forces a refresh.
                    if te.lost_focus() {
                        action.settings_changed = true;
                        action.weather_changed = true;
                        action.refresh_weather |= ui.input(|i| i.key_pressed(egui::Key::Enter));
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add(
                                egui::Button::new(
                                    egui::RichText::new("Обновить")
                                        .size(11.5)
                                        .color(palette::text_secondary()),
                                )
                                .fill(palette::bg_control())
                                .stroke(egui::Stroke::new(1.0, palette::border_control()))
                                .min_size(egui::vec2(btn_w, 26.0)),
                            )
                            .clicked()
                        {
                            action.settings_changed = true;
                            action.weather_changed = true;
                            action.refresh_weather = true;
                        }
                    });
                });
                if ui_percent_slider(
                    ui,
                    "weather_strength",
                    "Сила влияния погоды",
                    &mut settings.weather_strength,
                    0.0,
                    1.0,
                    def.weather_strength,
                ) {
                    action.settings_changed = true;
                }
                if live.weather_fetching {
                    subtle_hint(ui, "Загружаю актуальный прогноз...");
                } else if live.weather.ok {
                    ui.label(
                        egui::RichText::new(format!(
                            "{}: {:+.1}°C · ветер {:.1} м/с · {} ({})",
                            live.weather.city,
                            live.weather.temp_c,
                            live.weather.wind_ms,
                            live.weather.description_ru,
                            live.weather.updated_hm,
                        ))
                        .size(11.0)
                        .color(palette::accent_text()),
                    );
                } else if !live.weather.error_msg.is_empty() {
                    ui.label(
                        egui::RichText::new(&live.weather.error_msg)
                            .size(11.0)
                            .color(palette::warn()),
                    );
                } else {
                    subtle_hint(ui, "Ожидается обновление прогноза");
                }
            });
        }
    });
}

fn ui_toggle_label_clickable(ui: &mut egui::Ui, label: &str, value: &mut bool) -> bool {
    if ui
        .add(
            egui::Label::new(
                egui::RichText::new(label)
                    .size(12.5)
                    .color(palette::text_primary()),
            )
            .sense(egui::Sense::click()),
        )
        .clicked()
    {
        *value = !*value;
        true
    } else {
        false
    }
}

fn spectrum_band_color(band_idx: usize, active: bool) -> egui::Color32 {
    if !active {
        return palette::text_dim();
    }
    let t = (band_idx as f32) / ((AUDIO_BANDS.saturating_sub(1)).max(1) as f32);
    // Warm bass amber -> aurora cyan mids -> crisp icy-blue treble
    let (r, g, b) = if t < 0.35 {
        let u = t / 0.35;
        (
            242.0 + (236.0 - 242.0) * u,
            142.0 + (192.0 - 142.0) * u,
            88.0 + (104.0 - 88.0) * u,
        )
    } else if t < 0.72 {
        let u = (t - 0.35) / 0.37;
        (
            236.0 + (79.0 - 236.0) * u,
            192.0 + (186.0 - 192.0) * u,
            104.0 + (224.0 - 104.0) * u,
        )
    } else {
        let u = (t - 0.72) / 0.28;
        (
            79.0 + (186.0 - 79.0) * u,
            186.0 + (218.0 - 186.0) * u,
            224.0 + (255.0 - 224.0) * u,
        )
    };
    egui::Color32::from_rgb(r as u8, g as u8, b as u8)
}

fn draw_mini_meter(ui: &mut egui::Ui, label: &str, value: f32, color: egui::Color32) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        let pct = (value.clamp(0.0, 1.0) * 100.0).round() as u32;
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(label).size(10.0).color(palette::text_muted()));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    egui::RichText::new(format!("{pct}%"))
                        .size(9.5)
                        .color(palette::text_dim()),
                );
            });
        });
        let w = ui.available_width().max(24.0);
        let (rect, _) = ui.allocate_exact_size(egui::vec2(w, 4.0), egui::Sense::hover());
        if ui.is_rect_visible(rect) {
            ui.painter().rect_filled(rect, 2.0, palette::bg_control());
            let v = value.clamp(0.0, 1.0);
            if v > 0.01 {
                let fill = egui::Rect::from_min_max(
                    rect.min,
                    egui::pos2(rect.left() + (rect.width() * v).max(3.0), rect.bottom()),
                );
                ui.painter().rect_filled(fill, 2.0, color);
            }
        }
    });
}

fn draw_audio_spectrum_widget(ui: &mut egui::Ui, audio: AudioLevels) {
    // Keep the live spectrum animating at ~60 FPS even when the pointer is idle
    ui.ctx()
        .request_repaint_after(std::time::Duration::from_millis(16));
    egui::Frame::new()
        .fill(palette::bg_well())
        .stroke(egui::Stroke::new(1.0, palette::border_subtle()))
        .corner_radius(egui::CornerRadius::same(7))
        .inner_margin(egui::Margin::symmetric(8, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 5.0;

            // Header row: spectrum label + live Beat & Drop indicators
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new("Спектр (16 полос)")
                        .size(10.5)
                        .color(palette::text_muted()),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let beat_hot = audio.active && audio.pulse > 0.30;
                    let is_snare = beat_hot && audio.beat_kind == 2;
                    let beat_col = if is_snare {
                        egui::Color32::from_rgb(142, 214, 255)
                    } else if beat_hot {
                        egui::Color32::from_rgb(248, 174, 92)
                    } else {
                        palette::text_dim()
                    };
                    let beat_lbl = if is_snare {
                        "СНЕЙР"
                    } else if beat_hot {
                        "КИК"
                    } else {
                        "БИТ"
                    };
                    ui.label(egui::RichText::new(beat_lbl).size(9.5).strong().color(beat_col));
                    let (dot_r, _) =
                        ui.allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
                    if ui.is_rect_visible(dot_r) {
                        let rad = if beat_hot {
                            3.0 + audio.pulse.clamp(0.0, 1.0) * 1.4
                        } else {
                            2.4
                        };
                        ui.painter().circle_filled(dot_r.center(), rad, beat_col);
                    }

                    if audio.active && audio.drop_energy > 0.38 {
                        ui.add_space(6.0);
                        ui.label(
                            egui::RichText::new("ДРОП")
                                .size(9.5)
                                .strong()
                                .color(palette::accent_text()),
                        );
                    }
                });
            });

            // 16-band vertical FFT spectrum bars + floating studio Peak-Hold caps
            let spec_w = ui.available_width().max(80.0);
            let spec_h = 38.0;
            let (rect, _) = ui.allocate_exact_size(egui::vec2(spec_w, spec_h), egui::Sense::hover());
            if ui.is_rect_visible(rect) {
                let p = ui.painter();
                let gap = 3.0;
                let bar_w =
                    ((rect.width() - gap * ((AUDIO_BANDS - 1) as f32)) / (AUDIO_BANDS as f32))
                        .max(2.0);
                for i in 0..AUDIO_BANDS {
                    let x0 = rect.left() + (i as f32) * (bar_w + gap);
                    let x1 = (x0 + bar_w).min(rect.right());
                    let track = egui::Rect::from_min_max(
                        egui::pos2(x0, rect.top()),
                        egui::pos2(x1, rect.bottom()),
                    );
                    p.rect_filled(track, 2.0, palette::bg_surface());

                    let v = if audio.active {
                        audio.bands[i].clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    let bar_h = (2.0 + v * (rect.height() - 2.0)).clamp(2.0, rect.height());
                    let bar = egui::Rect::from_min_max(
                        egui::pos2(x0, rect.bottom() - bar_h),
                        egui::pos2(x1, rect.bottom()),
                    );
                    p.rect_filled(bar, 2.0, spectrum_band_color(i, audio.active && v > 0.02));

                    if audio.active {
                        let pv = audio.peak_bands[i].clamp(0.0, 1.0);
                        if pv > v + 0.03 && pv > 0.05 {
                            let py = (rect.bottom() - pv * (rect.height() - 2.0))
                                .clamp(rect.top(), rect.bottom() - 2.0);
                            let cap = egui::Rect::from_min_max(
                                egui::pos2(x0, py),
                                egui::pos2(x1, (py + 2.0).min(rect.bottom())),
                            );
                            p.rect_filled(cap, 1.0, egui::Color32::from_rgb(236, 242, 250));
                        }
                    }
                }
            }

            // Bass / Mid / Treble 3-band compact meters
            ui.columns(3, |cols| {
                draw_mini_meter(
                    &mut cols[0],
                    "Бас",
                    if audio.active { audio.bass } else { 0.0 },
                    if audio.active {
                        egui::Color32::from_rgb(242, 152, 92)
                    } else {
                        palette::text_dim()
                    },
                );
                draw_mini_meter(
                    &mut cols[1],
                    "Середина",
                    if audio.active { audio.mid } else { 0.0 },
                    if audio.active {
                        palette::accent()
                    } else {
                        palette::text_dim()
                    },
                );
                draw_mini_meter(
                    &mut cols[2],
                    "Верха",
                    if audio.active { audio.treble } else { 0.0 },
                    if audio.active {
                        egui::Color32::from_rgb(176, 212, 255)
                    } else {
                        palette::text_dim()
                    },
                );
            });

            // Stereo L / R balance indicator
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("L").size(9.5).color(palette::text_dim()));
                let track_w = (ui.available_width() - 18.0).max(40.0);
                let (tr, _) =
                    ui.allocate_exact_size(egui::vec2(track_w, 6.0), egui::Sense::hover());
                if ui.is_rect_visible(tr) {
                    let p = ui.painter();
                    p.rect_filled(tr, 3.0, palette::bg_control());
                    let cx = tr.center().x;
                    p.line_segment(
                        [egui::pos2(cx, tr.top()), egui::pos2(cx, tr.bottom())],
                        egui::Stroke::new(1.0, palette::border_control()),
                    );
                    let pan = if audio.active {
                        audio.pan.clamp(-1.0, 1.0)
                    } else {
                        0.0
                    };
                    let px = cx + pan * (tr.width() * 0.44);
                    let pill = egui::Rect::from_center_size(
                        egui::pos2(px, tr.center().y),
                        egui::vec2(10.0, 5.0),
                    );
                    p.rect_filled(
                        pill,
                        2.5,
                        if audio.active {
                            palette::accent_text()
                        } else {
                            palette::text_dim()
                        },
                    );
                }
                ui.label(egui::RichText::new("R").size(9.5).color(palette::text_dim()));
            });
        });
}


fn hotkey_field_mut(settings: &mut Settings, action: HotkeyAction) -> &mut String {
    match action {
        HotkeyAction::TogglePause => &mut settings.hotkey_toggle_snow,
        HotkeyAction::ToggleFrost => &mut settings.hotkey_toggle_frost,
        HotkeyAction::MeltDrifts => &mut settings.hotkey_melt_snow,
        HotkeyAction::NextProfile => &mut settings.hotkey_next_profile,
    }
}

fn desktop_cap_mode_label_ru(status: &str) -> (&'static str, &'static str, bool) {
    match status {
        "dxgi_zero_copy" => (
            "Zero-Copy DX11→DX12",
            "GPU→GPU напрямую без копирования через CPU и RAM",
            true,
        ),
        "dxgi_staging" => (
            "DXGI Staging (CPU)",
            "Межадаптерное копирование экрана через RAM (выше нагрузка CPU)",
            true,
        ),
        "gdi_fallback" => (
            "GDI поток (~20 FPS)",
            "Резервный захват экрана без DXGI (живое обновление ~20 к/с)",
            true,
        ),
        "dxgi_seeded" | "dxgi_ready" | "dxgi_reinit" => (
            "DXGI ожидание кадра",
            "Ожидание первого или обновлённого кадра рабочего стола",
            true,
        ),
        "dxgi_unavailable" => (
            "DXGI недоступен",
            "Сессия не выдала доступ к рабочему столу (используется облегчённый режим)",
            false,
        ),
        "frozen_snapshot" => (
            "Замороженный кадр",
            "Используется сохранённый снимок — 0 мс захвата в каждом кадре",
            true,
        ),
        _ => (
            "Выключен",
            "Фон не захватывается (блюр и реакция на окна отключены)",
            false,
        ),
    }
}

fn diagnose_bottleneck_ru(settings: &Settings, load: &SystemLoadInfo) -> String {
    if load.overlay_paused || load.paused_by_fullscreen {
        return "Сейчас оверлей на паузе — экранные проходы отключены, нагрузка близка к 0%."
            .to_string();
    }
    if load.desktop_cap_status == "dxgi_staging" && load.cpu_cap_ms > 1.2 {
        return format!(
            "Главная нагрузка CPU ({:.2} мс/кадр) — DXGI Staging-копирование фона; «Эконом 1/4» уменьшит размер буфера.",
            load.cpu_cap_ms
        );
    }
    if settings.render_quality == RenderQuality::High && load.active_monitors > 0 {
        return "Режим «Высокое 1:1» считает свет и свечение в полном разрешении — для снижения нагрузки GPU подойдёт «Баланс 1/2»."
            .to_string();
    }
    if load.preview_open && !load.preview_paused {
        return format!(
            "Открыт живой стенд «Превью» ({} сн.) — работает второй параллельный GPU-пайплайн.",
            load.preview_particles
        );
    }
    if load.active_snow_particles >= 2000 && settings.physics_detail == PhysicsDetail::Detailed {
        return format!(
            "Высокая плотность ({} сн.) с детальной физикой — основной вес ложится на GPU Compute-симуляцию.",
            load.active_snow_particles
        );
    }
    format!(
        "Нагрузка ровная: {:.2} мс CPU/кадр при лимите {} FPS ({}).",
        load.cpu_total_frame_ms, settings.target_fps, load.ov_present_mode
    )
}

fn system_metric_tile(
    ui: &mut egui::Ui,
    title: &str,
    value: &str,
    sub: &str,
    value_color: egui::Color32,
) {
    egui::Frame::new()
        .fill(palette::bg_well())
        .stroke(egui::Stroke::new(1.0, palette::border_subtle()))
        .corner_radius(egui::CornerRadius::same(6))
        .inner_margin(egui::Margin::symmetric(7, 5))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                ui.label(
                    egui::RichText::new(title)
                        .size(10.0)
                        .color(palette::text_muted()),
                );
                ui.label(
                    egui::RichText::new(value)
                        .strong()
                        .size(12.5)
                        .color(value_color),
                );
                ui.label(
                    egui::RichText::new(sub)
                        .size(10.0)
                        .color(palette::text_dim()),
                );
            });
        });
}

fn load_breakdown_row(
    ui: &mut egui::Ui,
    title: &str,
    stat: &str,
    detail: &str,
    weight_01: f32,
    bar_color: egui::Color32,
    stat_color: egui::Color32,
) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new(title)
                    .size(11.5)
                    .color(palette::text_secondary()),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(egui::RichText::new(stat).size(11.0).color(stat_color));
            });
        });
        let w = ui.available_width().max(40.0);
        let (bar_rect, _) = ui.allocate_exact_size(egui::vec2(w, 4.0), egui::Sense::hover());
        if ui.is_rect_visible(bar_rect) {
            ui.painter()
                .rect_filled(bar_rect, 2.0, palette::bg_control());
            let frac = weight_01.clamp(0.0, 1.0);
            if frac > 0.005 {
                let fill_w = (bar_rect.width() * frac).max(4.0);
                let fill_rect = egui::Rect::from_min_size(
                    bar_rect.min,
                    egui::vec2(fill_w, bar_rect.height()),
                );
                ui.painter().rect_filled(fill_rect, 2.0, bar_color);
            }
        }
        subtle_hint(ui, detail);
    });
}

fn draw_system_load_card(
    ui: &mut egui::Ui,
    settings: &Settings,
    live: &UiLiveTelemetry<'_>,
) {
    let load = live.system_load;
    let sleeping = load.overlay_paused || load.paused_by_fullscreen;
    let summary = if sleeping {
        "Эффекты на паузе — нагрузки почти нет".to_owned()
    } else {
        format!(
            "{:.0} FPS · процессор {:.2} мс на кадр",
            load.measured_ov_fps, load.cpu_total_frame_ms
        )
    };

    collapsible_card(ui, "system_load", "Нагрузка и диагностика", &summary, |ui| {
        let gpu_line = if load.gpu_name.is_empty() {
            format!("{} · {}", load.backend, load.ov_present_mode)
        } else {
            format!(
                "{} · {} ({}) · {}",
                load.backend, load.gpu_name, load.gpu_kind, load.ov_present_mode
            )
        };
        subtle_hint(ui, &gpu_line);

        if sleeping {
            ui.add_space(4.0);
            ui.label(
                egui::RichText::new(if load.paused_by_fullscreen {
                    "Автопауза (полноэкранный режим) — экранный рендер остановлен"
                } else {
                    "Оверлей на паузе (режим предпросмотра) — экранная нагрузка ~0%"
                })
                .size(11.0)
                .color(palette::warn()),
            );
        }

        ui.add_space(4.0);
        ui.columns(4, |cols| {
            let (fps_val, fps_sub, fps_col) = if sleeping {
                ("Пауза".to_string(), format!("лимит {}", settings.target_fps), palette::warn())
            } else {
                let col = if load.measured_ov_fps + 3.0 >= settings.target_fps as f32 {
                    palette::ok()
                } else {
                    palette::accent_text()
                };
                (
                    format!("{:.0}", load.measured_ov_fps.max(0.0)),
                    format!("из {} FPS", settings.target_fps),
                    col,
                )
            };
            system_metric_tile(&mut cols[0], "FPS экрана", &fps_val, &fps_sub, fps_col);

            let cpu_col = if load.cpu_percent > 12.0 {
                palette::warn()
            } else {
                palette::text_primary()
            };
            system_metric_tile(
                &mut cols[1],
                "CPU процесс",
                &format!("{:.1}%", load.cpu_percent),
                &format!("{} пот.", load.logical_cpus.max(1)),
                cpu_col,
            );

            let ms_val = if sleeping {
                "0.00 мс".to_string()
            } else {
                format!("{:.2} мс", load.cpu_total_frame_ms)
            };
            system_metric_tile(
                &mut cols[2],
                "Кадр CPU",
                &ms_val,
                &format!("GPU ~{:.0} МБ", load.vram_app_mb),
                palette::text_primary(),
            );

            system_metric_tile(
                &mut cols[3],
                "ОЗУ (RAM)",
                &format!("{:.0} МБ", load.ram_mb),
                &format!("{} экр.", load.active_monitors.max(1)),
                palette::text_primary(),
            );
        });

        ui.add_space(4.0);
        let screen_summary = if let (Some(used), Some(budget)) = (load.vram_used_mb, load.vram_budget_mb) {
            format!(
                "VRAM адаптера: {:.0} / {:.0} МБ · Холст: {}×{} ({:.1} Мп, экр.: {})",
                used,
                budget,
                load.primary_size.0,
                load.primary_size.1,
                load.total_overlay_pixels_mp,
                load.active_monitors.max(1),
            )
        } else {
            format!(
                "Холст: {}×{} ({:.1} Мп суммарно на {} экр.)",
                load.primary_size.0,
                load.primary_size.1,
                load.total_overlay_pixels_mp,
                load.active_monitors.max(1),
            )
        };
        subtle_hint(ui, &screen_summary);

        subtle_divider(ui);

        ui.label(
            egui::RichText::new("Куда и на что идёт нагрузка сейчас")
                .size(11.5)
                .color(palette::text_secondary()),
        );
        ui.add_space(3.0);

        // 1. Snow Compute
        let phys_label = match settings.physics_detail {
            PhysicsDetail::Detailed => "Детальная (сугробы + вихри + уступы)",
            PhysicsDetail::Standard => "Стандартная",
        };
        let snow_w = if sleeping || !settings.snow_enabled {
            0.0
        } else {
            let base = (load.active_snow_particles as f32 / 3500.0).clamp(0.06, 1.0);
            let mult = if settings.physics_detail == PhysicsDetail::Detailed {
                1.0
            } else {
                0.65
            };
            (base * mult).clamp(0.0, 1.0)
        };
        load_breakdown_row(
            ui,
            "1. Снег и физика (GPU Compute)",
            &format!("{} сн. · {:.2} мс CPU", load.active_snow_particles, load.cpu_sim_ms),
            &format!(
                "{} · уступы окон: {} · свет экрана: {}",
                phys_label,
                load.active_ledges,
                if settings.snow_screen_light_enabled {
                    "вкл"
                } else {
                    "выкл"
                }
            ),
            snow_w,
            palette::accent(),
            if settings.snow_enabled && !sleeping {
                palette::accent_text()
            } else {
                palette::text_dim()
            },
        );

        ui.add_space(5.0);

        // 2. Garland, Glow & LightField
        let qual_label = match settings.render_quality {
            RenderQuality::High => "1:1 полное",
            RenderQuality::Balanced => "1/2 баланс",
            RenderQuality::Performance => "1/4 эконом",
        };
        let div_f = settings.render_quality.scale_divisor().max(1) as f32;
        let light_w = if sleeping {
            0.0
        } else {
            let res_factor = 1.0 / (div_f * div_f);
            let bulb_factor = (load.active_bulbs as f32 / 140.0).clamp(0.15, 1.0);
            (0.15 + 0.85 * res_factor * bulb_factor).clamp(0.0, 1.0)
        };
        let lf_w = (load.primary_size.0 / 4).max(1);
        let lf_h = (load.primary_size.1 / 4).max(1);
        load_breakdown_row(
            ui,
            "2. Свет, гирлянда и LightField",
            &format!(
                "{} ламп · {}×{} ({})",
                load.active_bulbs, load.glow_size.0, load.glow_size.1, qual_label
            ),
            &format!(
                "Световое поле {}×{} · запись команд и Present GPU: {:.2} мс",
                lf_w, lf_h, load.cpu_gpu_submit_ms
            ),
            light_w,
            egui::Color32::from_rgb(232, 186, 94),
            palette::text_secondary(),
        );

        ui.add_space(5.0);

        // 3. DXGI / Desktop Capture
        let (cap_title, cap_desc, cap_has_tex) = desktop_cap_mode_label_ru(load.desktop_cap_status);
        let cap_w = match load.desktop_cap_status {
            "dxgi_staging" => (0.45 + load.cpu_cap_ms * 0.12).clamp(0.45, 1.0),
            "gdi_fallback" => 0.30,
            "dxgi_zero_copy" => 0.16,
            "dxgi_seeded" | "dxgi_ready" | "dxgi_reinit" => 0.10,
            _ => 0.0,
        };
        let cap_col = if load.desktop_cap_status == "dxgi_staging" {
            palette::warn()
        } else if load.desktop_cap_status == "dxgi_zero_copy" {
            palette::ok()
        } else {
            palette::text_dim()
        };
        let cap_detail = if cap_has_tex {
            format!(
                "{} ({}×{})",
                cap_desc, load.desktop_tex_size.0, load.desktop_tex_size.1
            )
        } else {
            cap_desc.to_string()
        };
        load_breakdown_row(
            ui,
            "3. Захват фона рабочего стола",
            &format!("{} · {:.2} мс", cap_title, load.cpu_cap_ms),
            &cap_detail,
            cap_w,
            cap_col,
            cap_col,
        );
        if load.monitor_caps.len() > 1 || load.monitor_caps.iter().any(|m| m.rotation_deg != 0) {
            ui.add_space(3.0);
            nested_group(ui, |ui| {
                for m in &load.monitor_caps {
                    let (m_title, _, _) = desktop_cap_mode_label_ru(m.status);
                    let m_col = match m.status {
                        "dxgi_zero_copy" => palette::ok(),
                        "dxgi_staging" | "gdi_fallback" => palette::warn(),
                        _ => palette::text_dim(),
                    };
                    let rot_tag = if m.rotation_deg != 0 {
                        format!(" · {}°", m.rotation_deg)
                    } else {
                        String::new()
                    };
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new(format!(
                                "{} ({}×{}{})",
                                m.label, m.size.0, m.size.1, rot_tag
                            ))
                            .size(10.5)
                            .color(palette::text_secondary()),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(egui::RichText::new(m_title).size(10.5).color(m_col));
                        });
                    });
                }
            });
        }

        ui.add_space(5.0);

        // 4. Frost, Condensation & Blur Pyramid
        let glass_mode_str = match settings.frost_mode {
            FrostMode::Off => "Выкл",
            FrostMode::Frost => "Иней",
            FrostMode::Condensation => "Пар",
            FrostMode::Both => "Иней + Пар",
        };
        let blur_w = if sleeping || settings.frost_mode == FrostMode::Off {
            0.0
        } else if load.blur_active {
            0.52
        } else {
            0.14
        };
        load_breakdown_row(
            ui,
            "4. Стекло, пар и размытие фона",
            &format!("{} · {} капель", glass_mode_str, load.active_drops),
            &format!(
                "Пирамида Dual-Kawase: {} · маска {}×{}",
                if load.blur_active {
                    "активна (5 проходов)"
                } else {
                    "пропускается (0 мс)"
                },
                (load.primary_size.0 / 2).max(1),
                (load.primary_size.1 / 2).max(1),
            ),
            blur_w,
            egui::Color32::from_rgb(138, 200, 232),
            if settings.frost_mode == FrostMode::Off || sleeping {
                palette::text_dim()
            } else {
                palette::text_secondary()
            },
        );

        subtle_divider(ui);

        let audio_short = if settings.audio_react_enabled {
            if live.audio.active {
                "сигнал"
            } else {
                "тишина"
            }
        } else {
            "выкл"
        };
        let weather_short = if settings.weather_sync_enabled {
            if live.weather.ok {
                "активна"
            } else {
                "ожидание"
            }
        } else {
            "выкл"
        };
        let pv_short = if !load.preview_open {
            "закрыто".to_string()
        } else if load.preview_paused {
            "пауза".to_string()
        } else {
            format!("{} FPS, {} сн.", load.measured_pv_fps.round() as i32, load.preview_particles)
        };
        subtle_hint(
            ui,
            &format!(
                "Службы: Аудио ({}) · Погода ({}) · Хоткеи ({}/4) · Превью ({})",
                audio_short, weather_short, load.hotkeys_active, pv_short
            ),
        );

        ui.add_space(3.0);
        ui.label(
            egui::RichText::new(diagnose_bottleneck_ru(settings, load))
                .size(11.0)
                .color(palette::accent_text()),
        );
    });
}

fn draw_preset_quick_bar(
    ui: &mut egui::Ui,
    settings: &Settings,
    state: &mut UiState,
    action: &mut UiAction,
) {
    let active_label = if settings.active_profile.trim().is_empty() {
        "Своя настройка"
    } else {
        settings.active_profile.as_str()
    };

    egui::Frame::new()
        .fill(palette::bg_well())
        .stroke(egui::Stroke::new(1.0, palette::border_subtle()))
        .corner_radius(egui::CornerRadius::same(7))
        .inner_margin(egui::Margin::symmetric(8, 5))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.label(
                    egui::RichText::new("Пресет")
                        .size(11.5)
                        .color(palette::text_muted()),
                );

                let show_all_btn = state.active_tab != UiTab::System;
                let right_reserve = if show_all_btn { 132.0 } else { 88.0 };
                let combo_w = (ui.available_width() - right_reserve).clamp(120.0, 265.0);

                egui::ComboBox::from_id_salt("quick_preset_combo")
                    .width(combo_w)
                    .selected_text(active_label)
                    .show_ui(ui, |ui| {
                        if state.profiles_cache.is_empty() {
                            ui.label(
                                egui::RichText::new("Нет сохранённых пресетов")
                                    .size(11.0)
                                    .color(palette::text_muted()),
                            );
                        } else {
                            let profiles = state.profiles_cache.clone();
                            for name in profiles {
                                let selected = settings.active_profile == name;
                                if ui.selectable_label(selected, &name).clicked() {
                                    action.load_profile_name = Some(name);
                                }
                            }
                        }
                    });

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    if show_all_btn {
                        if compact_pill_button(ui, "Все", false)
                            .on_hover_text("Открыть список сохранённых пресетов, удаление и экспорт/импорт")
                            .clicked()
                        {
                            state.active_tab = UiTab::System;
                        }
                    }
                    if compact_pill_button(ui, "Сохранить", state.save_preset_open)
                        .on_hover_text("Сохранить текущую сцену и кастомные цвета как свой пресет")
                        .clicked()
                    {
                        state.save_preset_open = !state.save_preset_open;
                        if state.save_preset_open && state.profile_name_input.trim().is_empty() {
                            state.profile_name_input = if settings.active_profile.trim().is_empty() {
                                "Мой пресет".to_string()
                            } else {
                                settings.active_profile.clone()
                            };
                        }
                    }
                });
            });

            if state.save_preset_open {
                ui.add_space(5.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 5.0;
                    let field_w = (ui.available_width() - 92.0).max(120.0);
                    let te = ui.add(
                        egui::TextEdit::singleline(&mut state.profile_name_input)
                            .desired_width(field_w)
                            .hint_text("Название пресета..."),
                    );
                    let enter_pressed = te.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    let save_clicked = compact_pill_button(ui, "OK", true).clicked();
                    if enter_pressed || save_clicked {
                        let name = state.profile_name_input.trim();
                        if !name.is_empty() {
                            action.save_profile_name = Some(name.to_string());
                            state.save_preset_open = false;
                        }
                    }
                    if compact_pill_button(ui, "×", false).clicked() {
                        state.save_preset_open = false;
                    }
                });
            }
        });
}

fn draw_presets_and_profiles_card(
    ui: &mut egui::Ui,
    settings: &Settings,
    state: &mut UiState,
    action: &mut UiAction,
) {
    section_card(ui, "Мои пресеты", |ui| {
        ui.horizontal(|ui| {
            let btn_w = 88.0;
            let field_w = (ui.available_width() - btn_w - 8.0).max(120.0);
            let te = ui.add(
                egui::TextEdit::singleline(&mut state.profile_name_input)
                    .desired_width(field_w)
                    .hint_text("Название нового или текущего пресета..."),
            );
            let enter = te.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            let mut clicked = false;
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                clicked = ui
                    .add(
                        egui::Button::new(
                            egui::RichText::new("Сохранить")
                                .size(11.5)
                                .color(palette::text_primary()),
                        )
                        .fill(palette::bg_control())
                        .stroke(egui::Stroke::new(1.0, palette::border_control()))
                        .min_size(egui::vec2(btn_w, 26.0)),
                    )
                    .clicked();
            });
            if (enter || clicked) && !state.profile_name_input.trim().is_empty() {
                action.save_profile_name = Some(state.profile_name_input.trim().to_string());
                state.confirm_delete_profile = None;
            }
        });
        subtle_hint(
            ui,
            "Сохраняет всю вашу сцену: снег, иней, таймер и кастомные цвета гирлянды (мониторы, FPS, захват и хоткеи остаются вашими).",
        );

        ui.add_space(4.0);

        if state.profiles_cache.is_empty() {
            subtle_hint(
                ui,
                "Список пуст — настройте сцену по вкусу, введите название выше и нажмите «Сохранить» или импортируйте JSON.",
            );
        } else {
            let profiles = state.profiles_cache.clone();
            for name in profiles {
                let is_active = settings.active_profile == name;
                let confirming = state.confirm_delete_profile.as_deref() == Some(name.as_str());
                egui::Frame::new()
                    .fill(palette::bg_well())
                    .stroke(egui::Stroke::new(
                        1.0,
                        if is_active {
                            palette::accent().gamma_multiply(0.55)
                        } else {
                            palette::border_subtle()
                        },
                    ))
                    .corner_radius(egui::CornerRadius::same(6))
                    .inner_margin(egui::Margin::symmetric(8, 4))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            let label_resp = ui
                                .add(
                                    egui::Label::new(
                                        egui::RichText::new(&name).size(12.0).color(if is_active {
                                            palette::text_primary()
                                        } else {
                                            palette::text_secondary()
                                        }),
                                    )
                                    .sense(egui::Sense::click()),
                                )
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .on_hover_text("Нажмите, чтобы загрузить этот пресет");
                            if label_resp.clicked() {
                                action.load_profile_name = Some(name.clone());
                                state.confirm_delete_profile = None;
                            }

                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                ui.spacing_mut().item_spacing.x = 4.0;
                                if confirming {
                                    if compact_pill_button(ui, "Отмена", false).clicked() {
                                        state.confirm_delete_profile = None;
                                    }
                                    if ui.add(danger_button("Да")).clicked() {
                                        action.delete_profile_name = Some(name.clone());
                                        state.confirm_delete_profile = None;
                                    }
                                    ui.label(
                                        egui::RichText::new("Удалить?")
                                            .size(10.5)
                                            .color(palette::danger_text()),
                                    );
                                } else {
                                    if compact_pill_button(ui, "×", false)
                                        .on_hover_text("Удалить сохранённый пресет")
                                        .clicked()
                                    {
                                        state.confirm_delete_profile = Some(name.clone());
                                    }
                                    if is_active {
                                        ui.label(
                                            egui::RichText::new("Активен")
                                                .size(10.5)
                                                .color(palette::ok()),
                                        );
                                    } else if compact_pill_button(ui, "Загрузить", false).clicked() {
                                        action.load_profile_name = Some(name.clone());
                                    }
                                }
                            });
                        });
                    });
                ui.add_space(3.0);
            }
        }

        subtle_divider(ui);

        ui.columns(2, |cols| {
            cols[0].vertical_centered_justified(|ui| {
                if compact_pill_button(ui, "Экспорт в JSON…", false)
                    .on_hover_text("Сохранить текущий пресет в отдельный файл для переноса или обмена")
                    .clicked()
                {
                    action.export_profile = true;
                }
            });
            cols[1].vertical_centered_justified(|ui| {
                if compact_pill_button(ui, "Импорт из JSON…", false)
                    .on_hover_text("Загрузить пресет из файла JSON и добавить в список")
                    .clicked()
                {
                    action.import_profile = true;
                }
            });
        });
    });
}

fn draw_system_tab(
    ui: &mut egui::Ui,
    settings: &mut Settings,
    state: &mut UiState,
    live: &UiLiveTelemetry<'_>,
    action: &mut UiAction,
) {
    let def = Settings::default();

    section_card(ui, "Оформление", |ui| {
        let theme_rows: [[(UiTheme, &str, [u8; 3]); 2]; 2] = [
            [
                (UiTheme::WarmEvening, "Тёплый вечер", [238, 166, 78]),
                (UiTheme::FrostNight, "Морозная ночь", [160, 214, 250]),
            ],
            [
                (UiTheme::FestiveCrimson, "Новогодний красный", [228, 70, 82]),
                (UiTheme::WinterMorning, "Зимнее утро", [30, 134, 98]),
            ],
        ];
        for (ri, row) in theme_rows.iter().enumerate() {
            if ri > 0 {
                ui.add_space(4.0);
            }
            ui.columns(2, |cols| {
                for (ci, &(val, label, dot_rgb)) in row.iter().enumerate() {
                    let selected = settings.ui_theme == val;
                    cols[ci].vertical_centered_justified(|ui| {
                        let w = ui.available_width();
                        let (rect, resp) =
                            ui.allocate_exact_size(egui::vec2(w, 30.0), egui::Sense::click());
                        let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                        let fill = match (selected, resp.hovered()) {
                            (true, true) => palette::chip_on_hover(),
                            (true, false) => palette::chip_on(),
                            (false, true) => palette::bg_surface(),
                            (false, false) => palette::bg_well(),
                        };
                        let stroke = if selected {
                            egui::Stroke::new(1.0, palette::accent().gamma_multiply(0.70))
                        } else {
                            egui::Stroke::new(1.0, palette::border_subtle())
                        };
                        ui.painter()
                            .rect(rect, 7.0, fill, stroke, egui::StrokeKind::Inside);

                        let dot = egui::pos2(rect.left() + 12.0, rect.center().y);
                        ui.painter().circle_filled(
                            dot,
                            4.0,
                            egui::Color32::from_rgb(dot_rgb[0], dot_rgb[1], dot_rgb[2]),
                        );
                        ui.painter().circle_stroke(
                            dot,
                            4.0,
                            egui::Stroke::new(0.8, palette::border_control()),
                        );

                        let col = if selected {
                            palette::text_primary()
                        } else {
                            palette::text_secondary()
                        };
                        let galley = ui.painter().layout_no_wrap(
                            label.to_owned(),
                            egui::FontId::new(11.5, egui::FontFamily::Proportional),
                            col,
                        );
                        ui.painter().galley(
                            egui::pos2(dot.x + 10.0, rect.center().y - galley.size().y * 0.5),
                            galley,
                            col,
                        );

                        if resp.clicked() && !selected {
                            settings.ui_theme = val;
                            action.settings_changed = true;
                        }
                    });
                }
            });
        }
        ui.add_space(4.0);
        // 5th full-width customisable theme chip
        {
            let selected = settings.ui_theme == UiTheme::Custom;
            let w = ui.available_width();
            let (rect, resp) =
                ui.allocate_exact_size(egui::vec2(w, 30.0), egui::Sense::click());
            let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
            let fill = match (selected, resp.hovered()) {
                (true, true) => palette::chip_on_hover(),
                (true, false) => palette::chip_on(),
                (false, true) => palette::bg_surface(),
                (false, false) => palette::bg_well(),
            };
            let stroke = if selected {
                egui::Stroke::new(1.0, palette::accent().gamma_multiply(0.70))
            } else {
                egui::Stroke::new(1.0, palette::border_subtle())
            };
            ui.painter()
                .rect(rect, 7.0, fill, stroke, egui::StrokeKind::Inside);

            let bg_c = egui::Color32::from_rgb(
                (settings.ui_custom_bg[0].clamp(0.0, 1.0) * 255.0).round() as u8,
                (settings.ui_custom_bg[1].clamp(0.0, 1.0) * 255.0).round() as u8,
                (settings.ui_custom_bg[2].clamp(0.0, 1.0) * 255.0).round() as u8,
            );
            let acc_c = egui::Color32::from_rgb(
                (settings.ui_custom_accent[0].clamp(0.0, 1.0) * 255.0).round() as u8,
                (settings.ui_custom_accent[1].clamp(0.0, 1.0) * 255.0).round() as u8,
                (settings.ui_custom_accent[2].clamp(0.0, 1.0) * 255.0).round() as u8,
            );
            let d1 = egui::pos2(rect.left() + 12.0, rect.center().y);
            let d2 = egui::pos2(rect.left() + 21.0, rect.center().y);
            ui.painter().circle_filled(d1, 4.0, bg_c);
            ui.painter()
                .circle_stroke(d1, 4.0, egui::Stroke::new(0.8, palette::border_control()));
            ui.painter().circle_filled(d2, 4.0, acc_c);
            ui.painter()
                .circle_stroke(d2, 4.0, egui::Stroke::new(0.8, palette::border_control()));

            let col = if selected {
                palette::text_primary()
            } else {
                palette::text_secondary()
            };
            let galley = ui.painter().layout_no_wrap(
                "Свои цвета окна".to_owned(),
                egui::FontId::new(11.5, egui::FontFamily::Proportional),
                col,
            );
            ui.painter().galley(
                egui::pos2(d2.x + 10.0, rect.center().y - galley.size().y * 0.5),
                galley,
                col,
            );
            if resp.clicked() && !selected {
                settings.ui_theme = UiTheme::Custom;
                action.settings_changed = true;
            }
        }
        if settings.ui_theme == UiTheme::Custom {
            ui.add_space(4.0);
            nested_group(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new("Фон окна")
                            .size(12.0)
                            .color(palette::text_secondary()),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let mut bg_rgb = settings.ui_custom_bg;
                        if ui.color_edit_button_rgb(&mut bg_rgb).changed() {
                            settings.ui_custom_bg = bg_rgb;
                            if settings.ui_custom_surface_auto {
                                settings.ui_custom_surface =
                                    palette::derive_custom_surface(settings.ui_custom_bg);
                            }
                            action.settings_changed = true;
                        }
                    });
                });
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new("Карточки")
                            .size(12.0)
                            .color(palette::text_secondary()),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let mut surf_rgb = if settings.ui_custom_surface_auto {
                            palette::derive_custom_surface(settings.ui_custom_bg)
                        } else {
                            settings.ui_custom_surface
                        };
                        if ui.color_edit_button_rgb(&mut surf_rgb).changed() {
                            settings.ui_custom_surface = surf_rgb;
                            settings.ui_custom_surface_auto = false;
                            action.settings_changed = true;
                        }
                        if !settings.ui_custom_surface_auto
                            && compact_pill_button(ui, "Авто", false)
                                .on_hover_text("Подбирать цвет карточек автоматически от фона")
                                .clicked()
                        {
                            settings.ui_custom_surface_auto = true;
                            settings.ui_custom_surface =
                                palette::derive_custom_surface(settings.ui_custom_bg);
                            action.settings_changed = true;
                        }
                    });
                });
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new("Акцент (кнопки и ползунки)")
                            .size(12.0)
                            .color(palette::text_secondary()),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let mut acc_rgb = settings.ui_custom_accent;
                        if ui.color_edit_button_rgb(&mut acc_rgb).changed() {
                            settings.ui_custom_accent = acc_rgb;
                            action.settings_changed = true;
                        }
                    });
                });
                ui.add_space(2.0);
                ui.horizontal(|ui| {
                    subtle_hint(ui, "Контраст текста и границ — авто");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if compact_pill_button(ui, "Сбросить", false).clicked() {
                            settings.ui_custom_bg = def.ui_custom_bg;
                            settings.ui_custom_surface = def.ui_custom_surface;
                            settings.ui_custom_accent = def.ui_custom_accent;
                            settings.ui_custom_surface_auto = true;
                            action.settings_changed = true;
                        }
                    });
                });
            });
        }
        ui.add_space(2.0);
        subtle_hint(
            ui,
            match settings.ui_theme {
                UiTheme::WarmEvening => "Графит и янтарь — как свет гирлянды в тёмной комнате.",
                UiTheme::FrostNight => "Почти чёрный фон и ледяной акцент — строго и спокойно.",
                UiTheme::FestiveCrimson => "Тёмный рубин, гранат и хвойные акценты — праздничное новогоднее настроение.",
                UiTheme::WinterMorning => "Светлая тема: снег, хвоя и чистый тёмный текст.",
                UiTheme::Custom => "Любые цвета фона, карточек и акцентов — с автоматическим контрастом текста.",
            },
        );
    });

    ui.add_space(8.0);

    draw_presets_and_profiles_card(ui, settings, state, action);

    ui.add_space(8.0);

    section_card(ui, "Экраны", |ui| {
        if ui_segmented_full(
            ui,
            Some("Слой оверлея"),
            &mut settings.overlay_layer_mode,
            &[
                (OverlayLayerMode::AlwaysOnTop, "Поверх всех окон"),
                (OverlayLayerMode::DesktopOnly, "Только на рабочем столе"),
            ],
        ) {
            action.settings_changed = true;
            action.overlay_layer_changed = true;
        }
        let layer_hint = match settings.overlay_layer_mode {
            OverlayLayerMode::AlwaysOnTop => {
                "Снег, гирлянда и стекло видны поверх всех открытых окон (клики проходят насквозь)."
            }
            OverlayLayerMode::DesktopOnly => {
                "Оверлей закреплён слоем сразу над обоями и значками — открытые окна перекрывают его."
            }
        };
        subtle_hint(ui, layer_hint);

        subtle_divider(ui);

        if ui_segmented_full(
            ui,
            Some("Мониторы"),
            &mut settings.monitor_mode,
            &[
                (MonitorMode::Primary, "Основной"),
                (MonitorMode::Single, "Выбранный"),
                (MonitorMode::All, "Все мониторы"),
            ],
        ) {
            action.settings_changed = true;
            action.monitors_changed = true;
        }

        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new(format!("Обнаружено экранов: {}", live.monitors.len()))
                    .size(11.5)
                    .color(palette::text_muted()),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if compact_pill_button(ui, "Обновить", false).clicked() {
                    action.refresh_monitors = true;
                }
            });
        });

        if settings.monitor_mode == MonitorMode::Single && !live.monitors.is_empty() {
            let current_label = live
                .monitors
                .iter()
                .find(|m| m.id == settings.target_monitor_id)
                .or_else(|| live.monitors.first())
                .map(|m| m.label.as_str())
                .unwrap_or("Основной");
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new("Экран")
                        .size(12.0)
                        .color(palette::text_secondary()),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    egui::ComboBox::from_id_salt("target_monitor_combo")
                        .width(235.0)
                        .selected_text(current_label)
                        .show_ui(ui, |ui| {
                            for m in live.monitors {
                                let selected = settings.target_monitor_id == m.id
                                    || (settings.target_monitor_id.is_empty() && m.is_primary);
                                if ui.selectable_label(selected, &m.label).clicked() {
                                    settings.target_monitor_id = m.id.clone();
                                    action.settings_changed = true;
                                    action.monitors_changed = true;
                                }
                            }
                        });
                });
            });
        }

        if settings.monitor_mode == MonitorMode::All {
            ui.add_space(4.0);
            if ui_percent_slider(
                ui,
                "secondary_monitor_scale",
                "Интенсивность на доп. мониторах",
                &mut settings.secondary_monitor_scale,
                0.25,
                1.20,
                def.secondary_monitor_scale,
            ) {
                action.settings_changed = true;
            }
        }

        subtle_divider(ui);
        if ui_toggle_row(
            ui,
            "Учитывать панель задач",
            Some("Гирлянды и ёлка подстраиваются под панель задач сверху, снизу или сбоку"),
            &mut settings.avoid_taskbar,
        ) {
            action.settings_changed = true;
            action.rebuild_garland = true;
        }
    });

    ui.add_space(8.0);

    section_card(ui, "Производительность и захват экрана", |ui| {
        if ui_toggle_row(
            ui,
            "Взаимодействие с фоном экрана",
            Some("Нужно для размытия окон и реакции снега на свет экрана"),
            &mut settings.desktop_blend_enabled,
        ) {
            action.settings_changed = true;
            action.desktop_blend_changed = true;
        }

        subtle_divider(ui);

        if ui_toggle_row(
            ui,
            "Видимость для скриншотов и OBS",
            Some("Снимает защиту от захвата для PrintScreen и стриминга"),
            &mut settings.allow_capture,
        ) {
            action.settings_changed = true;
            action.desktop_blend_changed = true;
        }
        if settings.allow_capture {
            nested_group(ui, |ui| {
                ui.horizontal(|ui| {
                    if ui
                        .add(
                            egui::Label::new(
                                egui::RichText::new("Заморозить фон для блюра")
                                    .size(12.0)
                                    .color(palette::text_secondary()),
                            )
                            .sense(egui::Sense::click()),
                        )
                        .clicked()
                    {
                        settings.freeze_backdrop_for_capture =
                            !settings.freeze_backdrop_for_capture;
                        action.settings_changed = true;
                        action.desktop_blend_changed = true;
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if toggle_switch(ui, &mut settings.freeze_backdrop_for_capture).changed() {
                            action.settings_changed = true;
                            action.desktop_blend_changed = true;
                        }
                        if ui
                            .add_enabled(
                                settings.desktop_blend_enabled
                                    && settings.freeze_backdrop_for_capture,
                                egui::Button::new(
                                    egui::RichText::new("Обновить")
                                        .size(11.0)
                                        .color(palette::text_secondary()),
                                )
                                .fill(palette::bg_control())
                                .stroke(egui::Stroke::new(1.0, palette::border_control()))
                                .min_size(egui::vec2(72.0, 24.0)),
                            )
                            .clicked()
                        {
                            action.refresh_backdrop = true;
                        }
                    });
                });
            });
        }

        subtle_divider(ui);

        if ui_segmented_full(
            ui,
            Some("Качество буферов света и фона"),
            &mut settings.render_quality,
            &[
                (RenderQuality::High, "Высокое 1:1"),
                (RenderQuality::Balanced, "Баланс 1/2"),
                (RenderQuality::Performance, "Эконом 1/4"),
            ],
        ) {
            action.settings_changed = true;
            action.render_quality_changed = true;
        }

        ui.add_space(4.0);
        if ui_u32_slider(
            ui,
            "target_fps",
            "Лимит частоты кадров",
            &mut settings.target_fps,
            24,
            144,
            def.target_fps,
            "FPS",
        ) {
            action.settings_changed = true;
        }
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if compact_pill_button(ui, "Режим \"Слабый ПК\"", false)
                .on_hover_text("30 FPS, эконом 1/4, 450 снежинок, простая физика, без захвата экрана и стекла")
                .clicked()
            {
                settings.apply_low_end_preset();
                action.settings_changed = true;
                action.render_quality_changed = true;
                action.desktop_blend_changed = true;
                action.rebuild_garland = true;
                action.audio_changed = true;
            }
            subtle_hint(ui, "30 FPS, эконом 1/4, без захвата фона");
        });

        subtle_divider(ui);

        if ui_toggle_row(
            ui,
            "Автопауза в играх и полноэкранном видео",
            None,
            &mut settings.auto_pause_fullscreen,
        ) {
            action.settings_changed = true;
        }
        if ui_toggle_row(
            ui,
            "Безопасный режим поверх игр",
            Some("Снимает WDA-скрытие, отключает захват экрана, клики и опрос окон — пассивный слой поверх игр в окне без рамки"),
            &mut settings.safe_gaming_overlay,
        ) {
            action.settings_changed = true;
            action.desktop_blend_changed = true;
        }
        if settings.safe_gaming_overlay && settings.auto_pause_fullscreen {
            subtle_hint(
                ui,
                "Чтобы эффекты шли поверх игры в окне без рамки, выключите «Автопаузу» выше.",
            );
        }
        if ui_toggle_row(
            ui,
            "Окно настроек поверх других окон",
            None,
            &mut settings.always_on_top_ui,
        ) {
            action.settings_changed = true;
            action.always_on_top_changed = true;
        }
    });

    ui.add_space(8.0);

    section_card(ui, "Горячие клавиши", |ui| {
        if ui_toggle_row(
            ui,
            "Включить горячие клавиши в фоне",
            None,
            &mut settings.hotkeys_enabled,
        ) {
            action.settings_changed = true;
            action.hotkeys_changed = true;
        }

        if settings.hotkeys_enabled {
            nested_group(ui, |ui| {
                for (idx, hk_act) in HotkeyAction::ALL.iter().copied().enumerate() {
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new(hk_act.label_ru())
                                .size(11.5)
                                .color(palette::text_secondary()),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            match &live.hotkey_errors[idx] {
                                Some(err) => {
                                    ui.label(
                                        egui::RichText::new(err)
                                            .size(10.5)
                                            .color(palette::danger_text()),
                                    );
                                }
                                None => {
                                    let f = hotkey_field_mut(settings, hk_act);
                                    let active = !f.trim().is_empty()
                                        && !f.eq_ignore_ascii_case("Выкл");
                                    ui.label(
                                        egui::RichText::new(if active { "OK" } else { "—" })
                                            .size(10.5)
                                            .color(if active {
                                                palette::ok()
                                            } else {
                                                palette::text_dim()
                                            }),
                                    );
                                }
                            }
                            let field = hotkey_field_mut(settings, hk_act);
                            egui::ComboBox::from_id_salt(("hk_combo", idx))
                                .width(114.0)
                                .selected_text(if field.trim().is_empty() {
                                    "Выкл"
                                } else {
                                    field.as_str()
                                })
                                .show_ui(ui, |ui| {
                                    for &choice in HOTKEY_COMBO_CHOICES {
                                        if ui
                                            .selectable_label(
                                                field.eq_ignore_ascii_case(choice),
                                                choice,
                                            )
                                            .clicked()
                                        {
                                            *field = choice.to_string();
                                            action.settings_changed = true;
                                            action.hotkeys_changed = true;
                                        }
                                    }
                                });
                        });
                    });
                }
            });
        }
    });

    ui.add_space(8.0);

    draw_system_load_card(ui, settings, live);

    ui.add_space(8.0);

    section_card(ui, "О программе", |ui| {
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new(format!("{APP_NAME} - {APP_SUBTITLE}"))
                    .size(12.5)
                    .family(heading_family())
                    .color(palette::text_primary()),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    egui::RichText::new(APP_VERSION)
                        .size(11.5)
                        .color(palette::accent_text()),
                );
            });
        });
        ui.add_space(2.0);
        let storage_hint = if is_portable_mode() {
            "Режим хранения: портативный (папка AmbientDesk_Data рядом с exe)"
        } else {
            "Режим хранения: профиль пользователя (%APPDATA%\\AmbientDesk). Для портативного режима создайте рядом с exe файл portable.txt."
        };
        subtle_hint(ui, storage_hint);

        subtle_divider(ui);

        if ui_toggle_row(
            ui,
            "Проверять обновления при запуске",
            Some("Тихая проверка новых релизов на GitHub без автоскачивания файлов"),
            &mut settings.check_updates_on_startup,
        ) {
            action.settings_changed = true;
        }
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let status_str = if live.update.status_text.is_empty() {
                "Обновления проверяются через GitHub Releases"
            } else {
                live.update.status_text.as_str()
            };
            let status_col = if live.update.update_available {
                palette::ok()
            } else {
                palette::text_muted()
            };
            ui.label(egui::RichText::new(status_str).size(11.0).color(status_col));
        });
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let btn_lbl = if live.update.checking {
                "Проверяю..."
            } else {
                "Проверить обновления"
            };
            ui.add_enabled_ui(!live.update.checking, |ui| {
                if compact_pill_button(ui, btn_lbl, false).clicked() {
                    state.update_banner_dismissed = false;
                    action.check_updates_now = true;
                }
            });
            if compact_pill_button(ui, "GitHub Releases", live.update.update_available).clicked() {
                let url = if live.update.update_available && !live.update.release_url.is_empty() {
                    live.update.release_url.clone()
                } else {
                    APP_RELEASES_URL.to_owned()
                };
                action.open_github_url = Some(url);
            }
            if settings.welcome_dismissed
                && compact_pill_button(ui, "Приветствие", false).clicked()
            {
                settings.welcome_dismissed = false;
                action.settings_changed = true;
            }
        });
    });

    ui.add_space(8.0);

    if state.confirm_reset {
        notice_banner(ui, palette::danger_text(), "Вернуть все настройки к стандартным?", |ui| {
            if compact_pill_button(ui, "Отмена", false).clicked() {
                state.confirm_reset = false;
            }
            if ui.add(danger_button("Сбросить")).clicked() {
                action.reset_defaults = true;
                state.confirm_reset = false;
            }
        });
    } else {
        ui.columns(2, |cols| {
            cols[0].vertical_centered_justified(|ui| {
                if compact_pill_button(ui, "Сбросить настройки…", false)
                    .on_hover_text("Спросит подтверждение")
                    .clicked()
                {
                    state.confirm_reset = true;
                }
            });
            cols[1].vertical_centered_justified(|ui| {
                if ui
                    .add(danger_button("Выход"))
                    .on_hover_text("Закрыть AmbientDesk полностью")
                    .clicked()
                {
                    action.quit = true;
                }
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draw_every_tab(expand_all_blocks: bool, theme: UiTheme) {
        let ctx = egui::Context::default();
        apply_winter_theme(&ctx);
        ctx.data_mut(|d| d.insert_temp(egui::Id::unique(UI_EXPAND_ALL_ID), expand_all_blocks));
        let mut settings = Settings {
            ui_theme: theme,
            ..Settings::default()
        };
        let mut state = UiState::default();
        let load = SystemLoadInfo::default();
        let weather = WeatherSnapshot::default();
        let update = UpdateSnapshot::default();
        let errors: [Option<String>; 4] = Default::default();
        let live = UiLiveTelemetry {
            monitors: &[],
            audio: AudioLevels::default(),
            audio_status: "",
            diurnal: crate::sys_events::compute_diurnal_mood_at(12, 0),
            weather: &weather,
            weather_fetching: false,
            hotkey_errors: &errors,
            system_load: &load,
            idle_seconds: 0.0,
            idle_freeze_progress: 0.0,
            idle_freeze_test_active: false,
            update: &update,
            compiling_shaders: None,
        };
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(468.0, 6000.0));
        for tab in [UiTab::Snow, UiTab::Frost, UiTab::Garland, UiTab::Lighting, UiTab::System] {
            state.active_tab = tab;
            for _frame in 0..2 {
                let raw = egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                };
                let _ = ctx.run_ui(raw, |ui| {
                    let action = draw_settings_ui(ui, &mut settings, &mut state, false, false, false, &live);
                    // Without input, drawing must never change anything or trigger an action.
                    assert!(!action.settings_changed && !action.reset_defaults && !action.quit);
                    assert!(!action.rebuild_garland && action.frost_action.is_none());
                });
            }
        }
        let expected = Settings {
            ui_theme: theme,
            ..Settings::default()
        };
        assert_eq!(
            serde_json::to_string(&settings).unwrap(),
            serde_json::to_string(&expected).unwrap()
        );
    }

    #[test]
    fn every_tab_draws_without_side_effects() {
        for theme in [
            UiTheme::WarmEvening,
            UiTheme::FrostNight,
            UiTheme::WinterMorning,
            UiTheme::FestiveCrimson,
            UiTheme::Custom,
        ] {
            draw_every_tab(false, theme);
            draw_every_tab(true, theme);
        }
    }

    #[test]
    fn banners_draw_without_side_effects() {
        let ctx = egui::Context::default();
        apply_winter_theme(&ctx);
        let mut settings = Settings::default();
        let mut state = UiState {
            active_tab: UiTab::System,
            confirm_reset: true,
            ..Default::default()
        };
        let load = SystemLoadInfo {
            paused_by_fullscreen: true,
            ..Default::default()
        };
        let weather = WeatherSnapshot::default();
        let update = UpdateSnapshot::default();
        let errors: [Option<String>; 4] = Default::default();
        let live = UiLiveTelemetry {
            monitors: &[],
            audio: AudioLevels::default(),
            audio_status: "",
            diurnal: crate::sys_events::compute_diurnal_mood_at(12, 0),
            weather: &weather,
            weather_fetching: false,
            hotkey_errors: &errors,
            system_load: &load,
            idle_seconds: 0.0,
            idle_freeze_progress: 0.0,
            idle_freeze_test_active: false,
            update: &update,
            compiling_shaders: None,
        };
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(468.0, 2000.0))),
            ..Default::default()
        };
        let _ = ctx.run_ui(raw, |ui| {
            let action = draw_settings_ui(ui, &mut settings, &mut state, true, false, true, &live);
            assert!(!action.reset_defaults && !action.toggle_edit_mode && !action.quit);
        });
        assert!(state.confirm_reset, "the confirmation stays until a button is pressed");
    }
}
