use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

pub const APP_NAME: &str = "AmbientDesk";
pub const APP_SUBTITLE: &str = "Snow Season";
pub const APP_VERSION: &str = "0.5.1 Beta Ru";
pub const APP_CURRENT_TAG: &str = "v0.5.1-beta";
pub const APP_GITHUB_REPO: &str = "Nyashers/AmbientDesk";
pub const APP_RELEASES_URL: &str = "https://github.com/Nyashers/AmbientDesk/releases";
pub const MAX_CUSTOM_PALETTE_COLORS: usize = 6;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
/// The numbers are the ids the WGSL shaders compare against.
pub enum FlakeShape {
    Natural = 0,
    Bokeh = 1,
    Classic6 = 2,
    Crystal = 3,
    Star = 4,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
/// The numbers are the ids the WGSL shaders compare against.
pub enum BokehShape {
    Circle = 0,
    Hexagon = 1,
    Octagon = 2,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
/// The numbers are the ids the WGSL shaders compare against.
pub enum FocusPlane {
    Near = 0,
    Mid = 1,
    Far = 2,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
/// The numbers are the ids the WGSL shaders compare against.
pub enum MotionBlurStyle {
    NaturalShutter = 0,
    BlizzardStreaks = 1,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
/// The numbers are the ids the WGSL compute shaders compare against.
pub enum CursorSnowMode {
    Repel = 0,
    Vortex = 1,
    Attract = 2,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
/// The numbers are the ids the WGSL shaders compare against.
pub enum GarlandStyle {
    Vintage = 0,
    Dewdrop = 1,
    Globe = 2,
    Crystal = 3,
    Icicle = 4,
    LedStrip = 5,
    NeonTube = 6,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum WireStyle {
    Normal = 0,
    Thin = 1,
    Hidden = 2,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
/// The numbers are the ids the WGSL shaders compare against.
pub enum WireMaterial {
    Black = 0,
    DarkGreen = 1,
    Translucent = 2,
    MicroLeads = 3,
    Copper = 4,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
/// The numbers are the ids the WGSL shaders compare against.
pub enum LensFlareStyle {
    Off = 0,
    Star4 = 1,
    Star6 = 2,
    Anamorphic = 3,
    HaloRing = 4,
    Star8 = 5,
    CineCombo = 6,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
/// The numbers are the ids the WGSL frost bake shader compares against.
pub enum FrostPattern {
    FernCrystals = 0,
    IceNeedles = 1,
    HoarCrust = 2,
    ClassicMarble = 3,
    CornerDust = 4,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
/// The numbers are the ids the WGSL glass shader compares against.
pub enum CondensationStyle {
    DewBeads = 0,
    FineMist = 1,
    HeavyStreams = 2,
    ThawFilm = 3,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
/// Controls which snow depth layers fall behind vs in front of the frosted/fogged glass pane.
pub enum SnowGlassLayer {
    SplitByDepth = 0,
    BehindGlass = 1,
    InFrontOfGlass = 2,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum GarlandLayout {
    TopDraped,
    TopIcicles,
    TopStraight,
    Perimeter,
    AroundTree,
    SpiralTree,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum GarlandMode {
    Wave,
    Twinkle,
    Comet,
    Breathing,
    Fireflies,
    ColorShift,
    Steady,
    Combo,
    Aurora,
    CandleFlame,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum GarlandPalette {
    WarmVintage,
    Multicolor,
    ColdIce,
    Cyberpunk,
    GoldRuby,
    EmeraldGold,
    NeonPink,
    AuroraBorealis,
    CandleAmber,
    CustomPair,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
/// The numbers are the ids the WGSL shaders compare against.
pub enum GlowBlendMode {
    Screen = 0,
    Lighter = 1,
    SoftLight = 2,
    ColorDodge = 3,
    SourceOver = 4,
    Overlay = 5,
    HardLight = 6,
    VividLight = 7,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
/// How crystalline frost integrates optically with the backdrop behind the glass pane.
pub enum FrostBlendMode {
    AdaptiveGlass = 0,
    ClearIceRelief = 1,
    OverlayContrast = 2,
    ScreenLuminous = 3,
    ClassicFrosted = 4,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
/// The numbers are the ids the WGSL shaders compare against.
pub enum FrostMode {
    Off = 0,
    Frost = 1,
    Condensation = 2,
    Both = 3,
}

impl FrostMode {
    pub fn has_frost(self) -> bool {
        matches!(self, Self::Frost | Self::Both)
    }

    pub fn has_condensation(self) -> bool {
        matches!(self, Self::Condensation | Self::Both)
    }

    pub fn from_parts(frost: bool, cond: bool) -> Self {
        match (frost, cond) {
            (false, false) => Self::Off,
            (true, false) => Self::Frost,
            (false, true) => Self::Condensation,
            (true, true) => Self::Both,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum FrostEraseMode {
    Motion,
    FastSwipe,
    HoldLeftButton,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
/// Scenario applied progressively while the user is idle (keyboard & mouse inactive).
pub enum IdleFreezeScenario {
    #[default]
    CornerFrost = 0,
    DeepGlaze = 1,
    BlizzardFreeze = 2,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
/// Look of the settings and preview windows. The numbers index the palette in `ui.rs`.
pub enum UiTheme {
    #[default]
    WarmEvening = 0,
    FrostNight = 1,
    WinterMorning = 2,
    FestiveCrimson = 3,
    Custom = 4,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RenderQuality {
    High,
    Balanced,
    Performance,
}

impl RenderQuality {
    /// Returns screen-size divisor for glow and backdrop buffers (1 = 1:1, 2 = 1/2, 4 = 1/4).
    pub fn scale_divisor(self) -> u32 {
        match self {
            Self::High => 1,
            Self::Balanced => 2,
            Self::Performance => 4,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PhysicsDetail {
    Standard,
    Detailed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum MonitorMode {
    Primary,
    Single,
    All,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DriftTaskbarMode {
    AboveTaskbar,
    OverTaskbar,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum OverlayLayerMode {
    AlwaysOnTop,
    DesktopOnly,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AudioReactMode {
    Ambient = 0,
    Rhythm = 1,
    Spectrum = 2,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AudioEqLayout {
    CenterSym = 0,
    LeftToRight = 1,
    StereoSplit = 2,
    VuMeter = 3,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AudioEqColorMode {
    GarlandPalette = 0,
    FrequencyGradient = 1,
    ThermalVu = 2,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub target_fps: u32,
    pub always_on_top_ui: bool,
    pub ui_theme: UiTheme,
    pub ui_custom_bg: [f32; 3],
    pub ui_custom_surface: [f32; 3],
    pub ui_custom_accent: [f32; 3],
    pub ui_custom_surface_auto: bool,
    pub welcome_dismissed: bool,
    pub overlay_layer_mode: OverlayLayerMode,
    pub render_quality: RenderQuality,
    pub physics_detail: PhysicsDetail,
    pub auto_pause_fullscreen: bool,
    pub safe_gaming_overlay: bool,
    pub check_updates_on_startup: bool,
    pub monitor_mode: MonitorMode,
    pub target_monitor_id: String,
    pub secondary_monitor_scale: f32,
    pub avoid_taskbar: bool,

    // System events reactivity
    pub audio_react_enabled: bool,
    pub audio_react_sensitivity: f32,
    pub audio_beat_threshold: f32,
    pub audio_react_mode: AudioReactMode,
    pub audio_eq_layout: AudioEqLayout,
    pub audio_eq_color_mode: AudioEqColorMode,
    pub audio_eq_peak_hold: bool,
    pub audio_agc_enabled: bool,
    pub audio_react_garland: bool,
    pub audio_react_snow: bool,
    pub audio_react_sparkle: bool,
    pub audio_react_stereo_wind: bool,
    pub audio_react_glass: bool,
    pub time_of_day_enabled: bool,
    pub time_of_day_strength: f32,
    pub weather_sync_enabled: bool,
    pub weather_city: String,
    pub weather_strength: f32,

    // Profiles & global hotkeys
    pub active_profile: String,
    pub hotkeys_enabled: bool,
    pub hotkey_toggle_snow: String,
    pub hotkey_toggle_frost: String,
    pub hotkey_melt_snow: String,
    pub hotkey_next_profile: String,

    // Snow & physics
    pub snow_enabled: bool,
    pub mouse_interaction: bool,
    pub cursor_snow_mode: CursorSnowMode,
    pub cursor_click_shockwave: bool,
    pub cursor_drift_brush: bool,
    pub mouse_radius: f32,
    pub flake_shape: FlakeShape,
    pub snow_amount: u32,
    pub snow_speed: f32,
    pub wind: f32,
    pub wind_z: f32,
    pub wind_z_radial: f32,
    pub wind_z_center_x: f32,
    pub wind_z_center_y: f32,
    pub wind_z_gusts_enabled: bool,
    pub wind_wander_enabled: bool,
    pub wind_wander_strength: f32,
    pub wind_wander_speed: f32,
    pub wind_depth_shear: f32,
    pub turbulence: f32,
    pub depth_scale: f32,
    pub depth_blur: f32,
    pub bokeh_shape: BokehShape,
    pub focus_plane: FocusPlane,
    pub bokeh_ring_strength: f32,
    pub bokeh_chromatic_fringe: f32,
    pub bokeh_cats_eye: bool,
    pub motion_blur: f32,
    pub motion_blur_style: MotionBlurStyle,
    pub snow_3d_volume: bool,
    pub snow_natural_mix: bool,
    pub snow_ice_core: f32,
    pub snow_air_perspective: bool,
    pub snow_crystal_twinkle: f32,
    pub snow_opacity: f32,
    pub accumulate: bool,
    pub drift_taskbar_mode: DriftTaskbarMode,
    pub snow_window_ledges: bool,
    pub wind_gusts_enabled: bool,
    pub wind_gust_strength: f32,
    pub wind_updraft_strength: f32,
    pub snow_vortices_enabled: bool,
    pub snow_vortex_strength: f32,
    pub snow_vortex_frequency: f32,
    pub snow_squalls_enabled: bool,
    pub snow_squall_strength: f32,
    pub snow_calm_pockets_enabled: bool,
    pub snow_thermal_updraft_enabled: bool,
    pub snow_thermal_strength: f32,

    // Garland & custom lighting
    pub garland_enabled: bool,
    pub garland_style: GarlandStyle,
    pub garland_layout: GarlandLayout,
    pub garland_mode: GarlandMode,
    pub garland_palette: GarlandPalette,
    pub garland_density: f32,
    pub garland_bulb_scale: f32,
    pub garland_sag: f32,
    pub garland_wire_style: WireStyle,
    pub garland_wire_material: WireMaterial,
    pub garland_wire_braided: bool,
    pub garland_wire_twist_density: f32,
    pub garland_wire_custom_color_enabled: bool,
    pub garland_wire_color: [f32; 3],
    pub garland_icicle_min_bulbs: u32,
    pub garland_icicle_max_bulbs: u32,
    pub garland_icicle_randomness: f32,
    pub garland_icicle_seed: u32,
    pub garland_bulb_3d_volume: bool,
    pub garland_pendulum_tilt: bool,
    pub garland_cursor_react: bool,
    pub garland_anim_speed: f32,
    pub garland_wind_sway: f32,
    pub custom_palette_a: [f32; 3],
    pub custom_palette_b: [f32; 3],
    pub custom_palette_two_colors: bool,
    pub custom_palette_colors: [[f32; 3]; MAX_CUSTOM_PALETTE_COLORS],
    pub custom_palette_count: u32,
    pub glow_scale: f32,
    pub glow_blend_mode: GlowBlendMode,
    pub desktop_blend_enabled: bool,
    pub allow_capture: bool,
    pub freeze_backdrop_for_capture: bool,
    pub scene_glow: f32,
    pub halo_opacity: f32,
    pub lens_flare_style: LensFlareStyle,
    pub lens_flare_strength: f32,
    pub lens_flare_scale: f32,
    pub lens_flare_angle: f32,
    pub lens_flare_sharpness: f32,
    pub lens_flare_chroma: f32,
    pub lens_flare_ghosts: f32,
    pub lens_flare_shimmer: f32,
    pub lens_flare_threshold: f32,
    pub cursor_light_enabled: bool,
    pub cursor_light_radius: f32,
    pub cursor_light_strength: f32,
    pub custom_light_enabled: bool,
    pub custom_light_color: [f32; 3],
    pub custom_light_mix: f32,
    pub scene_tint_strength: f32,
    pub snow_light_reactivity: f32,
    pub snow_screen_light_enabled: bool,
    pub snow_screen_light_strength: f32,
    pub snow_screen_light_threshold: f32,
    pub snow_shadow_enabled: bool,
    pub snow_shadow_darken: f32,
    pub snow_shadow_fade: f32,

    // Frosted glass (crystalline ice) & Condensation/Steam (independent settings)
    pub frost_mode: FrostMode,
    pub frost_pattern: FrostPattern,
    pub frost_blend_mode: FrostBlendMode,
    pub frost_crystal_scale: f32,
    pub frost_width: f32,
    pub frost_opacity: f32,
    pub frost_blur: f32,
    pub frost_refract: f32,
    pub frost_crystal_detail: f32,
    pub frost_light_response: f32,
    pub frost_prism_strength: f32,

    pub cond_style: CondensationStyle,
    pub cond_drop_scale: f32,
    pub cond_glare_strength: f32,
    pub cond_width: f32,
    pub cond_opacity: f32,
    pub cond_blur: f32,
    pub cond_refract: f32,
    pub cond_beads: f32,
    pub cond_light_response: f32,
    pub frost_drips_enabled: bool,
    pub frost_drips_amount: f32,
    pub snow_glass_layer: SnowGlassLayer,

    pub frost_erase_enabled: bool,
    pub frost_erase_mode: FrostEraseMode,
    pub frost_brush_radius: f32,
    pub frost_regrow_speed: f32,

    // Idle freeze timer (gradually freezes desktop after user inactivity)
    pub idle_freeze_enabled: bool,
    pub idle_freeze_delay_sec: u32,
    pub idle_freeze_duration_sec: u32,
    pub idle_freeze_scenario: IdleFreezeScenario,
    pub idle_freeze_thaw_on_input: bool,

    // Tree
    pub tree_enabled: bool,
    pub tree_opacity: f32,
    pub tree_custom_path: String,
    pub tree_x: Option<f32>,
    pub tree_y: Option<f32>,
    pub tree_width: f32,
    pub tree_height: f32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            target_fps: 60,
            always_on_top_ui: true,
            ui_theme: UiTheme::WarmEvening,
            ui_custom_bg: [0.09, 0.08, 0.13],
            ui_custom_surface: [0.13, 0.12, 0.18],
            ui_custom_accent: [0.66, 0.48, 0.98],
            ui_custom_surface_auto: true,
            welcome_dismissed: false,
            overlay_layer_mode: OverlayLayerMode::AlwaysOnTop,
            render_quality: RenderQuality::Balanced,
            physics_detail: PhysicsDetail::Detailed,
            auto_pause_fullscreen: true,
            safe_gaming_overlay: false,
            check_updates_on_startup: true,
            monitor_mode: MonitorMode::Primary,
            target_monitor_id: String::new(),
            secondary_monitor_scale: 0.80,
            avoid_taskbar: true,

            audio_react_enabled: false,
            audio_react_sensitivity: 0.75,
            audio_beat_threshold: 0.50,
            audio_react_mode: AudioReactMode::Rhythm,
            audio_eq_layout: AudioEqLayout::CenterSym,
            audio_eq_color_mode: AudioEqColorMode::GarlandPalette,
            audio_eq_peak_hold: true,
            audio_agc_enabled: true,
            audio_react_garland: true,
            audio_react_snow: true,
            audio_react_sparkle: true,
            audio_react_stereo_wind: true,
            audio_react_glass: true,
            time_of_day_enabled: false,
            time_of_day_strength: 0.65,
            weather_sync_enabled: false,
            weather_city: String::new(),
            weather_strength: 0.70,

            active_profile: String::new(),
            hotkeys_enabled: true,
            hotkey_toggle_snow: "Ctrl+Alt+S".to_string(),
            hotkey_toggle_frost: "Ctrl+Alt+I".to_string(),
            hotkey_melt_snow: "Ctrl+Alt+M".to_string(),
            hotkey_next_profile: "Ctrl+Alt+P".to_string(),

            snow_enabled: true,
            mouse_interaction: true,
            cursor_snow_mode: CursorSnowMode::Repel,
            cursor_click_shockwave: true,
            cursor_drift_brush: true,
            mouse_radius: 180.0,
            flake_shape: FlakeShape::Natural,
            snow_amount: 340,
            snow_speed: 1.0,
            wind: 18.0,
            wind_z: 0.0,
            wind_z_radial: 0.80,
            wind_z_center_x: 0.50,
            wind_z_center_y: 0.42,
            wind_z_gusts_enabled: false,
            wind_wander_enabled: true,
            wind_wander_strength: 0.55,
            wind_wander_speed: 0.65,
            wind_depth_shear: 0.40,
            turbulence: 36.0,
            depth_scale: 1.0,
            depth_blur: 3.5,
            bokeh_shape: BokehShape::Circle,
            focus_plane: FocusPlane::Mid,
            bokeh_ring_strength: 0.42,
            bokeh_chromatic_fringe: 0.35,
            bokeh_cats_eye: true,
            motion_blur: 0.75,
            motion_blur_style: MotionBlurStyle::NaturalShutter,
            snow_3d_volume: true,
            snow_natural_mix: true,
            snow_ice_core: 0.62,
            snow_air_perspective: true,
            snow_crystal_twinkle: 0.60,
            snow_opacity: 0.92,
            accumulate: true,
            drift_taskbar_mode: DriftTaskbarMode::AboveTaskbar,
            snow_window_ledges: true,
            wind_gusts_enabled: true,
            wind_gust_strength: 1.0,
            wind_updraft_strength: 0.85,
            snow_vortices_enabled: true,
            snow_vortex_strength: 0.85,
            snow_vortex_frequency: 0.75,
            snow_squalls_enabled: true,
            snow_squall_strength: 0.80,
            snow_calm_pockets_enabled: true,
            snow_thermal_updraft_enabled: true,
            snow_thermal_strength: 0.75,

            garland_enabled: true,
            garland_style: GarlandStyle::Vintage,
            garland_layout: GarlandLayout::TopDraped,
            garland_mode: GarlandMode::Wave,
            garland_palette: GarlandPalette::WarmVintage,
            garland_density: 1.0,
            garland_bulb_scale: 1.0,
            garland_sag: 1.0,
            garland_wire_style: WireStyle::Normal,
            garland_wire_material: WireMaterial::Black,
            garland_wire_braided: true,
            garland_wire_twist_density: 1.0,
            garland_wire_custom_color_enabled: false,
            garland_wire_color: [0.92, 0.94, 0.98],
            garland_icicle_min_bulbs: 3,
            garland_icicle_max_bulbs: 6,
            garland_icicle_randomness: 0.55,
            garland_icicle_seed: 2026,
            garland_bulb_3d_volume: true,
            garland_pendulum_tilt: true,
            garland_cursor_react: true,
            garland_anim_speed: 1.0,
            garland_wind_sway: 0.55,
            custom_palette_a: [1.0, 0.18, 0.62],
            custom_palette_b: [0.22, 0.84, 1.0],
            custom_palette_two_colors: true,
            custom_palette_colors: [
                [1.0, 0.18, 0.62],
                [0.22, 0.84, 1.0],
                [1.0, 0.82, 0.28],
                [0.24, 0.94, 0.56],
                [0.68, 0.38, 1.0],
                [0.96, 0.98, 1.0],
            ],
            custom_palette_count: 2,
            glow_scale: 1.0,
            glow_blend_mode: GlowBlendMode::Screen,
            desktop_blend_enabled: true,
            allow_capture: false,
            freeze_backdrop_for_capture: true,
            scene_glow: 0.95,
            halo_opacity: 0.34,
            lens_flare_style: LensFlareStyle::Star4,
            lens_flare_strength: 0.35,
            lens_flare_scale: 1.0,
            lens_flare_angle: 0.0,
            lens_flare_sharpness: 0.60,
            lens_flare_chroma: 0.45,
            lens_flare_ghosts: 0.40,
            lens_flare_shimmer: 0.25,
            lens_flare_threshold: 0.25,
            cursor_light_enabled: false,
            cursor_light_radius: 170.0,
            cursor_light_strength: 0.75,
            custom_light_enabled: false,
            custom_light_color: [1.0, 0.72, 0.36],
            custom_light_mix: 0.65,
            scene_tint_strength: 0.25,
            snow_light_reactivity: 0.65,
            snow_screen_light_enabled: true,
            snow_screen_light_strength: 0.75,
            snow_screen_light_threshold: 0.55,
            snow_shadow_enabled: true,
            snow_shadow_darken: 0.35,
            snow_shadow_fade: 0.40,

            frost_mode: FrostMode::Both,
            frost_pattern: FrostPattern::FernCrystals,
            frost_blend_mode: FrostBlendMode::AdaptiveGlass,
            frost_crystal_scale: 1.0,
            frost_width: 0.24,
            frost_opacity: 0.68,
            frost_blur: 0.56,
            frost_refract: 0.75,
            frost_crystal_detail: 0.78,
            frost_light_response: 0.85,
            frost_prism_strength: 0.78,

            cond_style: CondensationStyle::DewBeads,
            cond_drop_scale: 1.0,
            cond_glare_strength: 0.65,
            cond_width: 0.32,
            cond_opacity: 0.56,
            cond_blur: 0.85,
            cond_refract: 0.78,
            cond_beads: 0.88,
            cond_light_response: 0.68,
            frost_drips_enabled: true,
            frost_drips_amount: 0.75,
            snow_glass_layer: SnowGlassLayer::SplitByDepth,

            frost_erase_enabled: true,
            frost_erase_mode: FrostEraseMode::Motion,
            frost_brush_radius: 82.0,
            frost_regrow_speed: 0.14,

            idle_freeze_enabled: false,
            idle_freeze_delay_sec: 60,
            idle_freeze_duration_sec: 45,
            idle_freeze_scenario: IdleFreezeScenario::CornerFrost,
            idle_freeze_thaw_on_input: true,

            tree_enabled: true,
            tree_opacity: 1.0,
            tree_custom_path: String::new(),
            tree_x: None,
            tree_y: None,
            tree_width: 280.0,
            tree_height: 370.0,
        }
    }
}

impl Settings {
    pub fn base_palette_slice(&self) -> &'static [[f32; 3]] {
        match self.garland_palette {
            GarlandPalette::WarmVintage => &[
                [1.0, 0.78, 0.41],
                [1.0, 0.66, 0.27],
            ],
            GarlandPalette::ColdIce => &[
                [0.59, 0.89, 1.0],
                [0.86, 0.96, 1.0],
                [0.45, 0.76, 1.0],
            ],
            GarlandPalette::Cyberpunk => &[
                [1.0, 0.16, 0.60],
                [0.0, 0.93, 1.0],
                [0.70, 0.29, 1.0],
            ],
            GarlandPalette::GoldRuby => &[
                [1.0, 0.77, 0.21],
                [0.92, 0.15, 0.27],
            ],
            GarlandPalette::EmeraldGold => &[
                [0.16, 0.86, 0.50],
                [1.0, 0.78, 0.25],
            ],
            GarlandPalette::Multicolor => &[
                [1.0, 0.24, 0.31],
                [0.20, 0.87, 0.46],
                [0.25, 0.63, 1.0],
                [1.0, 0.78, 0.19],
                [0.82, 0.35, 1.0],
            ],
            GarlandPalette::NeonPink => &[
                [1.0, 0.14, 0.62],
                [0.78, 0.28, 1.0],
                [0.28, 0.86, 1.0],
            ],
            GarlandPalette::AuroraBorealis => &[
                [0.12, 0.96, 0.66],
                [0.18, 0.72, 1.0],
                [0.66, 0.30, 1.0],
            ],
            GarlandPalette::CandleAmber => &[
                [1.0, 0.64, 0.18],
                [1.0, 0.82, 0.38],
                [0.96, 0.44, 0.14],
            ],
            GarlandPalette::CustomPair => &[[1.0, 0.18, 0.62], [0.22, 0.84, 1.0]],
        }
    }

    pub fn fill_palette_colors(&self, out: &mut Vec<[f32; 3]>) {
        out.clear();
        if self.garland_palette == GarlandPalette::CustomPair {
            let n = (self.custom_palette_count as usize).clamp(1, MAX_CUSTOM_PALETTE_COLORS);
            out.extend_from_slice(&self.custom_palette_colors[..n]);
        } else {
            out.extend_from_slice(self.base_palette_slice());
        }
        if !self.custom_light_enabled {
            return;
        }
        let m = self.custom_light_mix.clamp(0.0, 1.0);
        let c = self.custom_light_color;
        for p in out.iter_mut() {
            p[0] = p[0] * (1.0 - m) + c[0] * m;
            p[1] = p[1] * (1.0 - m) + c[1] * m;
            p[2] = p[2] * (1.0 - m) + c[2] * m;
        }
    }

    pub fn effective_light_tint(&self) -> [f32; 3] {
        if self.custom_light_enabled {
            self.custom_light_color
        } else if self.garland_palette == GarlandPalette::CustomPair {
            let n = (self.custom_palette_count as usize).clamp(1, MAX_CUSTOM_PALETTE_COLORS);
            let mut sum = [0.0f32; 3];
            for c in &self.custom_palette_colors[..n] {
                sum[0] += c[0];
                sum[1] += c[1];
                sum[2] += c[2];
            }
            let denom = n as f32;
            [sum[0] / denom, sum[1] / denom, sum[2] / denom]
        } else {
            let cols = self.base_palette_slice();
            let mut sum = [0.0f32; 3];
            for c in cols {
                sum[0] += c[0];
                sum[1] += c[1];
                sum[2] += c[2];
            }
            let n = cols.len().max(1) as f32;
            [sum[0] / n, sum[1] / n, sum[2] / n]
        }
    }
}

/// Detects portable mode when `portable.txt` or `AmbientDesk_Data/` sits next to the executable.
pub fn portable_data_dir() -> Option<PathBuf> {
    let exe_dir = std::env::current_exe().ok()?.parent()?.to_path_buf();
    let data = exe_dir.join("AmbientDesk_Data");
    if data.is_dir() || exe_dir.join("portable.txt").is_file() {
        Some(data)
    } else {
        None
    }
}

pub fn is_portable_mode() -> bool {
    portable_data_dir().is_some()
}

pub fn data_dir() -> PathBuf {
    if let Some(p) = portable_data_dir() {
        return p;
    }
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("AmbientDesk")
}

pub fn config_path() -> PathBuf {
    data_dir().join("config.json")
}

/// Copies legacy `%APPDATA%\WinterSnow_Rust` config & presets into `%APPDATA%\AmbientDesk`
/// once on first launch after rebranding, leaving the original folder untouched.
fn migrate_legacy_appdata_if_needed() {
    if is_portable_mode() {
        return;
    }
    let new_dir = data_dir();
    let new_cfg = new_dir.join("config.json");
    if new_cfg.exists() {
        return;
    }
    let Some(appdata) = std::env::var_os("APPDATA").map(PathBuf::from) else {
        return;
    };
    let old_dir = appdata.join("WinterSnow_Rust");
    let old_cfg = old_dir.join("config.json");
    if !old_cfg.exists() {
        return;
    }
    if fs::create_dir_all(&new_dir).is_err() {
        return;
    }
    let _ = fs::copy(&old_cfg, &new_cfg);
    let old_profiles = old_dir.join("profiles");
    let new_profiles = new_dir.join("profiles");
    if let Ok(entries) = fs::read_dir(&old_profiles) {
        let _ = fs::create_dir_all(&new_profiles);
        for entry in entries.flatten() {
            let src = entry.path();
            if src.extension().is_some_and(|e| e == "json") {
                if let Some(name) = src.file_name() {
                    let dst = new_profiles.join(name);
                    if !dst.exists() {
                        let _ = fs::copy(&src, &dst);
                    }
                }
            }
        }
    }
}

pub fn profiles_dir() -> PathBuf {
    config_path()
        .parent()
        .map(|p| p.join("profiles"))
        .unwrap_or_else(|| PathBuf::from("profiles"))
}

pub fn sanitize_profile_name(raw: &str) -> String {
    let cleaned: String = raw
        .trim()
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            _ if c.is_control() => '_',
            _ => c,
        })
        .collect();
    let trimmed = cleaned.trim().trim_matches('.').trim();
    if trimmed.is_empty() {
        "Новый профиль".to_string()
    } else {
        trimmed.chars().take(48).collect()
    }
}

pub fn profile_path(name: &str) -> PathBuf {
    let safe = sanitize_profile_name(name);
    profiles_dir().join(format!("{safe}.json"))
}

pub fn list_profiles() -> Vec<String> {
    let dir = profiles_dir();
    let mut out = Vec::new();
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.extension().is_some_and(|e| e == "json") {
                if let Some(stem) = p.file_stem().and_then(|s| s.to_str()) {
                    out.push(stem.to_string());
                }
            }
        }
    }
    out.sort_by_key(|a| a.to_lowercase());
    out
}

pub fn save_profile(name: &str, settings: &Settings) -> Result<String, String> {
    let safe = sanitize_profile_name(name);
    let path = profile_path(&safe);
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| format!("Не удалось создать папку профилей: {e}"))?;
    }
    let mut copy = settings.clone();
    copy.active_profile = safe.clone();
    let json = serde_json::to_string_pretty(&copy)
        .map_err(|e| format!("Ошибка сериализации: {e}"))?;
    write_atomic(&path, &json).map_err(|e| format!("Ошибка записи профиля: {e}"))?;
    Ok(safe)
}

/// Writes beside the target and swaps it in, so a crash mid-write leaves the old file intact.
fn write_atomic(path: &std::path::Path, data: &str) -> std::io::Result<()> {
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, data)?;
    fs::rename(&tmp, path)
}

/// Deserializes settings JSON with backward compatibility: legacy configs/profiles
/// created before independent condensation parameters inherit their condensation look
/// from the original shared `frost_*` fields when `cond_*` keys are missing.
pub fn parse_settings_json(raw: &str) -> Result<Settings, String> {
    let mut s: Settings = serde_json::from_str(raw).map_err(|e| format!("{e}"))?;
    if let Ok(serde_json::Value::Object(map)) = serde_json::from_str::<serde_json::Value>(raw) {
        if !map.contains_key("cond_width") && map.contains_key("frost_width") {
            let mult = if s.frost_mode == FrostMode::Condensation {
                1.35
            } else {
                1.20
            };
            s.cond_width = (s.frost_width * mult).clamp(0.06, 0.75);
        }
        if !map.contains_key("cond_opacity") && map.contains_key("frost_opacity") {
            let mult = if s.frost_mode == FrostMode::Both {
                0.78
            } else {
                1.0
            };
            s.cond_opacity = (s.frost_opacity * mult).clamp(0.0, 1.0);
        }
        if !map.contains_key("cond_blur") && map.contains_key("frost_blur") {
            s.cond_blur = s.frost_blur.clamp(0.0, 1.5);
        }
        if !map.contains_key("cond_refract") && map.contains_key("frost_refract") {
            s.cond_refract = s.frost_refract.clamp(0.0, 1.5);
        }
        if !map.contains_key("cond_light_response") && map.contains_key("frost_light_response") {
            s.cond_light_response = (s.frost_light_response * 0.85).clamp(0.0, 1.5);
        }
        if !map.contains_key("custom_palette_colors") {
            s.custom_palette_colors[0] = s.custom_palette_a;
            s.custom_palette_colors[1] = s.custom_palette_b;
        }
        if !map.contains_key("custom_palette_count") && map.contains_key("custom_palette_two_colors") {
            s.custom_palette_count = if s.custom_palette_two_colors { 2 } else { 1 };
        }
    }
    s.sanitize();
    Ok(s)
}

pub fn load_profile(name: &str) -> Result<Settings, String> {
    let path = profile_path(name);
    let raw = fs::read_to_string(&path).map_err(|e| format!("Не удалось прочитать профиль: {e}"))?;
    parse_settings_json(&raw).map_err(|e| format!("Повреждённый JSON профиля: {e}"))
}

pub fn delete_profile(name: &str) -> Result<(), String> {
    let path = profile_path(name);
    if path.exists() {
        fs::remove_file(path).map_err(|e| format!("Не удалось удалить профиль: {e}"))?;
    }
    Ok(())
}

pub fn export_settings_file(path: &std::path::Path, settings: &Settings) -> Result<(), String> {
    // A shared file must not identify this PC: the tree path holds the user name.
    let mut copy = settings.clone();
    copy.tree_custom_path.clear();
    copy.weather_city.clear();
    copy.target_monitor_id.clear();
    let json = serde_json::to_string_pretty(&copy)
        .map_err(|e| format!("Ошибка сериализации JSON: {e}"))?;
    fs::write(path, json).map_err(|e| format!("Ошибка записи файла: {e}"))
}

pub fn import_settings_file(path: &std::path::Path) -> Result<Settings, String> {
    let raw = fs::read_to_string(path).map_err(|e| format!("Не удалось открыть файл: {e}"))?;
    let mut s =
        parse_settings_json(&raw).map_err(|e| format!("Некорректный JSON настроек: {e}"))?;
    // Someone else's file must not open paths on this PC (a \\host\share path leaks
    // Windows credentials) or switch on network and audio features.
    s.tree_custom_path.clear();
    s.weather_city.clear();
    s.weather_sync_enabled = false;
    s.audio_react_enabled = false;
    Ok(s)
}

impl Settings {
    /// Brand-new launch state when no config exists on disk yet: all visual effects and desktop
    /// capture start OFF so the settings window opens immediately even on low-end 2C/4GB laptops,
    /// letting the user pick a starter mode or enable layers one by one.
    pub fn clean_first_launch() -> Self {
        Self {
            snow_enabled: false,
            garland_enabled: false,
            frost_mode: FrostMode::Off,
            tree_enabled: false,
            accumulate: false,
            snow_window_ledges: false,
            desktop_blend_enabled: false,
            welcome_dismissed: false,
            ..Self::default()
        }
    }

    /// Applies the full cozy winter atmosphere while preserving local UI theme, hotkeys, and
    /// monitor layout.
    pub fn apply_standard_preset(&mut self) {
        let def = Self::default();
        self.snow_enabled = true;
        self.snow_amount = def.snow_amount;
        self.garland_enabled = true;
        self.frost_mode = def.frost_mode;
        self.tree_enabled = true;
        self.accumulate = true;
        self.snow_window_ledges = true;
        self.desktop_blend_enabled = true;
        self.render_quality = RenderQuality::Balanced;
        self.physics_detail = PhysicsDetail::Detailed;
        self.target_fps = 60;
        self.welcome_dismissed = true;
    }

    /// Applies a lightweight low-overhead configuration tuned for integrated low-power GPUs
    /// (e.g. Intel UHD 600 / Celeron / 4 GB RAM): 30 FPS, Performance 1/4 buffers, simple physics,
    /// moderate snow, and no desktop capture or frost blur.
    pub fn apply_low_end_preset(&mut self) {
        self.snow_enabled = true;
        self.snow_amount = 450;
        self.garland_enabled = false;
        self.frost_mode = FrostMode::Off;
        self.tree_enabled = false;
        self.accumulate = false;
        self.snow_window_ledges = false;
        self.desktop_blend_enabled = false;
        self.audio_react_enabled = false;
        self.render_quality = RenderQuality::Performance;
        self.physics_detail = PhysicsDetail::Standard;
        self.target_fps = 30;
        self.welcome_dismissed = true;
    }

    /// Clamps numbers read from disk to the ranges the sliders allow: config and profile
    /// files get edited by hand and shared, and the renderer trusts these values.
    pub fn sanitize(&mut self) {
        self.target_fps = self.target_fps.clamp(24, 144);
        self.snow_amount = self.snow_amount.min(6000);
        for (v, lo, hi) in [
            (&mut self.secondary_monitor_scale, 0.25, 1.20),
            (&mut self.audio_react_sensitivity, 0.10, 1.50),
            (&mut self.audio_beat_threshold, 0.15, 0.90),
            (&mut self.time_of_day_strength, 0.0, 1.0),
            (&mut self.weather_strength, 0.0, 1.0),
            (&mut self.mouse_radius, 40.0, 420.0),
            (&mut self.snow_speed, 0.2, 3.0),
            (&mut self.wind, -160.0, 160.0),
            (&mut self.wind_z, -1.0, 1.0),
            (&mut self.wind_z_radial, 0.0, 1.5),
            (&mut self.wind_z_center_x, 0.10, 0.90),
            (&mut self.wind_z_center_y, 0.10, 0.90),
            (&mut self.wind_wander_strength, 0.0, 1.5),
            (&mut self.wind_wander_speed, 0.2, 2.0),
            (&mut self.wind_depth_shear, 0.0, 1.0),
            (&mut self.turbulence, 0.0, 120.0),
            (&mut self.wind_gust_strength, 0.0, 2.0),
            (&mut self.wind_updraft_strength, 0.0, 2.0),
            (&mut self.snow_vortex_strength, 0.1, 2.0),
            (&mut self.snow_vortex_frequency, 0.2, 2.0),
            (&mut self.snow_squall_strength, 0.1, 2.0),
            (&mut self.snow_thermal_strength, 0.0, 2.0),
            (&mut self.depth_scale, 0.40, 2.20),
            (&mut self.depth_blur, 0.0, 12.0),
            (&mut self.bokeh_ring_strength, 0.0, 1.0),
            (&mut self.bokeh_chromatic_fringe, 0.0, 1.0),
            (&mut self.motion_blur, 0.0, 2.5),
            (&mut self.snow_ice_core, 0.0, 1.0),
            (&mut self.snow_crystal_twinkle, 0.0, 1.0),
            (&mut self.snow_opacity, 0.05, 1.0),
            (&mut self.garland_density, 0.40, 2.0),
            (&mut self.garland_bulb_scale, 0.50, 2.20),
            (&mut self.garland_sag, 0.0, 2.0),
            (&mut self.garland_wire_twist_density, 0.50, 2.0),
            (&mut self.garland_icicle_randomness, 0.0, 1.0),
            (&mut self.garland_anim_speed, 0.15, 3.0),
            (&mut self.garland_wind_sway, 0.0, 1.5),
            (&mut self.glow_scale, 0.30, 2.0),
            (&mut self.scene_glow, 0.0, 1.5),
            (&mut self.halo_opacity, 0.0, 1.0),
            (&mut self.lens_flare_strength, 0.0, 1.5),
            (&mut self.lens_flare_scale, 0.40, 2.4),
            (&mut self.lens_flare_angle, -180.0, 180.0),
            (&mut self.lens_flare_sharpness, 0.15, 1.5),
            (&mut self.lens_flare_chroma, 0.0, 1.5),
            (&mut self.lens_flare_ghosts, 0.0, 1.5),
            (&mut self.lens_flare_shimmer, 0.0, 1.0),
            (&mut self.lens_flare_threshold, 0.0, 0.85),
            (&mut self.cursor_light_radius, 60.0, 380.0),
            (&mut self.cursor_light_strength, 0.10, 1.5),
            (&mut self.custom_light_mix, 0.0, 1.0),
            (&mut self.scene_tint_strength, 0.0, 1.0),
            (&mut self.snow_light_reactivity, 0.0, 1.5),
            (&mut self.snow_screen_light_strength, 0.0, 1.5),
            (&mut self.snow_screen_light_threshold, 0.10, 0.92),
            (&mut self.snow_shadow_darken, 0.0, 0.92),
            (&mut self.snow_shadow_fade, 0.0, 1.0),
            (&mut self.frost_crystal_scale, 0.50, 2.0),
            (&mut self.frost_width, 0.06, 0.50),
            (&mut self.frost_opacity, 0.0, 1.0),
            (&mut self.frost_blur, 0.0, 1.5),
            (&mut self.frost_refract, 0.0, 1.5),
            (&mut self.frost_crystal_detail, 0.10, 1.0),
            (&mut self.frost_light_response, 0.0, 1.5),
            (&mut self.frost_prism_strength, 0.0, 1.5),
            (&mut self.cond_drop_scale, 0.45, 1.80),
            (&mut self.cond_glare_strength, 0.0, 1.50),
            (&mut self.cond_width, 0.06, 0.75),
            (&mut self.cond_opacity, 0.0, 1.0),
            (&mut self.cond_blur, 0.0, 1.5),
            (&mut self.cond_refract, 0.0, 1.5),
            (&mut self.cond_beads, 0.0, 1.5),
            (&mut self.cond_light_response, 0.0, 1.5),
            (&mut self.frost_drips_amount, 0.0, 1.5),
            (&mut self.frost_brush_radius, 20.0, 220.0),
            (&mut self.frost_regrow_speed, 0.0, 0.60),
            (&mut self.tree_opacity, 0.10, 1.0),
            (&mut self.tree_width, 40.0, 1920.0),
            (&mut self.tree_height, 40.0, 1920.0),
        ] {
            *v = v.clamp(lo, hi);
        }
        for c in &mut self.custom_light_color {
            *c = c.clamp(0.0, 1.0);
        }
        for c in &mut self.garland_wire_color {
            *c = c.clamp(0.0, 1.0);
        }
        for (rgb, fallback) in [
            (&mut self.ui_custom_bg, [0.09, 0.08, 0.13]),
            (&mut self.ui_custom_surface, [0.13, 0.12, 0.18]),
            (&mut self.ui_custom_accent, [0.66, 0.48, 0.98]),
        ] {
            for i in 0..3 {
                rgb[i] = if rgb[i].is_finite() {
                    rgb[i].clamp(0.0, 1.0)
                } else {
                    fallback[i]
                };
            }
        }
        for slot in &mut self.custom_palette_colors {
            for c in slot {
                *c = c.clamp(0.0, 1.0);
            }
        }
        self.custom_palette_count = self
            .custom_palette_count
            .clamp(1, MAX_CUSTOM_PALETTE_COLORS as u32);
        self.custom_palette_a = self.custom_palette_colors[0];
        self.custom_palette_b = self.custom_palette_colors[1];
        self.custom_palette_two_colors = self.custom_palette_count >= 2;
        self.garland_icicle_min_bulbs = self.garland_icicle_min_bulbs.clamp(1, 12);
        self.garland_icicle_max_bulbs = self
            .garland_icicle_max_bulbs
            .clamp(self.garland_icicle_min_bulbs, 14);
        self.idle_freeze_delay_sec = self.idle_freeze_delay_sec.clamp(10, 900);
        self.idle_freeze_duration_sec = self.idle_freeze_duration_sec.clamp(10, 180);
        self.tree_x = self.tree_x.map(|v| v.clamp(-20000.0, 20000.0));
        self.tree_y = self.tree_y.map(|v| v.clamp(-20000.0, 20000.0));
    }

    /// Applies a saved or imported atmosphere profile while keeping local workstation
    /// monitor layout, capture/OBS mode, performance limits, taskbar adaptation, UI theme,
    /// and global hotkey bindings intact.
    pub fn apply_profile_atmosphere(&mut self, imported: Settings, profile_name: String) {
        let target_fps = self.target_fps;
        let always_on_top_ui = self.always_on_top_ui;
        let ui_theme = self.ui_theme;
        let ui_custom_bg = self.ui_custom_bg;
        let ui_custom_surface = self.ui_custom_surface;
        let ui_custom_accent = self.ui_custom_accent;
        let ui_custom_surface_auto = self.ui_custom_surface_auto;
        let welcome_dismissed = self.welcome_dismissed;
        let overlay_layer_mode = self.overlay_layer_mode;
        let render_quality = self.render_quality;
        let physics_detail = self.physics_detail;
        let auto_pause_fullscreen = self.auto_pause_fullscreen;
        let safe_gaming_overlay = self.safe_gaming_overlay;
        let check_updates_on_startup = self.check_updates_on_startup;
        let monitor_mode = self.monitor_mode;
        let target_monitor_id = self.target_monitor_id.clone();
        let secondary_monitor_scale = self.secondary_monitor_scale;
        let avoid_taskbar = self.avoid_taskbar;
        let drift_taskbar_mode = self.drift_taskbar_mode;
        let desktop_blend_enabled = self.desktop_blend_enabled;
        let allow_capture = self.allow_capture;
        let freeze_backdrop_for_capture = self.freeze_backdrop_for_capture;
        let hotkeys_enabled = self.hotkeys_enabled;
        let hotkey_toggle_snow = self.hotkey_toggle_snow.clone();
        let hotkey_toggle_frost = self.hotkey_toggle_frost.clone();
        let hotkey_melt_snow = self.hotkey_melt_snow.clone();
        let hotkey_next_profile = self.hotkey_next_profile.clone();

        *self = imported;
        self.sanitize();
        self.target_fps = target_fps;
        self.always_on_top_ui = always_on_top_ui;
        self.ui_theme = ui_theme;
        self.ui_custom_bg = ui_custom_bg;
        self.ui_custom_surface = ui_custom_surface;
        self.ui_custom_accent = ui_custom_accent;
        self.ui_custom_surface_auto = ui_custom_surface_auto;
        self.welcome_dismissed = welcome_dismissed;
        self.overlay_layer_mode = overlay_layer_mode;
        self.render_quality = render_quality;
        self.physics_detail = physics_detail;
        self.auto_pause_fullscreen = auto_pause_fullscreen;
        self.safe_gaming_overlay = safe_gaming_overlay;
        self.check_updates_on_startup = check_updates_on_startup;
        self.monitor_mode = monitor_mode;
        self.target_monitor_id = target_monitor_id;
        self.secondary_monitor_scale = secondary_monitor_scale;
        self.avoid_taskbar = avoid_taskbar;
        self.drift_taskbar_mode = drift_taskbar_mode;
        self.desktop_blend_enabled = desktop_blend_enabled;
        self.allow_capture = allow_capture;
        self.freeze_backdrop_for_capture = freeze_backdrop_for_capture;
        self.hotkeys_enabled = hotkeys_enabled;
        self.hotkey_toggle_snow = hotkey_toggle_snow;
        self.hotkey_toggle_frost = hotkey_toggle_frost;
        self.hotkey_melt_snow = hotkey_melt_snow;
        self.hotkey_next_profile = hotkey_next_profile;
        self.active_profile = profile_name;
    }
}

/// Returns the settings plus a notice for the user when the saved file could not be read.
pub fn load_settings() -> (Settings, Option<String>) {
    migrate_legacy_appdata_if_needed();
    load_settings_from(&config_path())
}

fn load_settings_from(path: &std::path::Path) -> (Settings, Option<String>) {
    let parsed = match fs::read_to_string(path) {
        Ok(raw) => parse_settings_json(&raw),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return (Settings::clean_first_launch(), None);
        }
        Err(e) => Err(e.to_string()),
    };
    match parsed {
        Ok(s) => (s, None),
        Err(e) => {
            // Move the unreadable file aside: the next save would overwrite it with defaults.
            let bad = path.with_extension("bad.json");
            let _ = fs::rename(path, &bad);
            let bad_name = bad.file_name().unwrap_or_default().to_string_lossy();
            (
                Settings::default(),
                Some(format!(
                    "Файл настроек не прочитан ({e}). Он сохранён как {bad_name}, загружены настройки по умолчанию"
                )),
            )
        }
    }
}

pub fn save_settings(settings: &Settings) {
    let path = config_path();
    if let Some(dir) = path.parent() {
        let _ = fs::create_dir_all(dir);
    }
    if let Ok(json) = serde_json::to_string_pretty(settings) {
        let _ = write_atomic(&path, &json);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_profile_strips_path_chars() {
        assert_eq!(sanitize_profile_name("../evil:name?*"), "_evil_name__");
        assert_eq!(sanitize_profile_name(".."), "Новый профиль");
        assert_eq!(sanitize_profile_name("   "), "Новый профиль");
        assert_eq!(sanitize_profile_name("Уютный вечер"), "Уютный вечер");
    }

    #[test]
    fn apply_profile_preserves_monitors_and_hotkeys() {
        let mut local = Settings::default();
        local.monitor_mode = MonitorMode::All;
        local.target_monitor_id = "\\\\.\\DISPLAY2".to_string();
        local.secondary_monitor_scale = 0.55;
        local.hotkey_toggle_snow = "F9".to_string();

        let mut incoming = Settings::default();
        incoming.snow_amount = 1234;
        incoming.monitor_mode = MonitorMode::Primary;
        incoming.hotkey_toggle_snow = "Ctrl+Alt+X".to_string();

        local.ui_theme = UiTheme::WinterMorning;
        local.apply_profile_atmosphere(incoming, "Зима".to_string());
        assert_eq!(local.ui_theme, UiTheme::WinterMorning);
        assert_eq!(local.snow_amount, 1234);
        assert_eq!(local.active_profile, "Зима");
        assert_eq!(local.monitor_mode, MonitorMode::All);
        assert_eq!(local.target_monitor_id, "\\\\.\\DISPLAY2");
        assert_eq!(local.hotkey_toggle_snow, "F9");
    }

    #[test]
    fn frost_mode_parts_and_legacy_condensation_migration() {
        assert_eq!(FrostMode::from_parts(false, false), FrostMode::Off);
        assert_eq!(FrostMode::from_parts(true, false), FrostMode::Frost);
        assert_eq!(FrostMode::from_parts(false, true), FrostMode::Condensation);
        assert_eq!(FrostMode::from_parts(true, true), FrostMode::Both);
        assert!(FrostMode::Both.has_frost() && FrostMode::Both.has_condensation());
        assert!(FrostMode::Frost.has_frost() && !FrostMode::Frost.has_condensation());
        assert!(!FrostMode::Condensation.has_frost() && FrostMode::Condensation.has_condensation());

        let legacy_json = r#"{
            "frost_mode": "condensation",
            "frost_width": 0.30,
            "frost_opacity": 0.44,
            "frost_blur": 1.15,
            "frost_refract": 0.90
        }"#;
        let parsed = parse_settings_json(legacy_json).expect("legacy json parses");
        assert_eq!(parsed.frost_mode, FrostMode::Condensation);
        assert!((parsed.cond_opacity - 0.44).abs() < 1e-4);
        assert!((parsed.cond_blur - 1.15).abs() < 1e-4);
        assert!((parsed.cond_refract - 0.90).abs() < 1e-4);
        assert!(parsed.cond_width > 0.35);

        let modern_json = r#"{
            "frost_mode": "both",
            "frost_opacity": 0.85,
            "cond_opacity": 0.22,
            "cond_width": 0.48
        }"#;
        let modern = parse_settings_json(modern_json).expect("modern json parses");
        assert!((modern.frost_opacity - 0.85).abs() < 1e-4);
        assert!((modern.cond_opacity - 0.22).abs() < 1e-4);
        assert!((modern.cond_width - 0.48).abs() < 1e-4);
    }

    fn temp_test_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("wsr_{tag}_{}", std::process::id()));
        fs::create_dir_all(&dir).expect("temp dir");
        dir
    }

    #[test]
    fn unreadable_config_is_moved_aside_not_overwritten() {
        let dir = temp_test_dir("cfg");
        let path = dir.join("config.json");
        fs::write(&path, r#"{ "snow_amount": 77, "frost_mode": "no-such-mode" }"#).unwrap();

        let (loaded, notice) = load_settings_from(&path);
        assert!(notice.is_some());
        assert_eq!(loaded.snow_amount, Settings::default().snow_amount);
        assert!(!path.exists());
        assert!(dir.join("config.bad.json").exists());

        let (fresh, no_file_notice) = load_settings_from(&path);
        assert!(no_file_notice.is_none());
        assert!(!fresh.snow_enabled);
        assert!(!fresh.garland_enabled);
        assert_eq!(fresh.frost_mode, FrostMode::Off);
        assert!(!fresh.tree_enabled);
        assert!(!fresh.desktop_blend_enabled);
        assert!(!fresh.welcome_dismissed);

        let mut low = fresh.clone();
        low.apply_low_end_preset();
        assert!(low.snow_enabled);
        assert_eq!(low.snow_amount, 450);
        assert_eq!(low.target_fps, 30);
        assert_eq!(low.render_quality, RenderQuality::Performance);
        assert_eq!(low.physics_detail, PhysicsDetail::Standard);
        assert!(!low.desktop_blend_enabled);
        assert!(low.welcome_dismissed);

        let mut std_s = fresh;
        std_s.apply_standard_preset();
        assert!(std_s.snow_enabled);
        assert!(std_s.garland_enabled);
        assert_eq!(std_s.frost_mode, FrostMode::Both);
        assert!(std_s.desktop_blend_enabled);
        assert!(std_s.welcome_dismissed);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn disk_values_are_clamped_and_imports_drop_private_fields() {
        let wild = parse_settings_json(
            r#"{ "garland_density": 1e9, "depth_scale": 1e30, "snow_amount": 4000000000, "target_fps": 0 }"#,
        )
        .expect("parses");
        assert_eq!(wild.garland_density, 2.0);
        assert_eq!(wild.depth_scale, 2.20);
        assert_eq!(wild.snow_amount, 6000);
        assert_eq!(wild.target_fps, 24);

        let dir = temp_test_dir("imp");
        let path = dir.join("shared.json");
        fs::write(
            &path,
            r#"{ "tree_custom_path": "\\\\host\\share\\x.png", "weather_sync_enabled": true,
                 "weather_city": "Somewhere", "audio_react_enabled": true, "snow_amount": 555 }"#,
        )
        .unwrap();
        let imported = import_settings_file(&path).expect("imports");
        assert_eq!(imported.snow_amount, 555);
        assert!(imported.tree_custom_path.is_empty());
        assert!(imported.weather_city.is_empty());
        assert!(!imported.weather_sync_enabled && !imported.audio_react_enabled);

        let mut mine = Settings::default();
        mine.tree_custom_path = r"C:\Users\me\tree.png".to_string();
        mine.weather_city = "Home".to_string();
        let out = dir.join("out.json");
        export_settings_file(&out, &mine).expect("exports");
        let exported = fs::read_to_string(&out).unwrap();
        assert!(!exported.contains("tree.png") && !exported.contains("Home"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn wind_gusts_and_sway_sanitize_and_legacy_defaults() {
        let legacy = parse_settings_json(r#"{ "wind": -40.0, "turbulence": 55.0 }"#).unwrap();
        assert!(legacy.wind_gusts_enabled);
        assert!((legacy.wind_gust_strength - 1.0).abs() < 1e-4);
        assert!((legacy.wind_updraft_strength - 0.85).abs() < 1e-4);
        assert!((legacy.garland_wind_sway - 0.55).abs() < 1e-4);

        let clamped = parse_settings_json(
            r#"{ "wind_gust_strength": 9.5, "wind_updraft_strength": -3.0, "garland_wind_sway": 8.0 }"#,
        )
        .unwrap();
        assert_eq!(clamped.wind_gust_strength, 2.0);
        assert_eq!(clamped.wind_updraft_strength, 0.0);
        assert_eq!(clamped.garland_wind_sway, 1.5);
    }

    #[test]
    fn taskbar_settings_defaults_serialization_and_profile_preserve() {
        let legacy = parse_settings_json(r#"{ "accumulate": true }"#).unwrap();
        assert!(legacy.avoid_taskbar);
        assert_eq!(legacy.drift_taskbar_mode, DriftTaskbarMode::AboveTaskbar);
        assert_eq!(legacy.overlay_layer_mode, OverlayLayerMode::AlwaysOnTop);

        let over = parse_settings_json(
            r#"{ "avoid_taskbar": false, "drift_taskbar_mode": "over-taskbar", "overlay_layer_mode": "desktop-only" }"#,
        )
        .unwrap();
        assert!(!over.avoid_taskbar);
        assert_eq!(over.drift_taskbar_mode, DriftTaskbarMode::OverTaskbar);
        assert_eq!(over.overlay_layer_mode, OverlayLayerMode::DesktopOnly);

        let mut local = Settings::default();
        local.avoid_taskbar = false;
        local.drift_taskbar_mode = DriftTaskbarMode::OverTaskbar;
        local.overlay_layer_mode = OverlayLayerMode::DesktopOnly;
        let incoming = Settings::default();
        local.apply_profile_atmosphere(incoming, "Тест".to_string());
        assert!(!local.avoid_taskbar);
        assert_eq!(local.drift_taskbar_mode, DriftTaskbarMode::OverTaskbar);
        assert_eq!(local.overlay_layer_mode, OverlayLayerMode::DesktopOnly);
    }

    #[test]
    fn lighting_lens_flares_volume_and_custom_pair_defaults_and_clamping() {
        let legacy = parse_settings_json(r#"{ "garland_style": "vintage" }"#).unwrap();
        assert!(legacy.garland_bulb_3d_volume);
        assert!(legacy.garland_pendulum_tilt);
        assert!(legacy.garland_cursor_react);
        assert_eq!(legacy.garland_wire_style, WireStyle::Normal);
        assert_eq!(legacy.garland_wire_material, WireMaterial::Black);
        assert_eq!(legacy.lens_flare_style, LensFlareStyle::Star4);
        assert!(!legacy.cursor_light_enabled);

        let tube = parse_settings_json(
            r#"{ "garland_style": "neon-tube", "garland_wire_material": "translucent" }"#,
        )
        .unwrap();
        assert_eq!(tube.garland_style, GarlandStyle::NeonTube);
        assert_eq!(tube.garland_wire_material, WireMaterial::Translucent);

        let strip = parse_settings_json(
            r#"{ "garland_style": "led-strip", "garland_wire_material": "micro-leads" }"#,
        )
        .unwrap();
        assert_eq!(strip.garland_style, GarlandStyle::LedStrip);
        assert_eq!(strip.garland_wire_material, WireMaterial::MicroLeads);

        let custom = parse_settings_json(
            r#"{
                "garland_style": "crystal",
                "garland_mode": "aurora",
                "garland_palette": "custom-pair",
                "garland_wire_style": "hidden",
                "garland_bulb_3d_volume": false,
                "garland_bulb_scale": 9.0,
                "garland_anim_speed": 0.01,
                "lens_flare_style": "anamorphic",
                "lens_flare_strength": 8.0,
                "lens_flare_angle": 270.0,
                "custom_palette_a": [1.5, -0.2, 0.5],
                "custom_palette_two_colors": false
            }"#,
        )
        .unwrap();
        assert_eq!(custom.garland_style, GarlandStyle::Crystal);
        assert_eq!(custom.garland_mode, GarlandMode::Aurora);
        assert_eq!(custom.garland_wire_style, WireStyle::Hidden);
        assert!(!custom.garland_bulb_3d_volume);
        assert_eq!(custom.garland_bulb_scale, 2.20);
        assert_eq!(custom.garland_anim_speed, 0.15);
        assert_eq!(custom.lens_flare_style, LensFlareStyle::Anamorphic);
        assert_eq!(custom.lens_flare_strength, 1.5);
        assert_eq!(custom.lens_flare_angle, 180.0);
        assert_eq!(custom.custom_palette_a, [1.0, 0.0, 0.5]);

        let mut pal = Vec::new();
        custom.fill_palette_colors(&mut pal);
        assert_eq!(pal, vec![[1.0, 0.0, 0.5]]);
    }

    #[test]
    fn snow_optics_motion_volume_and_braided_wire_defaults_and_clamping() {
        let legacy = parse_settings_json(r#"{ "flake_shape": "natural" }"#).unwrap();
        assert_eq!(legacy.bokeh_shape, BokehShape::Circle);
        assert_eq!(legacy.focus_plane, FocusPlane::Mid);
        assert_eq!(legacy.motion_blur_style, MotionBlurStyle::NaturalShutter);
        assert!(legacy.bokeh_cats_eye);
        assert!(legacy.snow_3d_volume);
        assert!(legacy.snow_natural_mix);
        assert!(legacy.snow_air_perspective);
        assert!(legacy.garland_wire_braided);
        assert!((legacy.garland_wire_twist_density - 1.0).abs() < 1e-4);
        assert!((legacy.snow_ice_core - 0.62).abs() < 1e-4);
        assert!((legacy.snow_crystal_twinkle - 0.60).abs() < 1e-4);

        let parsed = parse_settings_json(
            r#"{
                "bokeh_shape": "hexagon",
                "focus_plane": "near",
                "bokeh_ring_strength": 5.0,
                "bokeh_chromatic_fringe": -2.0,
                "bokeh_cats_eye": false,
                "motion_blur_style": "blizzard-streaks",
                "snow_3d_volume": false,
                "snow_natural_mix": false,
                "snow_ice_core": 2.5,
                "snow_air_perspective": false,
                "snow_crystal_twinkle": -0.4,
                "garland_wire_braided": false,
                "garland_wire_twist_density": 9.0
            }"#,
        )
        .unwrap();
        assert_eq!(parsed.bokeh_shape, BokehShape::Hexagon);
        assert_eq!(parsed.focus_plane, FocusPlane::Near);
        assert_eq!(parsed.bokeh_ring_strength, 1.0);
        assert_eq!(parsed.bokeh_chromatic_fringe, 0.0);
        assert!(!parsed.bokeh_cats_eye);
        assert_eq!(parsed.motion_blur_style, MotionBlurStyle::BlizzardStreaks);
        assert!(!parsed.snow_3d_volume);
        assert!(!parsed.snow_natural_mix);
        assert_eq!(parsed.snow_ice_core, 1.0);
        assert!(!parsed.snow_air_perspective);
        assert_eq!(parsed.snow_crystal_twinkle, 0.0);
        assert!(!parsed.garland_wire_braided);
        assert_eq!(parsed.garland_wire_twist_density, 2.0);
    }

    #[test]
    fn dynamic_wind_vortex_squall_and_cursor_modes_defaults_and_clamping() {
        let legacy = parse_settings_json(r#"{ "wind": 20.0 }"#).unwrap();
        assert_eq!(legacy.cursor_snow_mode, CursorSnowMode::Repel);
        assert!(legacy.cursor_click_shockwave);
        assert!(legacy.cursor_drift_brush);
        assert!(legacy.wind_wander_enabled);
        assert!(legacy.snow_vortices_enabled);
        assert!(legacy.snow_squalls_enabled);
        assert!(legacy.snow_calm_pockets_enabled);
        assert!(legacy.snow_thermal_updraft_enabled);

        let parsed = parse_settings_json(
            r#"{
                "cursor_snow_mode": "vortex",
                "cursor_click_shockwave": false,
                "cursor_drift_brush": false,
                "wind_wander_enabled": false,
                "wind_wander_strength": 9.0,
                "wind_wander_speed": 0.01,
                "wind_depth_shear": -0.5,
                "snow_vortices_enabled": false,
                "snow_vortex_strength": 5.0,
                "snow_vortex_frequency": 0.0,
                "snow_squalls_enabled": false,
                "snow_squall_strength": 4.2,
                "snow_calm_pockets_enabled": false,
                "snow_thermal_updraft_enabled": false,
                "snow_thermal_strength": 8.0
            }"#,
        )
        .unwrap();
        assert_eq!(parsed.cursor_snow_mode, CursorSnowMode::Vortex);
        assert!(!parsed.cursor_click_shockwave);
        assert!(!parsed.cursor_drift_brush);
        assert!(!parsed.wind_wander_enabled);
        assert_eq!(parsed.wind_wander_strength, 1.5);
        assert_eq!(parsed.wind_wander_speed, 0.2);
        assert_eq!(parsed.wind_depth_shear, 0.0);
        assert!(!parsed.snow_vortices_enabled);
        assert_eq!(parsed.snow_vortex_strength, 2.0);
        assert_eq!(parsed.snow_vortex_frequency, 0.2);
        assert!(!parsed.snow_squalls_enabled);
        assert_eq!(parsed.snow_squall_strength, 2.0);
        assert!(!parsed.snow_calm_pockets_enabled);
        assert!(!parsed.snow_thermal_updraft_enabled);
        assert_eq!(parsed.snow_thermal_strength, 2.0);
    }

    #[test]
    fn audio_reactivity_modes_and_toggles_defaults_and_parsing() {
        let legacy = parse_settings_json(r#"{ "audio_react_enabled": true }"#).unwrap();
        assert!(legacy.audio_react_enabled);
        assert_eq!(legacy.audio_react_mode, AudioReactMode::Rhythm);
        assert!(legacy.audio_agc_enabled);
        assert!(legacy.audio_react_garland);
        assert!(legacy.audio_react_snow);
        assert!(legacy.audio_react_sparkle);
        assert!(legacy.audio_react_stereo_wind);
        assert!(legacy.audio_react_glass);

        let parsed = parse_settings_json(
            r#"{
                "audio_react_mode": "spectrum",
                "audio_agc_enabled": false,
                "audio_react_garland": true,
                "audio_react_snow": false,
                "audio_react_sparkle": false,
                "audio_react_stereo_wind": false,
                "audio_react_glass": false
            }"#,
        )
        .unwrap();
        assert_eq!(parsed.audio_react_mode, AudioReactMode::Spectrum);
        assert!(!parsed.audio_agc_enabled);
        assert!(parsed.audio_react_garland);
        assert!(!parsed.audio_react_snow);
        assert!(!parsed.audio_react_sparkle);
        assert!(!parsed.audio_react_stereo_wind);
        assert!(!parsed.audio_react_glass);
        assert!((legacy.audio_beat_threshold - 0.50).abs() < 1e-4);
        assert_eq!(legacy.audio_eq_layout, AudioEqLayout::CenterSym);
        assert_eq!(legacy.audio_eq_color_mode, AudioEqColorMode::GarlandPalette);
        assert!(legacy.audio_eq_peak_hold);

        let eq = parse_settings_json(
            r#"{
                "audio_beat_threshold": 4.0,
                "audio_eq_layout": "stereo-split",
                "audio_eq_color_mode": "frequency-gradient",
                "audio_eq_peak_hold": false
            }"#,
        )
        .unwrap();
        assert_eq!(eq.audio_beat_threshold, 0.90);
        assert_eq!(eq.audio_eq_layout, AudioEqLayout::StereoSplit);
        assert_eq!(eq.audio_eq_color_mode, AudioEqColorMode::FrequencyGradient);
        assert!(!eq.audio_eq_peak_hold);
    }

    #[test]
    fn act1_custom_palette_up_to_six_wire_color_and_icicle_settings() {
        // Legacy 2-color config migrates cleanly into the 6-slot palette
        let legacy = parse_settings_json(
            r#"{
                "garland_palette": "custom-pair",
                "custom_palette_a": [0.9, 0.1, 0.2],
                "custom_palette_b": [0.1, 0.8, 0.4],
                "custom_palette_two_colors": true
            }"#,
        )
        .unwrap();
        assert_eq!(legacy.custom_palette_count, 2);
        let mut pal = Vec::new();
        legacy.fill_palette_colors(&mut pal);
        assert_eq!(pal, vec![[0.9, 0.1, 0.2], [0.1, 0.8, 0.4]]);

        // Full 6-color custom palette + custom wire color + icicle length bounds & clamping
        let modern = parse_settings_json(
            r#"{
                "garland_palette": "custom-pair",
                "custom_palette_count": 9,
                "custom_palette_colors": [
                    [1.2, 0.0, 0.0],
                    [0.0, 1.0, 0.0],
                    [0.0, 0.0, 1.0],
                    [1.0, 1.0, 0.0],
                    [1.0, 0.0, 1.0],
                    [-0.5, 1.0, 1.0]
                ],
                "garland_wire_custom_color_enabled": true,
                "garland_wire_color": [1.5, 0.4, -0.1],
                "garland_icicle_min_bulbs": 8,
                "garland_icicle_max_bulbs": 4,
                "garland_icicle_randomness": 2.5,
                "garland_icicle_seed": 777
            }"#,
        )
        .unwrap();
        assert_eq!(modern.custom_palette_count, 6);
        modern.fill_palette_colors(&mut pal);
        assert_eq!(pal.len(), 6);
        assert_eq!(pal[0], [1.0, 0.0, 0.0]);
        assert_eq!(pal[5], [0.0, 1.0, 1.0]);
        assert!(modern.garland_wire_custom_color_enabled);
        assert_eq!(modern.garland_wire_color, [1.0, 0.4, 0.0]);
        assert_eq!(modern.garland_icicle_min_bulbs, 8);
        assert_eq!(modern.garland_icicle_max_bulbs, 8);
        assert_eq!(modern.garland_icicle_randomness, 1.0);
        assert_eq!(modern.garland_icicle_seed, 777);
    }

    #[test]
    fn act3_frost_condensation_glare_and_snow_glass_layer_settings() {
        let def = Settings::default();
        assert_eq!(def.frost_pattern, FrostPattern::FernCrystals);
        assert_eq!(def.frost_blend_mode, FrostBlendMode::AdaptiveGlass);
        assert_eq!(def.cond_style, CondensationStyle::DewBeads);
        assert_eq!(def.snow_glass_layer, SnowGlassLayer::SplitByDepth);
        assert!((def.frost_crystal_scale - 1.0).abs() < 1e-4);
        assert!((def.cond_drop_scale - 1.0).abs() < 1e-4);
        assert!((def.cond_glare_strength - 0.65).abs() < 1e-4);
        assert!((def.lens_flare_sharpness - 0.60).abs() < 1e-4);
        assert!((def.lens_flare_chroma - 0.45).abs() < 1e-4);
        assert!((def.lens_flare_ghosts - 0.40).abs() < 1e-4);
        assert!((def.lens_flare_shimmer - 0.25).abs() < 1e-4);
        assert!((def.lens_flare_threshold - 0.25).abs() < 1e-4);

        let parsed = parse_settings_json(
            r#"{
                "frost_pattern": "ice-needles",
                "frost_blend_mode": "clear-ice-relief",
                "frost_crystal_scale": 5.0,
                "cond_style": "heavy-streams",
                "cond_drop_scale": 0.1,
                "cond_glare_strength": 3.0,
                "snow_glass_layer": "behind-glass",
                "glow_blend_mode": "overlay",
                "lens_flare_style": "cine-combo",
                "lens_flare_scale": 4.0,
                "lens_flare_angle": -135.0,
                "lens_flare_sharpness": 0.01,
                "lens_flare_chroma": 2.5,
                "lens_flare_ghosts": -1.0,
                "lens_flare_shimmer": 2.0,
                "lens_flare_threshold": 0.99
            }"#,
        )
        .unwrap();
        assert_eq!(parsed.frost_pattern, FrostPattern::IceNeedles);
        assert_eq!(parsed.frost_blend_mode, FrostBlendMode::ClearIceRelief);
        assert_eq!(parsed.frost_crystal_scale, 2.0);
        assert_eq!(parsed.cond_style, CondensationStyle::HeavyStreams);
        assert_eq!(parsed.cond_drop_scale, 0.45);
        assert_eq!(parsed.cond_glare_strength, 1.50);
        assert_eq!(parsed.snow_glass_layer, SnowGlassLayer::BehindGlass);
        assert_eq!(parsed.glow_blend_mode, GlowBlendMode::Overlay);
        assert_eq!(parsed.lens_flare_style, LensFlareStyle::CineCombo);
        assert_eq!(parsed.lens_flare_scale, 2.4);
        assert_eq!(parsed.lens_flare_angle, -135.0);
        assert_eq!(parsed.lens_flare_sharpness, 0.15);
        assert_eq!(parsed.lens_flare_chroma, 1.5);
        assert_eq!(parsed.lens_flare_ghosts, 0.0);
        assert_eq!(parsed.lens_flare_shimmer, 1.0);
        assert_eq!(parsed.lens_flare_threshold, 0.85);
    }

    #[test]
    fn act4_frontal_radial_z_wind_defaults_and_clamping() {
        let def = Settings::default();
        assert_eq!(def.wind_z, 0.0);
        assert!((def.wind_z_radial - 0.80).abs() < 1e-4);
        assert!((def.wind_z_center_x - 0.50).abs() < 1e-4);
        assert!((def.wind_z_center_y - 0.42).abs() < 1e-4);
        assert!(!def.wind_z_gusts_enabled);

        let clamped_hi = parse_settings_json(
            r#"{
                "wind_z": 4.2,
                "wind_z_radial": 9.0,
                "wind_z_center_x": 1.5,
                "wind_z_center_y": -0.3,
                "wind_z_gusts_enabled": true
            }"#,
        )
        .unwrap();
        assert_eq!(clamped_hi.wind_z, 1.0);
        assert_eq!(clamped_hi.wind_z_radial, 1.5);
        assert_eq!(clamped_hi.wind_z_center_x, 0.90);
        assert_eq!(clamped_hi.wind_z_center_y, 0.10);
        assert!(clamped_hi.wind_z_gusts_enabled);

        let clamped_lo = parse_settings_json(
            r#"{
                "wind_z": -3.5,
                "wind_z_radial": -0.5,
                "wind_z_center_x": 0.0,
                "wind_z_center_y": 2.0
            }"#,
        )
        .unwrap();
        assert_eq!(clamped_lo.wind_z, -1.0);
        assert_eq!(clamped_lo.wind_z_radial, 0.0);
        assert_eq!(clamped_lo.wind_z_center_x, 0.10);
        assert_eq!(clamped_lo.wind_z_center_y, 0.90);
    }

    #[test]
    fn stage_d_corner_dust_and_idle_freeze_defaults_and_clamping() {
        let def = Settings::default();
        assert!(!def.idle_freeze_enabled);
        assert_eq!(def.idle_freeze_delay_sec, 60);
        assert_eq!(def.idle_freeze_duration_sec, 45);
        assert_eq!(def.idle_freeze_scenario, IdleFreezeScenario::CornerFrost);
        assert!(def.idle_freeze_thaw_on_input);

        let parsed = parse_settings_json(
            r#"{
                "frost_pattern": "corner-dust",
                "idle_freeze_enabled": true,
                "idle_freeze_delay_sec": 3,
                "idle_freeze_duration_sec": 999,
                "idle_freeze_scenario": "blizzard-freeze",
                "idle_freeze_thaw_on_input": false
            }"#,
        )
        .unwrap();
        assert_eq!(parsed.frost_pattern, FrostPattern::CornerDust);
        assert!(parsed.idle_freeze_enabled);
        assert_eq!(parsed.idle_freeze_delay_sec, 10);
        assert_eq!(parsed.idle_freeze_duration_sec, 180);
        assert_eq!(
            parsed.idle_freeze_scenario,
            IdleFreezeScenario::BlizzardFreeze
        );
        assert!(!parsed.idle_freeze_thaw_on_input);
    }

    #[test]
    fn user_profiles_preserve_custom_garland_workstation_config_and_festive_theme() {
        let mut custom = Settings::default();
        custom.garland_layout = GarlandLayout::TopIcicles;
        custom.garland_palette = GarlandPalette::CustomPair;
        custom.custom_palette_count = 4;
        custom.custom_palette_colors[0] = [0.95, 0.22, 0.30];
        custom.custom_palette_colors[1] = [1.0, 0.84, 0.32];
        custom.garland_wire_custom_color_enabled = true;
        custom.garland_wire_color = [0.84, 0.92, 0.98];
        custom.frost_pattern = FrostPattern::CornerDust;
        custom.wind_z = 0.45;
        custom.idle_freeze_enabled = true;

        // Applying a loaded user profile preserves workstation config and UI theme.
        let mut local = Settings::default();
        local.ui_theme = UiTheme::FestiveCrimson;
        local.target_fps = 144;
        local.render_quality = RenderQuality::High;
        local.allow_capture = true;
        local.monitor_mode = MonitorMode::All;
        local.apply_profile_atmosphere(custom.clone(), "Мой Новый год".to_string());
        assert_eq!(local.ui_theme, UiTheme::FestiveCrimson);
        assert_eq!(local.target_fps, 144);
        assert_eq!(local.render_quality, RenderQuality::High);
        assert!(local.allow_capture);
        assert_eq!(local.monitor_mode, MonitorMode::All);
        assert_eq!(local.active_profile, "Мой Новый год");
        assert_eq!(local.custom_palette_count, 4);
        assert_eq!(local.frost_pattern, FrostPattern::CornerDust);

        // Legacy configs containing removed `particle_mode` still parse cleanly,
        // and the new `festive-crimson` theme round-trips via JSON.
        let legacy = parse_settings_json(
            r#"{ "particle_mode": "mixed", "ui_theme": "festive-crimson", "snow_amount": 321 }"#,
        )
        .expect("legacy json without rhinestones enum parses");
        assert_eq!(legacy.ui_theme, UiTheme::FestiveCrimson);
        assert_eq!(legacy.snow_amount, 321);

        // Export/import round-trip preserves custom garland palette colors & wire color.
        let dir = temp_test_dir("preset_rt");
        let file = dir.join("custom_garland.json");
        export_settings_file(&file, &custom).expect("export custom preset");
        let loaded = import_settings_file(&file).expect("import custom preset");
        assert_eq!(loaded.custom_palette_count, 4);
        assert_eq!(loaded.custom_palette_colors[1], custom.custom_palette_colors[1]);
        assert!(loaded.garland_wire_custom_color_enabled);
        assert_eq!(loaded.garland_wire_color, custom.garland_wire_color);
        let _ = fs::remove_dir_all(&dir);

        // Custom window theme colours survive profile application and sanitize out-of-range RGB.
        let mut custom_ui = Settings::default();
        custom_ui.ui_theme = UiTheme::Custom;
        custom_ui.ui_custom_bg = [0.22, 0.08, 0.28];
        custom_ui.ui_custom_surface = [0.30, 0.12, 0.36];
        custom_ui.ui_custom_accent = [0.95, 0.55, 0.20];
        custom_ui.ui_custom_surface_auto = false;
        custom_ui.apply_profile_atmosphere(custom, "Своя тема".to_string());
        assert_eq!(custom_ui.ui_theme, UiTheme::Custom);
        assert_eq!(custom_ui.ui_custom_bg, [0.22, 0.08, 0.28]);
        assert_eq!(custom_ui.ui_custom_surface, [0.30, 0.12, 0.36]);
        assert_eq!(custom_ui.ui_custom_accent, [0.95, 0.55, 0.20]);
        assert!(!custom_ui.ui_custom_surface_auto);

        let mut dirty_rgb = Settings::default();
        dirty_rgb.ui_custom_bg = [-0.5, f32::NAN, 2.5];
        dirty_rgb.sanitize();
        assert_eq!(dirty_rgb.ui_custom_bg[0], 0.0);
        assert!((dirty_rgb.ui_custom_bg[1] - 0.08).abs() < 1e-6);
        assert_eq!(dirty_rgb.ui_custom_bg[2], 1.0);
    }
}
