use crate::audio_react::{AudioLevels, AUDIO_BANDS};
use crate::settings::{
    AudioEqColorMode, AudioEqLayout, AudioReactMode, CondensationStyle, DriftTaskbarMode,
    FrostEraseMode, GarlandLayout, GarlandMode, GarlandStyle, OverlayLayerMode, Settings,
    WireMaterial, WireStyle,
};
use crate::win_util::RawWindowLedge;
use bytemuck::Zeroable;

struct FastRng(u64);

impl FastRng {
    fn new(seed: u64) -> Self {
        Self(seed.max(0x9e3779b97f4a7c15))
    }

    #[inline]
    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    #[inline]
    fn f32(&mut self) -> f32 {
        ((self.next_u64() >> 40) as f32) / ((1u32 << 24) as f32)
    }
}

pub const MAX_GPU_SNOW: usize = 8192;
pub const CASCADE_CAP: usize = 768;
pub const TOTAL_GPU_SNOW: usize = MAX_GPU_SNOW + CASCADE_CAP;
pub const SLICE_OFFSETS: [u32; 4] = [0, 2048, 4916, 7210];
pub const SLICE_CAPS: [u32; 4] = [2048, 2868, 2294, 982];
pub const MAX_LEDGES: usize = 16;
pub const MAX_WAKE_NODES: usize = 8;
pub const MAX_GLASS_DROPS: usize = 32;
pub const MAX_VORTICES: usize = 3;
pub const MAX_SHOCKWAVES: usize = 2;
pub const MAX_BEAT_RIPPLES: usize = 4;
pub const MAX_GARLAND_PLUCKS: usize = 16;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct GpuSnowState {
    pub pos_imp: [f32; 4], // x, y, impulse_x, impulse_y
    pub kin: [f32; 4],     // z, raw_size (ambient; scaled by z in compute) or base_size (cascade), phase, flutter_freq
    pub opt: [f32; 4],     // alpha_var, spin, angle, life_sec (cascade)
    pub meta: [u32; 4],    // layer, tint_idx, rng_seed, slot_flags
}

/// Distributes `amount` (up to 6000) into the four painter depth slices matching CPU weights.
pub fn layer_counts_for_amount(amount: u32, enabled: bool) -> [u32; 4] {
    if !enabled || amount == 0 {
        return [0; 4];
    }
    let total = amount.min(6000);
    let l0 = ((total * 25) / 100).min(SLICE_CAPS[0]);
    let l1 = ((total * 35) / 100).min(SLICE_CAPS[1]);
    let l2 = ((total * 28) / 100).min(SLICE_CAPS[2]);
    let rem = total.saturating_sub(l0 + l1 + l2);
    let l3 = rem.min(SLICE_CAPS[3]);
    [l0, l1, l2, l3]
}

/// Generates pre-seeded initial state for all GPU compute snow slots partitioned by depth slice
/// plus inactive slots in the trailing cascade burst pool (`MAX_GPU_SNOW..TOTAL_GPU_SNOW`).
pub fn build_initial_gpu_states(width: f32, height: f32) -> Vec<GpuSnowState> {
    let mut rng = FastRng::new(0x2026_1116_7777);
    let mut states = vec![GpuSnowState::zeroed(); TOTAL_GPU_SNOW];
    let w = width.max(1.0);
    let h = height.max(1.0);

    for layer in 0..4usize {
        let start = SLICE_OFFSETS[layer] as usize;
        let cap = SLICE_CAPS[layer] as usize;
        for local_idx in 0..cap {
            let slot = start + local_idx;
            let (z, raw_size) = match layer {
                0 => {
                    let z = 0.26 + rng.f32() * 0.30;
                    (z, 3.8 + rng.f32() * 3.8)
                }
                1 => {
                    let z = 0.56 + rng.f32() * 0.30;
                    (z, 4.2 + rng.f32() * 4.8)
                }
                2 => {
                    let z = 0.86 + rng.f32() * 0.30;
                    (z, 4.8 + rng.f32() * 5.4)
                }
                _ => {
                    let z = 1.22 + rng.f32() * 0.42;
                    (z, 6.0 + rng.f32() * 6.4)
                }
            };
            let rng_seed = ((rng.next_u64() as u32) ^ (slot as u32).wrapping_mul(747796405)).max(1);
            states[slot] = GpuSnowState {
                pos_imp: [rng.f32() * (w + 200.0) - 100.0, rng.f32() * h, 0.0, 0.0],
                kin: [
                    z,
                    raw_size,
                    rng.f32() * std::f32::consts::TAU,
                    0.72 + rng.f32() * 0.65,
                ],
                opt: [
                    0.78 + rng.f32() * 0.22,
                    (rng.f32() - 0.5) * 3.2,
                    rng.f32() * std::f32::consts::TAU,
                    rng.f32(),
                ],
                meta: [
                    layer as u32,
                    0,
                    rng_seed,
                    0,
                ],
            };
        }
    }
    for slot in MAX_GPU_SNOW..TOTAL_GPU_SNOW {
        let rng_seed = ((rng.next_u64() as u32) ^ (slot as u32).wrapping_mul(747796405)).max(1);
        states[slot] = GpuSnowState {
            pos_imp: [-9999.0, -9999.0, 0.0, 0.0],
            kin: [1.0, 0.0, rng.f32() * std::f32::consts::TAU, 0.9],
            opt: [0.0, 0.0, rng.f32() * std::f32::consts::TAU, 0.0],
            meta: [2, 0, rng_seed, 0],
        };
    }
    states
}

#[derive(Clone, Copy)]
pub struct BulbDef {
    pub x: f32,
    pub y: f32,
    pub sway: f32,
    pub color_idx: usize,
    pub seq: usize,
    pub strand_depth: f32,
}

#[derive(Clone, Copy)]
pub struct WireSegment {
    pub x0: f32,
    pub y0: f32,
    pub w0: f32,
    pub x1: f32,
    pub y1: f32,
    pub w1: f32,
    pub is_drop: bool,
}

#[derive(Clone, Copy)]
pub struct EvaluatedBulb {
    pub x: f32,
    pub y: f32,
    pub sway: f32,
    pub rgb: [f32; 3],
    pub intensity: f32,
}

#[derive(Clone, Copy)]
pub struct TreeRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

#[derive(Clone, Copy, Default)]
pub struct WakeNode {
    pub x: f32,
    pub y: f32,
    pub vx: f32,
    pub vy: f32,
    pub radius: f32,
    pub age: f32,
    pub spin_sign: f32,
    pub active: bool,
}

#[derive(Clone, Copy, Default)]
pub struct SnowVortex {
    pub x: f32,
    pub y: f32,
    pub vx: f32,
    pub vy: f32,
    pub radius: f32,
    pub spin_sign: f32,
    pub age: f32,
    pub max_life: f32,
    pub peak_strength: f32,
    pub active: bool,
}

#[derive(Clone, Copy, Default)]
pub struct SquallWave {
    pub front_x: f32,
    pub band_w: f32,
    pub dir_sign: f32,
    pub speed: f32,
    pub age: f32,
    pub max_life: f32,
    pub peak_strength: f32,
    pub active: bool,
}

#[derive(Clone, Copy, Default)]
pub struct ClickShockwave {
    pub x: f32,
    pub y: f32,
    pub radius: f32,
    pub max_radius: f32,
    pub speed: f32,
    pub active: bool,
}

#[derive(Clone, Copy, Default)]
pub struct BeatRipple {
    pub origin_norm: f32,
    pub radius_norm: f32,
    pub speed: f32,
    pub strength: f32,
    pub active: bool,
}

#[derive(Clone, Copy, Default)]
pub struct TrackedLedge {
    pub hwnd: isize,
    pub active: bool,
    pub is_taskbar: bool,
    pub x0: f32,
    pub x1: f32,
    pub y: f32,
    pub prev_x0: f32,
    pub prev_x1: f32,
    pub prev_y: f32,
    pub dx: f32,
    pub dy: f32,
    pub vx: f32,
    pub vy: f32,
    pub shed_frac: f32,
    /// 0 = inactive, 1 = keep/step, 2 = newly assigned/clean start, 3 = lost window dump
    pub slot_state: u32,
}

#[derive(Clone, Copy, Default)]
pub struct GlassDrop {
    pub x: f32,
    pub y: f32,
    pub prev_x: f32,
    pub prev_y: f32,
    pub radius: f32,
    pub vy: f32,
    pub vx: f32,
    pub alpha: f32,
    pub stick_timer: f32,
    pub move_timer: f32,
    pub life: f32,
    pub max_life: f32,
    pub wobble_phase: f32,
    pub active: bool,
}

/// Damped 2D harmonic wave packet emitted when the moving cursor brushes a garland strand.
#[derive(Clone, Copy, Default)]
pub struct GarlandPluck {
    pub x: f32,
    pub y: f32,
    pub age: f32,
    pub freq: f32,
    pub imp_x: f32,
    pub imp_y: f32,
    pub active: bool,
}

pub struct Simulation {
    pub width: f32,
    pub height: f32,
    pub work_rect: [f32; 4],
    pub bin_width: f32,
    pub bins_count: usize,
    pub active_particles: usize,
    pub melt_pending: bool,
    pub clear_ledges_pending: bool,
    pub wire_dirty: bool,
    pub wire_segments: Vec<WireSegment>,
    pub bulbs: Vec<BulbDef>,
    pub cursor_x: f32,
    pub cursor_y: f32,
    pub prev_cursor_x: f32,
    pub prev_cursor_y: f32,
    pub cursor_vx: f32,
    pub cursor_vy: f32,
    pub wake_nodes: [WakeNode; MAX_WAKE_NODES],
    wake_emit_dist: f32,
    wake_flip: f32,
    prev_left_down: bool,
    pub wind_wander_phase: f32,
    pub wind_z_gust_phase: f32,
    pub wind_z_smooth: f32,
    pub wind_adv_x: f32,
    pub gust_adv_x: f32,
    pub garland_wind_smooth: f32,
    pub garland_wave_phase: f32,
    pub garland_gust_phase: f32,
    pub garland_plucks: [GarlandPluck; MAX_GARLAND_PLUCKS],
    garland_pluck_cd: f32,
    garland_pluck_last: (f32, f32),
    pub audio: AudioLevels,
    prev_beat_seq: u32,
    prev_drop_seq: u32,
    pub beat_ripples: [BeatRipple; MAX_BEAT_RIPPLES],
    pub audio_garland_mix: f32,
    audio_silence_hold: f32,
    pub audio_bounce_env: f32,
    pub audio_z_pulse: f32,
    pub audio_drop_gust: f32,
    pub audio_sway_pos: f32,
    audio_sway_vel: f32,
    audio_sway_flip: f32,
    pub audio_stereo_wind: f32,
    pub vortices: [SnowVortex; MAX_VORTICES],
    vortex_spawn_timer: f32,
    pub squall: SquallWave,
    squall_spawn_timer: f32,
    pub shockwaves: [ClickShockwave; MAX_SHOCKWAVES],
    pub ledges: [TrackedLedge; MAX_LEDGES],
    pub glass_drops: [GlassDrop; MAX_GLASS_DROPS],
    drop_rng_state: u64,
    pub wipe_active: bool,
    ledge_match_scratch: [bool; MAX_LEDGES],
    raw_matched_scratch: Vec<bool>,
}

impl Simulation {
    pub fn new(width: f32, height: f32, settings: &Settings) -> Self {
        let bin_width = 8.0;
        let bins_count = ((width / bin_width).ceil() as usize).max(4);
        let mut sim = Self {
            width,
            height,
            work_rect: [0.0, 0.0, width.max(1.0), height.max(1.0)],
            bin_width,
            bins_count,
            active_particles: 0,
            melt_pending: false,
            clear_ledges_pending: false,
            wire_dirty: true,
            wire_segments: Vec::new(),
            bulbs: Vec::new(),
            cursor_x: -9999.0,
            cursor_y: -9999.0,
            prev_cursor_x: -9999.0,
            prev_cursor_y: -9999.0,
            cursor_vx: 0.0,
            cursor_vy: 0.0,
            wake_nodes: [WakeNode::default(); MAX_WAKE_NODES],
            wake_emit_dist: 0.0,
            wake_flip: 1.0,
            prev_left_down: false,
            wind_wander_phase: 0.0,
            wind_z_gust_phase: 0.0,
            wind_z_smooth: settings.wind_z.clamp(-1.0, 1.0),
            wind_adv_x: 0.0,
            gust_adv_x: 0.0,
            garland_wind_smooth: settings.wind,
            garland_wave_phase: 0.0,
            garland_gust_phase: 0.0,
            garland_plucks: [GarlandPluck::default(); MAX_GARLAND_PLUCKS],
            garland_pluck_cd: 0.0,
            garland_pluck_last: (-9999.0, -9999.0),
            audio: AudioLevels::default(),
            prev_beat_seq: 0,
            prev_drop_seq: 0,
            beat_ripples: [BeatRipple::default(); MAX_BEAT_RIPPLES],
            audio_garland_mix: 0.0,
            audio_silence_hold: 0.0,
            audio_bounce_env: 0.0,
            audio_z_pulse: 0.0,
            audio_drop_gust: 0.0,
            audio_sway_pos: 0.0,
            audio_sway_vel: 0.0,
            audio_sway_flip: 1.0,
            audio_stereo_wind: 0.0,
            vortices: [SnowVortex::default(); MAX_VORTICES],
            vortex_spawn_timer: 2.2,
            squall: SquallWave::default(),
            squall_spawn_timer: 6.5,
            shockwaves: [ClickShockwave::default(); MAX_SHOCKWAVES],
            ledges: [TrackedLedge::default(); MAX_LEDGES],
            glass_drops: [GlassDrop::default(); MAX_GLASS_DROPS],
            drop_rng_state: 0x2026_C0DE_55AA_9117,
            wipe_active: false,
            ledge_match_scratch: [false; MAX_LEDGES],
            raw_matched_scratch: Vec::with_capacity(MAX_LEDGES),
        };
        sim.sync_particles(settings);
        sim.rebuild_garland(settings);
        sim
    }

    fn next_rand(&mut self) -> f32 {
        // xorshift never reaches zero from a non-zero seed, so the state needs no guard.
        let mut x = self.drop_rng_state;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.drop_rng_state = x;
        ((x >> 40) as f32) / ((1u32 << 24) as f32)
    }

    pub fn resize(&mut self, width: f32, height: f32, settings: &Settings) {
        self.width = width.max(1.0);
        self.height = height.max(1.0);
        self.work_rect = [0.0, 0.0, self.width, self.height];
        self.bins_count = ((self.width / self.bin_width).ceil() as usize).max(4);
        let had_ledge = self.ledges.iter().any(|s| s.active || s.slot_state != 0);
        for slot in &mut self.ledges {
            *slot = TrackedLedge::default();
        }
        if had_ledge || settings.snow_window_ledges {
            self.clear_ledges_pending = true;
        }
        self.rebuild_garland(settings);
    }

    pub fn set_work_rect(&mut self, rect: [f32; 4], settings: &Settings) {
        let x0 = rect[0].clamp(0.0, self.width);
        let y0 = rect[1].clamp(0.0, self.height);
        let x1 = rect[2].clamp(x0, self.width);
        let y1 = rect[3].clamp(y0, self.height);
        let next = if x1 - x0 < 120.0 || y1 - y0 < 120.0 {
            [0.0, 0.0, self.width, self.height]
        } else {
            [x0, y0, x1, y1]
        };
        let changed = (0..4).any(|i| (self.work_rect[i] - next[i]).abs() > 0.5);
        self.work_rect = next;
        if changed {
            self.rebuild_garland(settings);
        }
    }

    /// Work area used for garlands and default unmoved tree placement.
    pub fn effective_work_rect(&self, settings: &Settings) -> [f32; 4] {
        if !settings.avoid_taskbar {
            return [0.0, 0.0, self.width, self.height];
        }
        let x0 = self.work_rect[0].clamp(0.0, self.width);
        let y0 = self.work_rect[1].clamp(0.0, self.height);
        let x1 = self.work_rect[2].clamp(x0, self.width);
        let y1 = self.work_rect[3].clamp(y0, self.height);
        if x1 - x0 < 120.0 || y1 - y0 < 120.0 {
            [0.0, 0.0, self.width, self.height]
        } else {
            [x0, y0, x1, y1]
        }
    }

    /// Active horizontal span and floor Y `[x0, y0, x1, floor_y]` for bottom snowdrifts.
    pub fn drift_bounds(&self, settings: &Settings) -> [f32; 4] {
        // In DesktopOnly mode the Windows taskbar always sits above the overlay, so keep drifts
        // resting cleanly on the work area edge rather than hidden behind a bottom taskbar.
        let use_work_area = settings.drift_taskbar_mode == DriftTaskbarMode::AboveTaskbar
            || settings.overlay_layer_mode == OverlayLayerMode::DesktopOnly;
        if use_work_area {
            let x0 = self.work_rect[0].clamp(0.0, self.width);
            let y0 = self.work_rect[1].clamp(0.0, self.height);
            let x1 = self.work_rect[2].clamp(x0, self.width);
            let y1 = self.work_rect[3].clamp(y0, self.height);
            if x1 - x0 < 120.0 || y1 - y0 < 120.0 {
                [0.0, 0.0, self.width, self.height]
            } else {
                [x0, y0, x1, y1]
            }
        } else {
            [0.0, 0.0, self.width, self.height]
        }
    }

    pub fn tree_rect(&self, settings: &Settings) -> TreeRect {
        let w = settings.tree_width.max(40.0);
        let h = settings.tree_height.max(40.0);
        let [wx0, wy0, wx1, wy1] = self.effective_work_rect(settings);
        let x = settings.tree_x.unwrap_or_else(|| (wx1 - w - 36.0).max(wx0 + 8.0));
        let y = settings.tree_y.unwrap_or_else(|| (wy1 - h - 10.0).max(wy0 + 8.0));
        TreeRect { x, y, w, h }
    }

    pub fn melt_snow(&mut self) {
        self.melt_pending = true;
        self.clear_ledges_pending = true;
    }

    pub fn sync_particles(&mut self, settings: &Settings) {
        self.active_particles = if settings.snow_enabled {
            settings.snow_amount.min(6000) as usize
        } else {
            0
        };
    }

    pub fn update_cursor(
        &mut self,
        nx: f32,
        ny: f32,
        dt: f32,
        left_down: bool,
        edit_mode: bool,
        settings: &Settings,
    ) {
        if self.cursor_x < -4000.0 || nx < -4000.0 {
            self.prev_cursor_x = nx;
            self.prev_cursor_y = ny;
            self.cursor_vx = 0.0;
            self.cursor_vy = 0.0;
        } else {
            self.prev_cursor_x = self.cursor_x;
            self.prev_cursor_y = self.cursor_y;
        }
        self.cursor_x = nx;
        self.cursor_y = ny;

        // Age active aerodynamic vortex wake nodes smoothly over ~0.95s
        let age_step = dt * 1.05;
        for w in &mut self.wake_nodes {
            if w.active {
                w.age += age_step;
                w.x += w.vx * (dt * 0.10);
                w.y += w.vy * (dt * 0.10);
                if w.age >= 1.0 {
                    w.active = false;
                }
            }
        }

        let dx = self.cursor_x - self.prev_cursor_x;
        let dy = self.cursor_y - self.prev_cursor_y;
        let dist = (dx * dx + dy * dy).sqrt();
        let dt_safe = dt.max(0.004);
        let speed = dist / dt_safe;

        if nx >= 0.0 && ny >= 0.0 && dist < 420.0 {
            let inst_vx = (dx / dt_safe).clamp(-2200.0, 2200.0);
            let inst_vy = (dy / dt_safe).clamp(-2200.0, 2200.0);
            let blend = 1.0 - (-dt * 24.0).exp();
            self.cursor_vx += (inst_vx - self.cursor_vx) * blend;
            self.cursor_vy += (inst_vy - self.cursor_vy) * blend;

            if settings.mouse_interaction && !edit_mode {
                self.wake_emit_dist += dist;
                if self.wake_emit_dist >= 26.0 && speed > 72.0 {
                    let mut target_idx = 0usize;
                    let mut best_age = -1.0f32;
                    for (i, w) in self.wake_nodes.iter().enumerate() {
                        if !w.active {
                            target_idx = i;
                            break;
                        }
                        if w.age > best_age {
                            best_age = w.age;
                            target_idx = i;
                        }
                    }
                    let rad = (settings.mouse_radius * 0.78).clamp(52.0, 240.0);
                    self.wake_nodes[target_idx] = WakeNode {
                        x: (self.cursor_x + self.prev_cursor_x) * 0.5,
                        y: (self.cursor_y + self.prev_cursor_y) * 0.5,
                        vx: self.cursor_vx,
                        vy: self.cursor_vy,
                        radius: rad,
                        age: 0.0,
                        spin_sign: self.wake_flip,
                        active: true,
                    };
                    self.wake_flip = -self.wake_flip;
                    self.wake_emit_dist = 0.0;
                }
            }

            // Emit damped spring-pendulum wave packets when the moving cursor brushes a garland strand
            self.garland_pluck_cd = (self.garland_pluck_cd - dt).max(-1.0);
            if settings.garland_enabled
                && settings.garland_cursor_react
                && !edit_mode
                && speed > 55.0
                && !self.bulbs.is_empty()
            {
                let d_last_x = nx - self.garland_pluck_last.0;
                let d_last_y = ny - self.garland_pluck_last.1;
                let moved_far = d_last_x * d_last_x + d_last_y * d_last_y >= 56.0 * 56.0;
                let ready =
                    (moved_far && self.garland_pluck_cd <= 0.0) || self.garland_pluck_cd <= -0.18;
                if ready {
                    let hit_radius = 52.0f32;
                    let mut best_d2 = hit_radius * hit_radius;
                    let mut hit_xy: Option<(f32, f32)> = None;
                    for b in &self.bulbs {
                        let bx = b.x - nx;
                        let by = b.y - ny;
                        let d2 = bx * bx + by * by;
                        if d2 < best_d2 {
                            best_d2 = d2;
                            hit_xy = Some((b.x, b.y));
                        }
                    }
                    if let Some((ox, oy)) = hit_xy {
                        let mut free_slot: Option<usize> = None;
                        let mut min_energy = f32::MAX;
                        let mut weakest_idx = 0usize;
                        for (i, p) in self.garland_plucks.iter().enumerate() {
                            if !p.active {
                                free_slot = Some(i);
                                break;
                            }
                            let rem = (p.imp_x.abs() + p.imp_y.abs()) * (-p.age * 1.45).exp();
                            if rem < min_energy {
                                min_energy = rem;
                                weakest_idx = i;
                            }
                        }
                        // Never overwrite a still-swinging wave packet (prevents mid-swing snap to 0)
                        if let Some(slot_idx) =
                            free_slot.or_else(|| (min_energy < 1.0).then_some(weakest_idx))
                        {
                            let prox = (1.0 - (best_d2.sqrt() / hit_radius)).clamp(0.25, 1.0);
                            let imp_x = (self.cursor_vx * 0.024 * prox).clamp(-16.0, 16.0);
                            let imp_y = (self.cursor_vy * 0.010 * prox).clamp(-5.5, 5.5);
                            if imp_x.abs() > 0.5 || imp_y.abs() > 0.35 {
                                let freq = 5.6 + self.next_rand() * 1.3;
                                self.garland_plucks[slot_idx] = GarlandPluck {
                                    x: ox,
                                    y: oy,
                                    age: 0.0,
                                    freq,
                                    imp_x,
                                    imp_y,
                                    active: true,
                                };
                                self.garland_pluck_cd = 0.075;
                                self.garland_pluck_last = (nx, ny);
                            }
                        }
                    }
                }
            }
        } else {
            let decay = (-dt * 12.0).exp();
            self.cursor_vx *= decay;
            self.cursor_vy *= decay;
        }

        let just_clicked = left_down && !self.prev_left_down;
        self.prev_left_down = left_down;
        if just_clicked
            && settings.mouse_interaction
            && settings.cursor_click_shockwave
            && !edit_mode
            && nx >= 0.0
            && ny >= 0.0
        {
            let mut slot_idx = 0usize;
            let mut max_r_frac = -1.0f32;
            for (i, sw) in self.shockwaves.iter().enumerate() {
                if !sw.active {
                    slot_idx = i;
                    break;
                }
                let f = sw.radius / sw.max_radius.max(1.0);
                if f > max_r_frac {
                    max_r_frac = f;
                    slot_idx = i;
                }
            }
            let max_r = (settings.mouse_radius * 2.15).clamp(240.0, 540.0);
            self.shockwaves[slot_idx] = ClickShockwave {
                x: nx,
                y: ny,
                radius: 14.0,
                max_radius: max_r,
                speed: 720.0,
                active: true,
            };
        }

        if edit_mode || !settings.frost_erase_enabled {
            self.wipe_active = false;
            return;
        }

        self.wipe_active = match settings.frost_erase_mode {
            FrostEraseMode::Motion => dist > 0.3 && nx >= 0.0 && ny >= 0.0,
            FrostEraseMode::FastSwipe => speed > 520.0 && nx >= 0.0 && ny >= 0.0,
            FrostEraseMode::HoldLeftButton => left_down && nx >= 0.0 && ny >= 0.0,
        };
    }

    pub fn set_audio_levels(&mut self, audio: AudioLevels) {
        self.audio = audio;
    }

    /// Computes live horizontal wind speed including smooth wandering & stereo music shifts.
    pub fn effective_wind(&self, settings: &Settings) -> f32 {
        let mut w = settings.wind;
        if settings.wind_wander_enabled && settings.wind_wander_strength > 0.001 {
            let p = self.wind_wander_phase;
            let wave = (p * 0.43).sin() * 0.50
                + (p * 0.19 + 1.7).sin() * 0.36
                + (p * 0.083 - 0.8).cos() * 0.28;
            let norm = (wave / 1.14).clamp(-1.0, 1.0);
            w += norm * 82.0 * settings.wind_wander_strength.clamp(0.0, 1.5);
        }
        if settings.audio_react_enabled && settings.audio_react_stereo_wind {
            w += self.audio_stereo_wind;
        }
        if settings.audio_react_enabled && settings.audio_react_snow {
            w += self.audio_drop_gust * 78.0;
        }
        w.clamp(-185.0, 185.0)
    }

    /// Computes live frontal depth wind (-1.35..+1.35; >0 toward viewer, <0 away into depth)
    /// combining user setting, smooth CPU-integrated depth gusts, and subtle musical bass breath.
    pub fn effective_wind_z(&self, settings: &Settings) -> f32 {
        let base = settings.wind_z.clamp(-1.0, 1.0);
        let mut w = base;
        if settings.wind_z_gusts_enabled {
            let p = self.wind_z_gust_phase;
            let wave = (p * 0.41).sin() * 0.52
                + (p * 0.17 + 1.3).sin() * 0.34
                + (p * 0.071 - 0.9).cos() * 0.24;
            let norm = (wave / 1.10).clamp(-1.0, 1.0);
            w += norm * 0.58;
        }
        if settings.audio_react_enabled && settings.audio_react_snow {
            let dir = if base < -0.05 { -1.0 } else { 1.0 };
            w += dir * self.audio_z_pulse.clamp(0.0, 0.45);
        }
        w.clamp(-1.35, 1.35)
    }

    pub fn pack_garland_pluck_arrays(
        &self,
    ) -> ([[f32; 4]; MAX_GARLAND_PLUCKS], [[f32; 4]; MAX_GARLAND_PLUCKS]) {
        let mut pos = [[0.0f32; 4]; MAX_GARLAND_PLUCKS];
        let mut imp = [[0.0f32; 4]; MAX_GARLAND_PLUCKS];
        for (i, p) in self.garland_plucks.iter().enumerate() {
            if p.active && p.age < 3.4 {
                pos[i] = [p.x, p.y, p.age, p.freq];
                imp[i] = [p.imp_x, p.imp_y, 1.0, 0.0];
            }
        }
        (pos, imp)
    }

    pub fn update(&mut self, dt: f32, _time: f32, _edit_mode: bool, settings: &Settings) {
        self.sync_particles(settings);
        let dt_c = dt.clamp(0.0, 0.08);
        let v_decay = (-dt_c * 11.0).exp();
        for l in &mut self.ledges {
            if l.active {
                l.vx *= v_decay;
                l.vy *= v_decay;
            }
        }

        // 0. Musical reactivity physics: stereo wind, beat ripples, damped wire spring, snow bounce & drop vortices
        let audio_on = settings.audio_react_enabled && self.audio.active;
        let audio_sens = settings.audio_react_sensitivity.clamp(0.0, 1.5);

        // Smooth silence <-> music crossfade envelope for garland lights (with brief pause hold
        // so short silences between beats/tracks never cause jarring flashes back to normal mode)
        let audio_garland_wanted = audio_on && settings.audio_react_garland;
        let has_audio_signal = audio_garland_wanted
            && (self.audio.level > 0.014
                || self.audio.bass > 0.018
                || self.audio.mid > 0.018
                || self.audio.treble > 0.018
                || self.audio.peak_level > 0.025);
        if has_audio_signal {
            self.audio_silence_hold = 1.15;
            let k_in = 1.0 - (-dt_c * 5.2).exp();
            self.audio_garland_mix += (1.0 - self.audio_garland_mix) * k_in;
            if self.audio_garland_mix > 0.998 {
                self.audio_garland_mix = 1.0;
            }
        } else if audio_garland_wanted && self.audio_silence_hold > 0.0 {
            self.audio_silence_hold = (self.audio_silence_hold - dt_c).max(0.0);
        } else {
            self.audio_silence_hold = 0.0;
            let k_out = 1.0 - (-dt_c * 1.45).exp();
            self.audio_garland_mix += (0.0 - self.audio_garland_mix) * k_out;
            if self.audio_garland_mix < 0.002 {
                self.audio_garland_mix = 0.0;
            }
        }

        // Advance active cursor-triggered garland pendulum wave packets
        if settings.garland_enabled && settings.garland_cursor_react {
            for p in &mut self.garland_plucks {
                if p.active {
                    p.age += dt_c;
                    if p.age >= 3.4 {
                        p.active = false;
                    }
                }
            }
        } else {
            for p in &mut self.garland_plucks {
                p.active = false;
            }
        }

        let target_stereo_wind = if audio_on && settings.audio_react_stereo_wind {
            let energy = (0.35 + 0.65 * self.audio.level).clamp(0.0, 1.0);
            let mode_s = match settings.audio_react_mode {
                AudioReactMode::Ambient => 0.58,
                AudioReactMode::Rhythm => 1.0,
                AudioReactMode::Spectrum => 0.88,
            };
            (self.audio.pan * 68.0 * audio_sens * energy * mode_s).clamp(-92.0, 92.0)
        } else {
            0.0
        };
        let sw_blend = 1.0 - (-dt_c * 3.8).exp();
        self.audio_stereo_wind += (target_stereo_wind - self.audio_stereo_wind) * sw_blend;
        if self.audio_stereo_wind.abs() < 0.02 && target_stereo_wind == 0.0 {
            self.audio_stereo_wind = 0.0;
        }

        let mut new_beat = false;
        let mut new_drop = false;
        if audio_on {
            if self.audio.beat_seq != self.prev_beat_seq {
                self.prev_beat_seq = self.audio.beat_seq;
                new_beat = self.audio.beat_strength > 0.08;
            }
            if self.audio.drop_seq != self.prev_drop_seq {
                self.prev_drop_seq = self.audio.drop_seq;
                new_drop = true;
            }
        } else {
            self.prev_beat_seq = self.audio.beat_seq;
            self.prev_drop_seq = self.audio.drop_seq;
        }

        if new_beat {
            let bs = self.audio.beat_strength.clamp(0.0, 1.0);
            let is_snare = self.audio.beat_kind == 2;
            let mode_scale = match settings.audio_react_mode {
                AudioReactMode::Ambient => 0.55,
                AudioReactMode::Rhythm => 1.05,
                AudioReactMode::Spectrum => 0.85,
            };
            let kick_amp = (bs * audio_sens * mode_scale).clamp(0.0, 1.5);

            if settings.audio_react_garland && kick_amp > 0.06 {
                let mut slot_idx = 0usize;
                let mut max_r = -1.0f32;
                for (i, r) in self.beat_ripples.iter().enumerate() {
                    if !r.active {
                        slot_idx = i;
                        break;
                    }
                    if r.radius_norm > max_r {
                        max_r = r.radius_norm;
                        slot_idx = i;
                    }
                }
                let origin = (0.5 + self.audio.pan * 0.24).clamp(0.14, 0.86);
                let (r_speed, r_str, sway_k) = if is_snare {
                    (2.05 + bs * 0.35, (kick_amp * 0.68).clamp(0.12, 1.05), 0.45)
                } else {
                    (1.35 + bs * 0.45, (kick_amp * 0.95).clamp(0.15, 1.35), 1.0)
                };
                self.beat_ripples[slot_idx] = BeatRipple {
                    origin_norm: origin,
                    radius_norm: 0.0,
                    speed: r_speed,
                    strength: r_str,
                    active: true,
                };

                let dir = if self.audio.pan.abs() > 0.14 {
                    self.audio.pan.signum()
                } else {
                    self.audio_sway_flip = -self.audio_sway_flip;
                    self.audio_sway_flip
                };
                self.audio_sway_vel =
                    (self.audio_sway_vel + dir * kick_amp * 46.0 * sway_k).clamp(-140.0, 140.0);
            }

            if settings.audio_react_snow && kick_amp > 0.08 {
                let bounce_k = if is_snare { 0.48 } else { 1.0 };
                self.audio_bounce_env = self.audio_bounce_env.max((kick_amp * bounce_k).min(1.45));
                // Full-field subtle depth breath on bass kicks (replaces artificial bottom-center ring!)
                if !is_snare && settings.snow_enabled {
                    let z_gain = match settings.audio_react_mode {
                        AudioReactMode::Ambient => 0.11,
                        AudioReactMode::Rhythm => 0.28,
                        AudioReactMode::Spectrum => 0.22,
                    };
                    self.audio_z_pulse = self.audio_z_pulse.max((kick_amp * z_gain).min(0.42));
                }
            }
        }

        // Celebratory twin-origin ripple burst + full-screen musical snow gust on chorus / drop impact
        if new_drop {
            if settings.audio_react_garland && settings.audio_react_mode != AudioReactMode::Ambient
            {
                let mut slot_idx = 0usize;
                let mut max_r = -1.0f32;
                for (i, r) in self.beat_ripples.iter().enumerate() {
                    if !r.active {
                        slot_idx = i;
                        break;
                    }
                    if r.radius_norm > max_r {
                        max_r = r.radius_norm;
                        slot_idx = i;
                    }
                }
                self.beat_ripples[slot_idx] = BeatRipple {
                    origin_norm: 0.5,
                    radius_norm: 0.0,
                    speed: 1.65,
                    strength: (1.15 * audio_sens).clamp(0.35, 1.35),
                    active: true,
                };
            }
            if settings.audio_react_snow && settings.snow_enabled {
                let dir = if self.audio.pan.abs() > 0.12 {
                    self.audio.pan.signum()
                } else {
                    self.audio_sway_flip = -self.audio_sway_flip;
                    self.audio_sway_flip
                };
                let drop_scale = match settings.audio_react_mode {
                    AudioReactMode::Ambient => 0.45,
                    AudioReactMode::Rhythm => 1.0,
                    AudioReactMode::Spectrum => 0.85,
                };
                let surge = (0.72 + self.audio.drop_energy * 0.48) * audio_sens * drop_scale;
                self.audio_drop_gust = (dir * surge).clamp(-1.35, 1.35);
                self.audio_z_pulse = self.audio_z_pulse.max((0.32 * audio_sens * drop_scale).min(0.42));
            }
        }

        // Sustained high drop_energy gently feeds the full-screen wind surge instead of spawning a center vortex
        if audio_on
            && settings.audio_react_snow
            && settings.snow_enabled
            && self.audio.drop_energy > 0.58
            && self.audio_drop_gust.abs() < 0.30
        {
            let dir = if self.audio.pan.abs() > 0.12 {
                self.audio.pan.signum()
            } else {
                self.audio_sway_flip
            };
            let target_g = (dir * self.audio.drop_energy * 0.85 * audio_sens).clamp(-1.2, 1.2);
            self.audio_drop_gust += (target_g - self.audio_drop_gust) * (1.0 - (-dt_c * 2.2).exp());
        }

        for r in &mut self.beat_ripples {
            if r.active {
                r.radius_norm += r.speed * dt_c;
                r.strength *= (-dt_c * 1.85).exp();
                if r.radius_norm > 1.25 || r.strength < 0.02 {
                    r.active = false;
                }
            }
        }

        // Smooth critically-damped spring for bass wire nod (adds cleanly into garland_wind_smooth)
        let spring_acc = -28.0 * self.audio_sway_pos - 6.4 * self.audio_sway_vel;
        self.audio_sway_vel = (self.audio_sway_vel + spring_acc * dt_c).clamp(-160.0, 160.0);
        self.audio_sway_pos = (self.audio_sway_pos + self.audio_sway_vel * dt_c).clamp(-42.0, 42.0);
        if !audio_on && self.audio_sway_pos.abs() < 0.02 && self.audio_sway_vel.abs() < 0.05 {
            self.audio_sway_pos = 0.0;
            self.audio_sway_vel = 0.0;
        }

        self.audio_bounce_env *= (-dt_c * 4.8).exp();
        if self.audio_bounce_env < 0.005 {
            self.audio_bounce_env = 0.0;
        }
        self.audio_z_pulse *= (-dt_c * 3.6).exp();
        if self.audio_z_pulse < 0.003 {
            self.audio_z_pulse = 0.0;
        }
        self.audio_drop_gust *= (-dt_c * 0.95).exp();
        if self.audio_drop_gust.abs() < 0.005 {
            self.audio_drop_gust = 0.0;
        }

        // 1. Wandering wind direction phase + monotonically integrated advection/sway phases
        // (never multiply `time * dynamic_wind` in shaders, which causes phase-velocity jumps!)
        if settings.wind_wander_enabled {
            self.wind_wander_phase += dt_c * settings.wind_wander_speed.clamp(0.2, 2.0);
        }
        if settings.wind_z_gusts_enabled {
            self.wind_z_gust_phase =
                (self.wind_z_gust_phase + dt_c * 0.85).rem_euclid(std::f32::consts::TAU * 1024.0);
        }
        let target_wind_z = self.effective_wind_z(settings);
        let wz_blend = 1.0 - (-dt_c * 4.5).exp();
        self.wind_z_smooth += (target_wind_z - self.wind_z_smooth) * wz_blend;
        if self.wind_z_smooth.abs() < 0.001 && target_wind_z == 0.0 {
            self.wind_z_smooth = 0.0;
        }
        let eff_wind = self.effective_wind(settings);
        let smooth_dir = (eff_wind / 18.0).clamp(-1.0, 1.0);
        self.wind_adv_x += dt_c * eff_wind * 1.10;
        self.gust_adv_x += dt_c * (eff_wind * 1.22 + smooth_dir * 34.0);
        if self.wind_adv_x.abs() > 1_000_000.0 {
            self.wind_adv_x *= 0.0;
        }
        if self.gust_adv_x.abs() > 1_000_000.0 {
            self.gust_adv_x *= 0.0;
        }

        // Garland wind inertia + smooth continuous wave phase (zero jump when wind crosses zero)
        let g_blend = 1.0 - (-dt_c * 2.6).exp();
        self.garland_wind_smooth += (eff_wind - self.garland_wind_smooth) * g_blend;
        let g_dir = (self.garland_wind_smooth / 20.0).clamp(-1.0, 1.0);
        let g_wave_rate = g_dir * (1.55 + self.garland_wind_smooth.abs() * 0.011);
        self.garland_wave_phase =
            (self.garland_wave_phase + dt_c * g_wave_rate).rem_euclid(std::f32::consts::TAU * 1024.0);
        self.garland_gust_phase =
            (self.garland_gust_phase + dt_c * g_dir * 0.62).rem_euclid(std::f32::consts::TAU * 1024.0);

        // 2. Click & beat shockwave rings
        for sw in &mut self.shockwaves {
            if sw.active {
                sw.radius += sw.speed * dt_c;
                if sw.radius >= sw.max_radius {
                    sw.active = false;
                }
            }
        }

        // 3. Travelling local atmospheric vortices ("snow devils") — strictly user-controlled
        let any_vortex_active = self.vortices.iter().any(|v| v.active);
        if settings.snow_enabled && (settings.snow_vortices_enabled || any_vortex_active) {
            let mut active_count = 0usize;
            for v in &mut self.vortices {
                if !v.active {
                    continue;
                }
                v.age += dt_c;
                if v.age >= v.max_life {
                    v.active = false;
                    continue;
                }
                active_count += 1;
                let wobble = (v.age * 1.45 + v.spin_sign).sin() * 24.0;
                v.x += (v.vx + eff_wind * 0.42) * dt_c;
                v.y += (v.vy + wobble) * dt_c;
                if v.x < -v.radius * 1.4 || v.x > self.width + v.radius * 1.4 {
                    v.active = false;
                }
            }

            if settings.snow_vortices_enabled {
                let freq = settings.snow_vortex_frequency.clamp(0.2, 2.0);
                self.vortex_spawn_timer -= dt_c * freq;
                if self.vortex_spawn_timer <= 0.0 && active_count < MAX_VORTICES {
                    if let Some(slot_idx) = self.vortices.iter().position(|v| !v.active) {
                        let r_side = self.next_rand();
                        let r_y = self.next_rand();
                        let r_rad = self.next_rand();
                        let r_life = self.next_rand();
                        let r_spin = self.next_rand();
                        let r_spd = self.next_rand();
                        let r_vy = self.next_rand();
                        let r_str = self.next_rand();
                        let radius = 125.0 + r_rad * 125.0;
                        let from_edge = r_side < 0.58;
                        let (sx, vx) = if from_edge {
                            let go_right = if eff_wind.abs() > 10.0 {
                                eff_wind > 0.0
                            } else {
                                r_spin >= 0.5
                            };
                            if go_right {
                                (-radius * 0.35, 58.0 + r_spd * 68.0)
                            } else {
                                (self.width + radius * 0.35, -(58.0 + r_spd * 68.0))
                            }
                        } else {
                            let dir = if r_spin >= 0.5 { 1.0 } else { -1.0 };
                            (
                                self.width * (0.15 + r_side * 0.70),
                                dir * (34.0 + r_spd * 55.0),
                            )
                        };
                        let sy = self.height * (0.16 + r_y * 0.68);
                        let vy = (r_vy - 0.5) * 34.0;
                        self.vortices[slot_idx] = SnowVortex {
                            x: sx,
                            y: sy,
                            vx,
                            vy,
                            radius,
                            spin_sign: if r_spin >= 0.5 { 1.0 } else { -1.0 },
                            age: 0.0,
                            max_life: 4.5 + r_life * 4.2,
                            peak_strength: 0.78 + r_str * 0.42,
                            active: true,
                        };
                    }
                    self.vortex_spawn_timer = 3.8 + self.next_rand() * 4.8;
                }
            }
        } else {
            for v in &mut self.vortices {
                v.active = false;
            }
        }

        // 4. Periodic diagonal squall waves + snowdrift blow-off ("позёмка")
        if settings.snow_squalls_enabled && settings.snow_enabled {
            if self.squall.active {
                self.squall.age += dt_c;
                self.squall.front_x += self.squall.dir_sign * self.squall.speed * dt_c;
                if self.squall.age >= self.squall.max_life {
                    self.squall.active = false;
                }
            } else {
                let rate = (0.75 + settings.snow_squall_strength * 0.35).clamp(0.4, 1.8);
                self.squall_spawn_timer -= dt_c * rate;
                if self.squall_spawn_timer <= 0.0 {
                    let r_dir = self.next_rand();
                    let dir_sign = if eff_wind.abs() > 12.0 {
                        eff_wind.signum()
                    } else if r_dir >= 0.5 {
                        1.0
                    } else {
                        -1.0
                    };
                    let band_w = (240.0 + self.next_rand() * 140.0).min(self.width * 0.48).max(160.0);
                    let max_life = 3.2 + self.next_rand() * 1.6;
                    let travel = self.width + band_w * 1.6;
                    let speed = travel / max_life;
                    let start_x = if dir_sign > 0.0 {
                        -band_w * 0.8
                    } else {
                        self.width + band_w * 0.8
                    };
                    self.squall = SquallWave {
                        front_x: start_x,
                        band_w,
                        dir_sign,
                        speed,
                        age: 0.0,
                        max_life,
                        peak_strength: settings.snow_squall_strength.clamp(0.1, 2.0),
                        active: true,
                    };
                    self.squall_spawn_timer = 9.0 + self.next_rand() * 9.5;
                }
            }
        } else {
            self.squall.active = false;
        }
    }

    /// Reconciles freshly polled desktop window ledges with persistent GPU slot IDs,
    /// detecting drags, resizes, closures, and minimizations to trigger natural snow cascades.
    pub fn update_window_ledges(
        &mut self,
        raw: &[RawWindowLedge],
        poll_dt: f32,
        enabled: bool,
    ) {
        if !enabled {
            let mut had_any = false;
            for slot in &mut self.ledges {
                if slot.active && slot.slot_state != 3 {
                    slot.prev_x0 = slot.x0;
                    slot.prev_x1 = slot.x1;
                    slot.prev_y = slot.y;
                    slot.slot_state = 3;
                    slot.shed_frac = 1.0;
                    slot.vx = 0.0;
                    slot.vy = 20.0;
                    had_any = true;
                }
            }
            if had_any {
                self.clear_ledges_pending = false;
            }
            return;
        }

        self.ledge_match_scratch = [false; MAX_LEDGES];
        self.raw_matched_scratch.clear();
        self.raw_matched_scratch.resize(raw.len(), false);
        let dt_p = poll_dt.clamp(0.015, 0.25);

        // Pass 1: match existing active slots by HWND (picking nearest mid-X if split)
        for (ri, r) in raw.iter().enumerate() {
            let r_mid = 0.5 * (r.x0 + r.x1);
            let mut best_si = None;
            let mut best_score = f32::MAX;
            for (si, s) in self.ledges.iter().enumerate() {
                if !s.active || s.slot_state == 3 || self.ledge_match_scratch[si] {
                    continue;
                }
                if s.hwnd == r.hwnd {
                    let s_mid = 0.5 * (s.x0 + s.x1);
                    let score = (s_mid - r_mid).abs() + (s.y - r.y).abs() * 2.0;
                    if score < best_score {
                        best_score = score;
                        best_si = Some(si);
                    }
                }
            }
            if let Some(si) = best_si {
                self.ledge_match_scratch[si] = true;
                self.raw_matched_scratch[ri] = true;
                let s = &mut self.ledges[si];
                let dy = r.y - s.y;
                // Distinguish whole-window horizontal translation from partial right-edge occlusion
                let left_d = r.x0 - s.x0;
                let right_d = r.x1 - s.x1;
                let dx = if (left_d - right_d).abs() <= 4.0 {
                    0.5 * (left_d + right_d)
                } else if left_d.abs() <= 1.5 || right_d.abs() <= 1.5 {
                    0.0
                } else {
                    0.5 * (left_d + right_d)
                };
                let move_px = (dx * dx + dy * dy).sqrt();
                let shed_frac = if move_px <= 1.2 {
                    0.0
                } else if dy.abs() > 3.0 {
                    (dy.abs() / 18.0 + move_px / 65.0).clamp(0.18, 0.90)
                } else {
                    ((move_px - 1.2) / 96.0).clamp(0.03, 0.36)
                };
                s.prev_x0 = s.x0;
                s.prev_x1 = s.x1;
                s.prev_y = s.y;
                s.x0 = r.x0;
                s.x1 = r.x1;
                s.y = r.y;
                s.is_taskbar = r.is_taskbar;
                s.dx = dx;
                s.dy = dy;
                s.vx = (dx / dt_p).clamp(-1600.0, 1600.0);
                s.vy = (dy / dt_p).clamp(-1600.0, 1600.0);
                s.shed_frac = shed_frac;
                s.slot_state = 1;
            }
        }

        // Pass 2: mark vanished/minimized windows as `lost_dump` (state 3) for 1 GPU step
        for (si, s) in self.ledges.iter_mut().enumerate() {
            if s.active && s.slot_state != 3 && !self.ledge_match_scratch[si] {
                s.prev_x0 = s.x0;
                s.prev_x1 = s.x1;
                s.prev_y = s.y;
                s.dx = 0.0;
                s.dy = 0.0;
                s.vx = 0.0;
                s.vy = 28.0;
                s.shed_frac = 1.0;
                s.slot_state = 3;
                self.ledge_match_scratch[si] = true;
            }
        }

        // Pass 3: place newly appeared windows only into truly empty slots
        for (ri, r) in raw.iter().enumerate() {
            if self.raw_matched_scratch[ri] {
                continue;
            }
            if let Some(slot) = self.ledges.iter_mut().find(|s| !s.active && s.slot_state == 0) {
                *slot = TrackedLedge {
                    hwnd: r.hwnd,
                    active: true,
                    is_taskbar: r.is_taskbar,
                    x0: r.x0,
                    x1: r.x1,
                    y: r.y,
                    prev_x0: r.x0,
                    prev_x1: r.x1,
                    prev_y: r.y,
                    dx: 0.0,
                    dy: 0.0,
                    vx: 0.0,
                    vy: 0.0,
                    shed_frac: 0.0,
                    slot_state: 2,
                };
            }
        }
    }

    /// Resets one-shot per-poll ledge shift/dump flags right after a GPU compute dispatch.
    pub fn consume_ledge_frame_deltas(&mut self) {
        for s in &mut self.ledges {
            match s.slot_state {
                3 => *s = TrackedLedge::default(),
                2 => {
                    s.slot_state = 1;
                    s.dx = 0.0;
                    s.dy = 0.0;
                    s.shed_frac = 0.0;
                }
                1 => {
                    s.dx = 0.0;
                    s.dy = 0.0;
                    s.shed_frac = 0.0;
                    s.prev_x0 = s.x0;
                    s.prev_x1 = s.x1;
                    s.prev_y = s.y;
                }
                _ => {}
            }
        }
    }

    pub fn pack_wake_arrays(&self) -> ([[f32; 4]; MAX_WAKE_NODES], [[f32; 4]; MAX_WAKE_NODES], u32) {
        let mut pos = [[0.0f32; 4]; MAX_WAKE_NODES];
        let mut vel = [[0.0f32; 4]; MAX_WAKE_NODES];
        let mut count = 0usize;
        for w in &self.wake_nodes {
            if w.active && w.age < 1.0 && count < MAX_WAKE_NODES {
                pos[count] = [w.x, w.y, w.radius, w.age];
                vel[count] = [w.vx, w.vy, w.spin_sign, 1.0 - w.age];
                count += 1;
            }
        }
        (pos, vel, count as u32)
    }

    pub fn pack_vortex_arrays(
        &self,
    ) -> ([[f32; 4]; MAX_VORTICES], [[f32; 4]; MAX_VORTICES], u32) {
        let mut pos = [[0.0f32; 4]; MAX_VORTICES];
        let mut meta = [[0.0f32; 4]; MAX_VORTICES];
        let mut count = 0usize;
        for v in &self.vortices {
            if !v.active || v.max_life <= 0.01 || count >= MAX_VORTICES {
                continue;
            }
            let t = (v.age / v.max_life).clamp(0.0, 1.0);
            let fade_in = (t / 0.22).clamp(0.0, 1.0);
            let fade_in_s = fade_in * fade_in * (3.0 - 2.0 * fade_in);
            let fade_out = ((1.0 - t) / 0.28).clamp(0.0, 1.0);
            let fade_out_s = fade_out * fade_out * (3.0 - 2.0 * fade_out);
            let env = fade_in_s * fade_out_s * v.peak_strength;
            // Final dispersal outward burst as the vortex collapses near end of life
            let burst = if t > 0.76 && t < 0.98 {
                let u = ((t - 0.76) / 0.22).clamp(0.0, 1.0);
                (u * std::f32::consts::PI).sin() * v.peak_strength
            } else {
                0.0
            };
            pos[count] = [v.x, v.y, v.radius, env];
            meta[count] = [v.vx, v.vy, v.spin_sign, burst];
            count += 1;
        }
        (pos, meta, count as u32)
    }

    pub fn pack_squall_uniform(&self) -> [f32; 4] {
        if !self.squall.active || self.squall.max_life <= 0.01 {
            return [0.0; 4];
        }
        let t = (self.squall.age / self.squall.max_life).clamp(0.0, 1.0);
        let env = (t * std::f32::consts::PI).sin().powf(0.75) * self.squall.peak_strength;
        [self.squall.front_x, self.squall.band_w, self.squall.dir_sign, env]
    }

    pub fn pack_shockwave_arrays(&self) -> ([[f32; 4]; MAX_SHOCKWAVES], u32) {
        let mut out = [[0.0f32; 4]; MAX_SHOCKWAVES];
        let mut count = 0usize;
        for sw in &self.shockwaves {
            if !sw.active || sw.max_radius <= 1.0 || count >= MAX_SHOCKWAVES {
                continue;
            }
            let frac = (sw.radius / sw.max_radius).clamp(0.0, 1.0);
            let env = (1.0 - frac).powf(1.25);
            out[count] = [sw.x, sw.y, sw.radius, env];
            count += 1;
        }
        (out, count as u32)
    }

    pub fn has_active_drift_disturbance(&self) -> bool {
        self.squall.active
            || self.shockwaves.iter().any(|sw| sw.active)
            || self.audio_bounce_env > 0.28
    }

    pub fn pack_ledge_compute_arrays(&self) -> ([[f32; 4]; MAX_LEDGES], [[f32; 4]; MAX_LEDGES], u32) {
        let mut rects = [[0.0f32; 4]; MAX_LEDGES];
        let mut motions = [[0.0f32; 4]; MAX_LEDGES];
        let mut active_count = 0u32;
        for (i, s) in self.ledges.iter().enumerate() {
            rects[i] = [s.x0, s.y, s.x1, s.slot_state as f32];
            if s.slot_state == 3 {
                motions[i] = [s.prev_x0, s.prev_x1, s.prev_y, s.shed_frac];
            } else {
                motions[i] = [s.dx, s.dy, s.vx, s.shed_frac];
            }
            if s.slot_state != 0 {
                active_count = (i + 1) as u32;
            }
        }
        (rects, motions, active_count)
    }

    pub fn pack_ledge_render_array(&self) -> ([[f32; 4]; MAX_LEDGES], u32) {
        let mut out = [[0.0f32; 4]; MAX_LEDGES];
        let mut count = 0u32;
        for (i, s) in self.ledges.iter().enumerate() {
            if s.active && (s.slot_state == 1 || s.slot_state == 2) && s.x1 - s.x0 >= 8.0 {
                out[i] = [s.x0, s.y, s.x1, 1.0];
                count = (i + 1) as u32;
            }
        }
        (out, count)
    }

    pub fn reset_glass_drops(&mut self) {
        for d in &mut self.glass_drops {
            *d = GlassDrop::default();
        }
    }

    fn spawn_glass_drop(&mut self, idx: usize, settings: &Settings, initial_phase: bool) {
        let w = self.width.max(64.0);
        let h = self.height.max(64.0);
        let aspect = w / h;
        let band_n = settings.cond_width.max(0.06);
        let side_margin = ((band_n / aspect) * w).clamp(24.0, (w * 0.42).max(24.0));
        let top_margin = (band_n * h).clamp(24.0, (h * 0.36).max(24.0));

        let rx = self.next_rand();
        let ry = self.next_rand();
        let r_size = self.next_rand();
        let r_life = self.next_rand();
        let region = self.next_rand();

        let (x, y) = if region < 0.42 {
            // Left frosted belt
            (8.0 + rx * side_margin * 0.88, 12.0 + ry * (h * 0.68))
        } else if region < 0.84 {
            // Right frosted belt
            (
                w - 8.0 - rx * side_margin * 0.88,
                12.0 + ry * (h * 0.68),
            )
        } else {
            // Top frosted corners
            let side_x = if rx < 0.5 {
                rx * 2.0 * side_margin * 1.15
            } else {
                w - (rx - 0.5) * 2.0 * side_margin * 1.15
            };
            (side_x.clamp(8.0, (w - 8.0).max(8.0)), 8.0 + ry * top_margin * 0.72)
        };

        let style_rad_mul = match settings.cond_style {
            CondensationStyle::FineMist => 0.74,
            CondensationStyle::DewBeads => 1.0,
            CondensationStyle::HeavyStreams => 1.24,
            CondensationStyle::ThawFilm => 1.12,
        };
        let drop_scale = settings.cond_drop_scale.clamp(0.45, 1.80) * style_rad_mul;
        let radius = ((3.4 + r_size * 4.4) * drop_scale).clamp(2.2, 11.5);
        let max_life = 4.5 + r_life * 5.0;
        let init_life = if initial_phase { r_life * max_life * 0.5 } else { 0.0 };
        self.glass_drops[idx] = GlassDrop {
            x,
            y,
            prev_x: x,
            prev_y: y,
            radius,
            vy: 6.0 + r_size * 12.0,
            vx: 0.0,
            alpha: 0.0,
            stick_timer: if initial_phase { 0.05 } else { 0.2 + self.next_rand() * 1.1 },
            move_timer: 0.35 + self.next_rand() * 0.7,
            life: init_life,
            max_life,
            wobble_phase: self.next_rand() * std::f32::consts::TAU,
            active: true,
        };
    }

    pub fn update_glass_drops(&mut self, dt: f32, time: f32, settings: &Settings) {
        let enabled = settings.frost_mode.has_condensation()
            && settings.frost_drips_enabled
            && settings.frost_drips_amount > 0.01;
        if !enabled {
            for d in &mut self.glass_drops {
                d.active = false;
            }
            return;
        }

        let style_count_mul = match settings.cond_style {
            CondensationStyle::FineMist => 0.65,
            CondensationStyle::DewBeads => 1.0,
            CondensationStyle::HeavyStreams => 1.35,
            CondensationStyle::ThawFilm => 0.90,
        };
        let style_speed_mul = match settings.cond_style {
            CondensationStyle::FineMist => 0.80,
            CondensationStyle::DewBeads => 1.0,
            CondensationStyle::HeavyStreams => 1.22,
            CondensationStyle::ThawFilm => 1.12,
        };
        let target_count = ((26.0
            * style_count_mul
            * (settings.frost_drips_amount / 1.5).clamp(0.0, 1.0))
        .round() as usize)
            .clamp(3, MAX_GLASS_DROPS);
        let dt_c = dt.clamp(0.001, 0.05);
        let speed_scale = (0.75 + settings.frost_drips_amount * 0.45) * style_speed_mul;
        let wind_hint = self.effective_wind(settings).clamp(-140.0, 140.0) * 0.055;
        let audio_glass_shake = settings.audio_react_enabled
            && settings.audio_react_glass
            && self.audio.active
            && self.audio_bounce_env > 0.36;
        let audio_shake_env = self.audio_bounce_env;
        let audio_pan = self.audio.pan;

        for i in 0..MAX_GLASS_DROPS {
            if i >= target_count {
                self.glass_drops[i].active = false;
                continue;
            }
            if !self.glass_drops[i].active {
                self.spawn_glass_drop(i, settings, true);
            }

            let d_life = self.glass_drops[i].life + dt_c;
            if d_life >= self.glass_drops[i].max_life || self.glass_drops[i].y >= self.height - 6.0
            {
                self.spawn_glass_drop(i, settings, false);
                continue;
            }

            let r1 = self.next_rand();
            let r2 = self.next_rand();
            let d = &mut self.glass_drops[i];
            d.prev_x = d.x;
            d.prev_y = d.y;
            d.life = d_life;

            if d.stick_timer > 0.0 {
                d.stick_timer -= dt_c;
                if audio_glass_shake {
                    // Bass vibration breaks droplet surface tension so beads break loose on kicks
                    d.stick_timer -= dt_c * audio_shake_env * 2.6;
                }
                // Stick-creep: droplet gathers moisture while slowly oozing down
                d.radius = (d.radius + dt_c * 0.22).min(9.2);
                let target_vy = 4.5 + d.radius * 0.9;
                d.vy += (target_vy - d.vy) * (dt_c * 8.0).min(1.0);
                d.vx *= 0.88;
                if d.stick_timer <= 0.0 {
                    d.move_timer = 0.28 + r1 * 0.85;
                }
            } else {
                d.move_timer -= dt_c;
                let grav_vy = (42.0 + d.radius * 18.0 + r1 * 28.0) * speed_scale;
                d.vy += (grav_vy - d.vy) * (dt_c * 6.5).min(1.0);
                if audio_glass_shake {
                    d.vy += audio_shake_env * 46.0 * dt_c;
                }
                let sway = (time * 3.4 + d.wobble_phase + d.y * 0.025).sin() * 14.0
                    + (r2 - 0.5) * 18.0
                    + wind_hint
                    + if audio_glass_shake { audio_pan * 18.0 } else { 0.0 };
                d.vx += (sway - d.vx) * (dt_c * 6.0).min(1.0);
                d.radius = (d.radius - dt_c * 0.14).max(2.6);
                if d.move_timer <= 0.0 {
                    d.stick_timer = 0.18 + r2 * 0.85;
                }
            }

            d.x = (d.x + d.vx * dt_c).clamp(6.0, (self.width - 6.0).max(6.0));
            d.y += d.vy * dt_c;

            let fade_in = (d.life / 0.35).min(1.0);
            let fade_out = ((d.max_life - d.life) / 0.70)
                .min((self.height - 6.0 - d.y) / 36.0)
                .clamp(0.0, 1.0);
            d.alpha = fade_in * fade_out;
        }
    }

    pub fn pack_glass_drops_arrays(&self) -> ([[f32; 4]; MAX_GLASS_DROPS], [[f32; 4]; MAX_GLASS_DROPS], u32) {
        let mut drops = [[0.0f32; 4]; MAX_GLASS_DROPS];
        let mut prevs = [[0.0f32; 4]; MAX_GLASS_DROPS];
        let mut count = 0usize;
        for d in &self.glass_drops {
            if d.active && d.alpha > 0.02 && count < MAX_GLASS_DROPS {
                drops[count] = [d.x, d.y, d.radius, d.alpha];
                prevs[count] = [d.prev_x, d.prev_y, (d.vy / 120.0).clamp(0.1, 1.6), d.vx];
                count += 1;
            }
        }
        (drops, prevs, count as u32)
    }

    pub fn rebuild_garland(&mut self, settings: &Settings) {
        let tr = self.tree_rect(settings);
        let work_rect = self.effective_work_rect(settings);
        let (wires, bulbs) = generate_garland_geometry(work_rect, tr, settings);
        self.wire_segments = wires;
        self.bulbs = bulbs;
        self.wire_dirty = true;
    }

    pub fn evaluate_bulbs_into(
        &self,
        t: f32,
        settings: &Settings,
        out: &mut Vec<EvaluatedBulb>,
        palette_scratch: &mut Vec<[f32; 3]>,
    ) {
        evaluate_bulb_list_into(&self.bulbs, t, settings, out, palette_scratch);

        let mix_k = self.audio_garland_mix.clamp(0.0, 1.0);
        if mix_k <= 0.002 || out.is_empty() {
            return;
        }

        let sens = settings.audio_react_sensitivity.clamp(0.0, 1.5);
        if sens <= 0.01 {
            return;
        }

        let [wx0, _, wx1, _] = self.effective_work_rect(settings);
        let span_x = (wx1 - wx0).max(1.0);
        let total_n = out.len().max(1);
        let denom_n = (total_n.saturating_sub(1)).max(1) as f32;
        let horizontal_layout = matches!(
            settings.garland_layout,
            GarlandLayout::TopDraped | GarlandLayout::TopStraight | GarlandLayout::TopIcicles
        );
        let is_icicles = settings.garland_layout == GarlandLayout::TopIcicles;
        let pal_multi = palette_scratch.len() >= 2;

        let bass = self.audio.bass;
        let mid = self.audio.mid;
        let treble = self.audio.treble;
        let pan = self.audio.pan;

        for (idx, eb) in out.iter_mut().enumerate() {
            let base_i = eb.intensity;
            let base_rgb = eb.rgb;
            let b_def = self.bulbs.get(idx);
            let seq = b_def.map(|b| b.seq as f32).unwrap_or(idx as f32);
            let strand_depth = b_def.map(|b| b.strand_depth).unwrap_or(0.0);
            let x_norm = ((eb.x - wx0) / span_x).clamp(0.0, 1.0);
            let seq_norm = (idx as f32) / denom_n;
            let pos_norm = if horizontal_layout { x_norm } else { seq_norm };
            let side_sign = x_norm * 2.0 - 1.0; // -1 = left, +1 = right
            let stereo_gain = (1.0 + pan * side_sign * 0.28).clamp(0.68, 1.32);

            // Expanding beat ripples along the garland
            let mut ripple_sum = 0.0f32;
            let ripple_w = if settings.audio_react_mode == AudioReactMode::Ambient {
                0.20
            } else {
                0.11
            };
            for r in &self.beat_ripples {
                if !r.active {
                    continue;
                }
                let d_edge = ((pos_norm - r.origin_norm).abs() - r.radius_norm).abs();
                if d_edge < ripple_w {
                    let u = 1.0 - d_edge / ripple_w;
                    let su = u * u * (3.0 - 2.0 * u);
                    ripple_sum += su * r.strength;
                }
            }
            ripple_sum = ripple_sum.min(1.4);

            // Crisp hi-hat / treble sparkle on individual hashed bulbs
            let treble_glint = if treble > 0.14 {
                let tw = ((t * 14.5 + seq * 3.71).sin() * (t * 9.7 - seq * 5.13).cos()).max(0.0);
                let tw4 = tw * tw * tw * tw;
                tw4 * treble * sens
            } else {
                0.0
            };

            match settings.audio_react_mode {
                AudioReactMode::Spectrum => {
                    let eq_layout = settings.audio_eq_layout;
                    let peak_on = settings.audio_eq_peak_hold;
                    let mut peak_dot = 0.0f32;

                    let (freq_t, band_val, eq_inten, color_pos) = match eq_layout {
                        AudioEqLayout::VuMeter => {
                            let vu_level = ((self.audio.level * 0.72 + bass * 0.38) * sens * 1.08)
                                .clamp(0.0, 1.05);
                            let vu_peak = ((self.audio.peak_level * 0.78 + bass * 0.28) * sens * 1.05)
                                .max(vu_level)
                                .clamp(0.0, 1.0);
                            if is_icicles {
                                let fill = ((vu_level * 1.08 - strand_depth) / 0.24).clamp(0.0, 1.0);
                                if peak_on && vu_peak > 0.10 {
                                    let dp = (strand_depth - vu_peak).abs();
                                    peak_dot = (1.0 - dp / 0.16).clamp(0.0, 1.0);
                                }
                                let inten = 0.05 + eb.intensity * 0.06 + fill * (0.58 + vu_level * 0.44);
                                (strand_depth, vu_level, inten, strand_depth)
                            } else {
                                let dist = (pos_norm * 2.0 - 1.0).abs().clamp(0.0, 1.0);
                                let fill = ((vu_level * 1.05 - dist) / 0.16).clamp(0.0, 1.0);
                                if peak_on && vu_peak > 0.08 {
                                    let dp = (dist - vu_peak).abs();
                                    peak_dot = (1.0 - dp / 0.065).clamp(0.0, 1.0);
                                }
                                let inten = 0.06 + eb.intensity * 0.06 + fill * (0.62 + vu_level * 0.42);
                                (dist, fill * vu_level, inten, dist)
                            }
                        }
                        AudioEqLayout::LeftToRight
                        | AudioEqLayout::CenterSym
                        | AudioEqLayout::StereoSplit => {
                            let (f_t, raw_b, raw_p, gain_mul) = match eq_layout {
                                AudioEqLayout::LeftToRight => {
                                    let ft = pos_norm;
                                    (
                                        ft,
                                        sample_band_array(&self.audio.bands, ft),
                                        sample_band_array(&self.audio.peak_bands, ft),
                                        1.0,
                                    )
                                }
                                AudioEqLayout::StereoSplit => {
                                    if pos_norm < 0.5 {
                                        let ft = ((0.5 - pos_norm) * 2.0).clamp(0.0, 1.0);
                                        let bl = sample_band_array(&self.audio.bands_l, ft);
                                        let bm = sample_band_array(&self.audio.bands, ft).max(0.01);
                                        let pm = sample_band_array(&self.audio.peak_bands, ft);
                                        let pl = (pm * (bl / bm).clamp(0.45, 1.45))
                                            .max(bl)
                                            .clamp(0.0, 1.0);
                                        (ft, bl, pl, 1.0)
                                    } else {
                                        let ft = ((pos_norm - 0.5) * 2.0).clamp(0.0, 1.0);
                                        let br = sample_band_array(&self.audio.bands_r, ft);
                                        let bm = sample_band_array(&self.audio.bands, ft).max(0.01);
                                        let pm = sample_band_array(&self.audio.peak_bands, ft);
                                        let pr = (pm * (br / bm).clamp(0.45, 1.45))
                                            .max(br)
                                            .clamp(0.0, 1.0);
                                        (ft, br, pr, 1.0)
                                    }
                                }
                                _ => {
                                    let ft = (pos_norm * 2.0 - 1.0).abs().clamp(0.0, 1.0);
                                    (
                                        ft,
                                        sample_band_array(&self.audio.bands, ft),
                                        sample_band_array(&self.audio.peak_bands, ft),
                                        stereo_gain,
                                    )
                                }
                            };
                            let b_val = (raw_b * sens * gain_mul * 1.05).clamp(0.0, 1.15);
                            let p_val = (raw_p * sens * gain_mul * 1.05)
                                .max(b_val)
                                .clamp(0.0, 1.15);

                            if is_icicles {
                                // Hanging icicle lianas act like vertical studio EQ columns with floating Peak-Hold bead!
                                let col_fill = ((b_val * 1.08 - strand_depth) / 0.26).clamp(0.0, 1.0);
                                if peak_on && p_val > 0.12 {
                                    let dp = (strand_depth - p_val.clamp(0.0, 1.0)).abs();
                                    peak_dot = (1.0 - dp / 0.18).clamp(0.0, 1.0);
                                }
                                let inten = 0.06 + eb.intensity * 0.07 + col_fill * (0.58 + b_val * 0.45);
                                (f_t, b_val, inten, strand_depth)
                            } else {
                                // Horizontal/perimeter/tree EQ: Peak-Hold gently lingers above falling bands
                                if peak_on && p_val > b_val + 0.06 {
                                    peak_dot = ((p_val - b_val) * 1.35).clamp(0.0, 0.72);
                                }
                                let inten = 0.08 + eb.intensity * 0.10 + b_val * 0.86;
                                (f_t, b_val, inten, b_val.clamp(0.0, 1.0))
                            }
                        }
                    };

                    eb.intensity = (eq_inten
                        + peak_dot * 0.62
                        + ripple_sum * 0.30
                        + treble_glint * 0.44)
                        .clamp(0.04, 1.20);

                    match settings.audio_eq_color_mode {
                        AudioEqColorMode::GarlandPalette => {
                            if pal_multi {
                                let spec_col = sample_palette_smooth(
                                    palette_scratch,
                                    freq_t * (palette_scratch.len() as f32) + t * 0.14,
                                );
                                for c in 0..3 {
                                    eb.rgb[c] = eb.rgb[c] * 0.60 + spec_col[c] * 0.40;
                                }
                            }
                        }
                        AudioEqColorMode::FrequencyGradient => {
                            eb.rgb = spectrum_gradient_rgb(freq_t);
                        }
                        AudioEqColorMode::ThermalVu => {
                            eb.rgb = thermal_vu_rgb(color_pos);
                        }
                    }

                    let hot = ((band_val - 0.62) * 0.42
                        + peak_dot * 0.78
                        + ripple_sum * 0.22
                        + treble_glint * 0.44)
                        .clamp(0.0, 0.78);
                    if hot > 0.005 {
                        let peak_tint = [1.0, 0.99, 0.96];
                        for c in 0..3 {
                            eb.rgb[c] =
                                (eb.rgb[c] + (peak_tint[c] - eb.rgb[c]) * hot).clamp(0.0, 1.0);
                        }
                    }
                }
                AudioReactMode::Rhythm => {
                    let base_mul = (0.62 + (bass * 0.32 + mid * 0.16) * sens) * stereo_gain;
                    let modulated = eb.intensity * base_mul
                        + ripple_sum * 0.58
                        + treble_glint * 0.72;
                    eb.intensity = modulated.clamp(0.05, 1.22);

                    // Subtle warm breath on mids/bass + crisp white flash on beat ripples & hi-hats
                    let flash = (ripple_sum * 0.34 + treble_glint * 0.52).clamp(0.0, 0.62);
                    if flash > 0.005 {
                        let tint = if treble_glint > ripple_sum * 0.6 {
                            [0.94, 0.98, 1.0]
                        } else {
                            [1.0, 0.97, 0.90]
                        };
                        for c in 0..3 {
                            eb.rgb[c] = (eb.rgb[c] + (tint[c] - eb.rgb[c]) * flash).clamp(0.0, 1.0);
                        }
                    }
                }
                AudioReactMode::Ambient => {
                    let breath = 0.80 + (bass * 0.22 + mid * 0.24) * sens;
                    let modulated = eb.intensity * breath * (0.92 + 0.08 * stereo_gain)
                        + ripple_sum * 0.30
                        + treble_glint * 0.32;
                    eb.intensity = modulated.clamp(0.06, 1.22);
                    let glow_tint = (ripple_sum * 0.16 + treble_glint * 0.22).clamp(0.0, 0.32);
                    if glow_tint > 0.005 {
                        for c in 0..3 {
                            eb.rgb[c] = (eb.rgb[c] + (1.0 - eb.rgb[c]) * glow_tint).clamp(0.0, 1.0);
                        }
                    }
                }
            }

            // Smooth crossfade between normal garland light and audio-reactive light
            if mix_k < 0.999 {
                eb.intensity = base_i + (eb.intensity - base_i) * mix_k;
                for c in 0..3 {
                    eb.rgb[c] = (base_rgb[c] + (eb.rgb[c] - base_rgb[c]) * mix_k).clamp(0.0, 1.0);
                }
            }
        }
    }
}

pub fn generate_garland_geometry(
    work_rect: [f32; 4],
    tr: TreeRect,
    settings: &Settings,
) -> (Vec<WireSegment>, Vec<BulbDef>) {
    let mut wire_segments = Vec::new();
    let mut bulbs = Vec::new();

    let [wx0, wy0, wx1, wy1] = work_rect;
    let is_ribbon = matches!(
        settings.garland_style,
        GarlandStyle::LedStrip | GarlandStyle::NeonTube
    );
    let show_wire = settings.garland_wire_style != WireStyle::Hidden || is_ribbon;
    let base_step = (36.0 / settings.garland_density.max(0.4)).clamp(18.0, 64.0);
    let step = match settings.garland_style {
        GarlandStyle::NeonTube => (base_step * 0.72).clamp(15.0, 48.0),
        GarlandStyle::LedStrip => (base_step * 0.80).clamp(16.0, 52.0),
        _ => base_step,
    };
    let bulb_scale = settings.garland_bulb_scale.clamp(0.50, 2.20);
    let sag_scale = settings.garland_sag.clamp(0.0, 2.0);
    let micro_lead_mult = if settings.garland_wire_material == WireMaterial::MicroLeads {
        1.25
    } else {
        1.0
    };
    let socket_top_local = match settings.garland_style {
        GarlandStyle::LedStrip | GarlandStyle::NeonTube => 0.0,
        GarlandStyle::Dewdrop => 3.4,
        GarlandStyle::Globe => 6.8,
        GarlandStyle::Crystal => 7.2,
        GarlandStyle::Vintage => 7.2,
        GarlandStyle::Icicle => 7.4,
    };
    let visible_lead_base = match settings.garland_style {
        GarlandStyle::LedStrip | GarlandStyle::NeonTube => 0.0,
        GarlandStyle::Dewdrop => 5.0 * micro_lead_mult,
        GarlandStyle::Globe => 6.4 * micro_lead_mult,
        GarlandStyle::Crystal => 7.0 * micro_lead_mult,
        GarlandStyle::Vintage => 7.4 * micro_lead_mult,
        GarlandStyle::Icicle => 6.0 * micro_lead_mult,
    };
    let lead_len = visible_lead_base * bulb_scale.clamp(0.65, 1.55);
    let socket_off = socket_top_local * bulb_scale;
    // Distance from main carrier wire anchor to bulb center (hangs strictly BELOW the wire)
    let drop_center = if is_ribbon { 0.0 } else { lead_len + socket_off };
    // Drop-lead wire ends cleanly at the top of the socket (+1.2px tuck so zero gap, never piercing bulb glass)
    let drop_wire_end = if is_ribbon {
        0.0
    } else {
        lead_len + 1.2 * bulb_scale.clamp(0.65, 1.45)
    };

    let push_polyline = |segs: &mut Vec<WireSegment>, pts: &[(f32, f32, f32)], is_drop: bool| {
        if !show_wire {
            return;
        }
        for w in pts.windows(2) {
            segs.push(WireSegment {
                x0: w[0].0,
                y0: w[0].1,
                w0: w[0].2,
                x1: w[1].0,
                y1: w[1].1,
                w1: w[1].2,
                is_drop,
            });
        }
    };

    match settings.garland_layout {
        GarlandLayout::TopDraped => {
            let x_start = wx0 + 10.0;
            let x_end = (wx1 - 10.0).max(x_start + 60.0);
            let span = x_end - x_start;
            let arches = ((span / 260.0).round() as usize).max(1);
            let arch_w = span / (arches as f32);
            let max_sag = 42.0 * sag_scale;

            let eval_drape = |x: f32| -> (f32, f32) {
                let rel = ((x - x_start) / arch_w).clamp(0.0, arches as f32);
                let mut u = rel.fract();
                if rel >= arches as f32 - 1e-4 {
                    u = 1.0;
                }
                let sag_t = (4.0 * u * (1.0 - u)).clamp(0.0, 1.0);
                let y = wy0 + 8.0 + sag_t * max_sag;
                let base_w = sag_t.powf(0.85) * 0.72;
                (y, base_w)
            };

            if show_wire {
                let wire_samples = ((span / 12.0).ceil() as usize).clamp(16, 480);
                let mut wire_pts = Vec::with_capacity(wire_samples + 1);
                for s in 0..=wire_samples {
                    let frac = s as f32 / wire_samples as f32;
                    let x = x_start + frac * span;
                    let (y, base_w) = eval_drape(x);
                    wire_pts.push((x, y, base_w));
                }
                push_polyline(&mut wire_segments, &wire_pts, false);
            }

            let mut x = wx0 + 18.0f32;
            let mut idx = 0usize;
            while x <= wx1 - 18.0 {
                let (y, base_w) = eval_drape(x);
                let tip_w = if is_ribbon { base_w } else { base_w + 0.25 };
                let by = y + drop_center;
                if show_wire && drop_wire_end > 0.5 {
                    wire_segments.push(WireSegment {
                        x0: x,
                        y0: y,
                        w0: base_w,
                        x1: x,
                        y1: y + drop_wire_end,
                        w1: tip_w,
                        is_drop: true,
                    });
                }
                bulbs.push(BulbDef {
                    x,
                    y: by,
                    sway: tip_w,
                    color_idx: idx,
                    seq: idx,
                    strand_depth: 0.0,
                });
                idx += 1;
                x += step;
            }
        }
        GarlandLayout::TopIcicles => {
            if show_wire {
                wire_segments.push(WireSegment {
                    x0: wx0,
                    y0: wy0 + 8.0,
                    w0: 0.0,
                    x1: wx1,
                    y1: wy0 + 8.0,
                    w1: 0.0,
                    is_drop: false,
                });
            }
            let min_b = settings.garland_icicle_min_bulbs.clamp(1, 12) as usize;
            let max_b = settings.garland_icicle_max_bulbs.clamp(min_b as u32, 14) as usize;
            let rand_k = settings.garland_icicle_randomness.clamp(0.0, 1.0);
            let seed = settings.garland_icicle_seed;
            let base_step_y = (26.0 * bulb_scale.clamp(0.85, 1.35)).max(24.0);
            let max_y = (wy1 - 24.0 - socket_off).max(wy0 + 42.0);
            let max_fit_bulbs =
                (((max_y - (wy0 + 18.0)) / base_step_y).floor() as isize + 1).clamp(1, 14) as usize;
            let eff_max = max_b.min(max_fit_bulbs);
            let eff_min = min_b.min(eff_max);

            let mut seq = 0usize;
            let mut strand_idx = 0usize;
            let mut x = wx0 + 22.0f32;
            while x <= wx1 - 22.0 {
                // Blend rhythmic wave curtain (randomness=0) into organic randomized lianas (randomness=1)
                let wave_t = 0.5 - 0.5 * ((strand_idx as f32) * 0.92).cos();
                let rand_t = icicle_hash01(strand_idx, seed, 1);
                let len_t = (wave_t * (1.0 - rand_k) + rand_t * rand_k).clamp(0.0, 1.0);
                let count = if eff_max <= eff_min {
                    eff_min
                } else {
                    eff_min
                        + ((len_t * ((eff_max - eff_min) as f32)).round() as usize)
                            .min(eff_max - eff_min)
                };
                let step_jitter = 1.0 + (icicle_hash01(strand_idx, seed, 2) - 0.5) * 0.24 * rand_k;
                let start_jitter = (icicle_hash01(strand_idx, seed, 3) - 0.5) * 7.0 * rand_k;
                let trunk_step = (base_step_y * step_jitter).max(20.0);

                let mut strand_pts = Vec::with_capacity(count + 1);
                strand_pts.push((x, wy0 + 8.0, 0.0));
                for b in 0..count {
                    let anchor_y = (wy0 + 18.0 + start_jitter + (b as f32) * trunk_step)
                        .clamp(wy0 + 14.0, max_y);
                    let w = (((anchor_y - (wy0 + 8.0)) / 105.0).max(0.0).powf(0.92)).clamp(0.0, 1.75);
                    let depth_norm = if count <= 1 {
                        0.0
                    } else {
                        (b as f32) / ((count - 1) as f32)
                    };
                    if is_ribbon {
                        strand_pts.push((x, anchor_y, w));
                        bulbs.push(BulbDef {
                            x,
                            y: anchor_y,
                            sway: w,
                            color_idx: strand_idx + b,
                            seq,
                            strand_depth: depth_norm,
                        });
                    } else if b + 1 == count {
                        // Bottom-most bulb hangs cleanly at the very tip of the vertical strand
                        let tip_w = (w + 0.14).clamp(0.0, 1.85);
                        strand_pts.push((x, anchor_y + 1.2, tip_w));
                        bulbs.push(BulbDef {
                            x,
                            y: anchor_y + socket_off,
                            sway: tip_w,
                            color_idx: strand_idx + b,
                            seq,
                            strand_depth: depth_norm,
                        });
                    } else {
                        // Intermediate bulbs branch off the trunk on short side-hanging leads so wire never cuts glass
                        strand_pts.push((x, anchor_y, w));
                        let side = if (strand_idx + b) % 2 == 0 { 1.0 } else { -1.0 };
                        let off_x = side * (5.2 * bulb_scale.clamp(0.75, 1.35));
                        let off_lead = (lead_len * 0.62).max(4.0);
                        let tip_w = (w + 0.12).clamp(0.0, 1.85);
                        if show_wire {
                            wire_segments.push(WireSegment {
                                x0: x,
                                y0: anchor_y,
                                w0: w,
                                x1: x + off_x,
                                y1: anchor_y + off_lead + 1.0,
                                w1: tip_w,
                                is_drop: true,
                            });
                        }
                        bulbs.push(BulbDef {
                            x: x + off_x,
                            y: anchor_y + off_lead + socket_off,
                            sway: tip_w,
                            color_idx: strand_idx + b,
                            seq,
                            strand_depth: depth_norm,
                        });
                    }
                    seq += 1;
                }
                push_polyline(&mut wire_segments, &strand_pts, !is_ribbon);
                strand_idx += 1;
                x += step * 1.15;
            }
        }
        GarlandLayout::TopStraight => {
            if show_wire {
                wire_segments.push(WireSegment {
                    x0: wx0,
                    y0: wy0 + 10.0,
                    w0: 0.0,
                    x1: wx1,
                    y1: wy0 + 10.0,
                    w1: 0.0,
                    is_drop: false,
                });
            }
            let mut x = wx0 + 18.0f32;
            let mut idx = 0usize;
            while x <= wx1 - 18.0 {
                let by = wy0 + 10.0 + drop_center;
                let tip_w = if is_ribbon { 0.0 } else { 0.24 };
                if show_wire && drop_wire_end > 0.5 {
                    wire_segments.push(WireSegment {
                        x0: x,
                        y0: wy0 + 10.0,
                        w0: 0.0,
                        x1: x,
                        y1: wy0 + 10.0 + drop_wire_end,
                        w1: tip_w,
                        is_drop: true,
                    });
                }
                bulbs.push(BulbDef {
                    x,
                    y: by,
                    sway: tip_w,
                    color_idx: idx,
                    seq: idx,
                    strand_depth: 0.0,
                });
                idx += 1;
                x += step;
            }
        }
        GarlandLayout::Perimeter => {
            let x_l = wx0 + 14.0;
            let x_r = (wx1 - 14.0).max(x_l + 60.0);
            let y_t = wy0 + 12.0;
            let bottom_margin = if is_ribbon { 14.0 } else { (14.0 + drop_center * 0.72).min(38.0) };
            let y_b = (wy1 - bottom_margin).max(y_t + 60.0);
            let top_sag = 22.0 * sag_scale;
            let side_sag = 12.0 * sag_scale;

            // side_id: 0 = top, 1 = right, 2 = bottom, 3 = left
            let sample_edge = |pts: &mut Vec<(f32, f32, f32, u8)>, dense: bool| {
                let ds = if dense { 14.0 } else { step };
                let mut x = x_l;
                while x <= x_r {
                    let sag = (((x - wx0) / 230.0) * std::f32::consts::PI).sin().abs();
                    pts.push((x, y_t + sag * top_sag, sag * 0.36, 0));
                    x += ds;
                }
                let mut y = y_t + 26.0;
                while y <= y_b {
                    let sag = (((y - wy0) / 230.0) * std::f32::consts::PI).sin().abs();
                    pts.push((x_r - sag * side_sag, y, sag * 0.22, 1));
                    y += ds;
                }
                let mut x2 = x_r - 24.0;
                while x2 >= x_l {
                    pts.push((x2, y_b, 0.06, 2));
                    x2 -= ds;
                }
                let mut y2 = y_b - 24.0;
                while y2 >= y_t + 26.0 {
                    let sag = (((y2 - wy0) / 230.0) * std::f32::consts::PI).sin().abs();
                    pts.push((x_l + sag * side_sag, y2, sag * 0.22, 3));
                    y2 -= ds;
                }
            };

            if show_wire {
                let mut wire_raw = Vec::new();
                sample_edge(&mut wire_raw, true);
                if !wire_raw.is_empty() {
                    wire_raw.push(wire_raw[0]);
                    let wire_pts: Vec<(f32, f32, f32)> =
                        wire_raw.into_iter().map(|(x, y, w, _)| (x, y, w)).collect();
                    push_polyline(&mut wire_segments, &wire_pts, false);
                }
            }
            let perim_lead = lead_len * 0.80;
            let perim_wire_end = perim_lead + 1.1 * bulb_scale.clamp(0.65, 1.45);
            let mut bulb_pts = Vec::new();
            sample_edge(&mut bulb_pts, false);
            for (i, &(bx, by, w, side_id)) in bulb_pts.iter().enumerate() {
                if !is_ribbon {
                    let (dx_dir, dy_dir, scale_k) = match side_id {
                        0 => (0.0f32, 1.0f32, 1.0f32),
                        1 => (-0.42f32, 0.90f32, 0.82f32),
                        3 => (0.42f32, 0.90f32, 0.82f32),
                        _ => (0.0f32, 1.0f32, 0.65f32),
                    };
                    let lead_x = dx_dir * perim_lead * scale_k;
                    let lead_y = dy_dir * perim_lead * scale_k;
                    let wire_x = dx_dir * perim_wire_end * scale_k;
                    let wire_y = dy_dir * perim_wire_end * scale_k;
                    let final_x = bx + lead_x;
                    let final_y = by + lead_y + socket_off;
                    let final_w = w + 0.18;
                    if show_wire {
                        wire_segments.push(WireSegment {
                            x0: bx,
                            y0: by,
                            w0: w,
                            x1: bx + wire_x,
                            y1: by + wire_y,
                            w1: final_w,
                            is_drop: true,
                        });
                    }
                    bulbs.push(BulbDef {
                        x: final_x,
                        y: final_y,
                        sway: final_w,
                        color_idx: i,
                        seq: i,
                        strand_depth: 0.0,
                    });
                } else {
                    bulbs.push(BulbDef {
                        x: bx,
                        y: by,
                        sway: w,
                        color_idx: i,
                        seq: i,
                        strand_depth: 0.0,
                    });
                }
            }
        }
        GarlandLayout::AroundTree => {
            let count = (26.0 * settings.garland_density).round().max(10.0) as usize;
            let eval_pt = |t: f32| -> (f32, f32, f32) {
                let angle = std::f32::consts::PI * 0.92 + t * std::f32::consts::PI * 1.16;
                let sag = (t * std::f32::consts::PI * 4.0).sin() * 6.0;
                let px = tr.x + tr.w * 0.5 + angle.cos() * (tr.w * 0.56);
                let py = tr.y + tr.h * 0.52 + angle.sin() * (tr.h * 0.54) + sag;
                let w = 0.06 + (t * std::f32::consts::PI).sin() * 0.22;
                (px, py, w)
            };
            if show_wire {
                let w_steps = (count * 2).max(40);
                let mut pts = Vec::with_capacity(w_steps + 1);
                for i in 0..=w_steps {
                    pts.push(eval_pt(i as f32 / w_steps as f32));
                }
                push_polyline(&mut wire_segments, &pts, false);
            }
            let tree_lead = lead_len * 0.58;
            let tree_wire_end = tree_lead + 1.1 * bulb_scale.clamp(0.65, 1.4);
            for i in 0..=count {
                let (px, py, w) = eval_pt(i as f32 / count as f32);
                let (by, bw) = if is_ribbon {
                    (py, w)
                } else {
                    let tip_w = w + 0.14;
                    if show_wire {
                        wire_segments.push(WireSegment {
                            x0: px,
                            y0: py,
                            w0: w,
                            x1: px,
                            y1: py + tree_wire_end,
                            w1: tip_w,
                            is_drop: true,
                        });
                    }
                    (py + tree_lead + socket_off, tip_w)
                };
                bulbs.push(BulbDef {
                    x: px,
                    y: by,
                    sway: bw,
                    color_idx: i,
                    seq: i,
                    strand_depth: 0.0,
                });
            }
        }
        GarlandLayout::SpiralTree => {
            let count = (30.0 * settings.garland_density).round().max(14.0) as usize;
            let eval_pt = |t: f32| -> (f32, f32, f32) {
                let half_w = tr.w * (0.09 + t * 0.36);
                let sweep = (t * std::f32::consts::PI * 4.5).sin();
                let sag_phase = (t * std::f32::consts::PI * 4.5).cos().abs();
                let sag = sag_phase * 7.0;
                let px = tr.x + tr.w * 0.5 + sweep * half_w;
                let py = tr.y + tr.h * (0.18 + t * 0.64) + sag;
                let w = 0.06 + sag_phase * 0.18;
                (px, py, w)
            };
            if show_wire {
                let w_steps = (count * 2).max(52);
                let mut pts = Vec::with_capacity(w_steps + 1);
                for i in 0..=w_steps {
                    pts.push(eval_pt(i as f32 / w_steps as f32));
                }
                push_polyline(&mut wire_segments, &pts, false);
            }
            let tree_lead = lead_len * 0.55;
            let tree_wire_end = tree_lead + 1.1 * bulb_scale.clamp(0.65, 1.4);
            for i in 0..=count {
                let t = i as f32 / count as f32;
                let (px, py, w) = eval_pt(t);
                let (by, bw) = if is_ribbon {
                    (py, w)
                } else {
                    let tip_w = w + 0.14;
                    if show_wire {
                        wire_segments.push(WireSegment {
                            x0: px,
                            y0: py,
                            w0: w,
                            x1: px,
                            y1: py + tree_wire_end,
                            w1: tip_w,
                            is_drop: true,
                        });
                    }
                    (py + tree_lead + socket_off, tip_w)
                };
                bulbs.push(BulbDef {
                    x: px,
                    y: by,
                    sway: bw,
                    color_idx: i,
                    seq: i,
                    strand_depth: t,
                });
            }
        }
    }

    (wire_segments, bulbs)
}

fn sample_band_array(arr: &[f32; AUDIO_BANDS], t01: f32) -> f32 {
    let band_f = t01.clamp(0.0, 1.0) * ((AUDIO_BANDS - 1) as f32);
    let b0 = (band_f.floor() as usize).min(AUDIO_BANDS - 1);
    let b1 = (b0 + 1).min(AUDIO_BANDS - 1);
    let frac = band_f - (b0 as f32);
    arr[b0] + (arr[b1] - arr[b0]) * frac
}

fn lerp_rgb(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    let u = t.clamp(0.0, 1.0);
    [
        a[0] + (b[0] - a[0]) * u,
        a[1] + (b[1] - a[1]) * u,
        a[2] + (b[2] - a[2]) * u,
    ]
}

fn spectrum_gradient_rgb(freq_t: f32) -> [f32; 3] {
    let t = freq_t.clamp(0.0, 1.0);
    let c0 = [1.0, 0.42, 0.24];  // Sub-bass warm coral-amber
    let c1 = [1.0, 0.78, 0.28];  // Upper bass warm gold
    let c2 = [0.22, 0.88, 0.74]; // Mids aurora emerald-teal
    let c3 = [0.34, 0.72, 1.0];  // Presence sky-cyan
    let c4 = [0.76, 0.62, 1.0];  // Treble icy lavender
    if t < 0.25 {
        lerp_rgb(c0, c1, t / 0.25)
    } else if t < 0.55 {
        lerp_rgb(c1, c2, (t - 0.25) / 0.30)
    } else if t < 0.82 {
        lerp_rgb(c2, c3, (t - 0.55) / 0.27)
    } else {
        lerp_rgb(c3, c4, (t - 0.82) / 0.18)
    }
}

fn thermal_vu_rgb(level_t: f32) -> [f32; 3] {
    let t = level_t.clamp(0.0, 1.0);
    let low = [0.22, 0.90, 0.62];  // Emerald green
    let mid = [1.0, 0.80, 0.26];   // Warm amber gold
    let hi = [1.0, 0.26, 0.30];    // Studio peak ruby-red
    if t < 0.55 {
        lerp_rgb(low, mid, t / 0.55)
    } else {
        lerp_rgb(mid, hi, (t - 0.55) / 0.45)
    }
}

fn icicle_hash01(strand_idx: usize, seed: u32, salt: u32) -> f32 {
    let mut x = (strand_idx as u32)
        .wrapping_mul(747_796_405)
        .wrapping_add(seed.wrapping_mul(2_891_336_453))
        .wrapping_add(salt.wrapping_mul(277_803_737));
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb_352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846c_a68b);
    x ^= x >> 16;
    ((x >> 8) as f32) / ((1u32 << 24) as f32)
}

fn sample_palette_smooth(palette: &[[f32; 3]], pos: f32) -> [f32; 3] {
    let n = palette.len().max(1);
    if n == 1 {
        return palette[0];
    }
    let wrapped = pos.rem_euclid(n as f32);
    let i0 = (wrapped.floor() as usize) % n;
    let i1 = (i0 + 1) % n;
    let f = wrapped - wrapped.floor();
    let sf = f * f * (3.0 - 2.0 * f);
    let a = palette[i0];
    let b = palette[i1];
    [
        a[0] + (b[0] - a[0]) * sf,
        a[1] + (b[1] - a[1]) * sf,
        a[2] + (b[2] - a[2]) * sf,
    ]
}

fn eval_bulb_color_and_intensity(
    mode: GarlandMode,
    layout: GarlandLayout,
    ta: f32,
    b: &BulbDef,
    palette: &[[f32; 3]],
) -> ([f32; 3], f32) {
    let pal_len = palette.len().max(1);
    let rgb = match mode {
        GarlandMode::ColorShift => sample_palette_smooth(palette, b.seq as f32 + ta * 1.35),
        GarlandMode::Aurora => sample_palette_smooth(palette, b.seq as f32 * 0.16 - ta * 0.48),
        _ => palette[b.color_idx % pal_len],
    };
    let intensity = compute_bulb_intensity(mode, layout, ta, b.seq, b.strand_depth);
    (rgb, intensity)
}

pub fn evaluate_bulb_list_into(
    bulbs: &[BulbDef],
    t: f32,
    settings: &Settings,
    out: &mut Vec<EvaluatedBulb>,
    palette_scratch: &mut Vec<[f32; 3]>,
) {
    out.clear();
    if !settings.garland_enabled || bulbs.is_empty() {
        return;
    }
    settings.fill_palette_colors(palette_scratch);
    let ta = t * settings.garland_anim_speed.clamp(0.15, 3.0);

    out.reserve(bulbs.len());
    if settings.garland_mode == GarlandMode::Combo {
        let cycle = [
            GarlandMode::Wave,
            GarlandMode::Twinkle,
            GarlandMode::Aurora,
            GarlandMode::Comet,
            GarlandMode::CandleFlame,
            GarlandMode::Fireflies,
            GarlandMode::ColorShift,
        ];
        let phase_len = 9.0f32;
        let phase_f = (ta / phase_len).max(0.0);
        let cur_i = (phase_f.floor() as usize) % cycle.len();
        let next_i = (cur_i + 1) % cycle.len();
        let in_phase = phase_f.fract() * phase_len;
        let blend = ((in_phase - (phase_len - 1.2)) / 1.2).clamp(0.0, 1.0);
        let sb = blend * blend * (3.0 - 2.0 * blend);

        for b in bulbs {
            let (rgb0, i0) =
                eval_bulb_color_and_intensity(cycle[cur_i], settings.garland_layout, ta, b, palette_scratch);
            let (rgb, intensity) = if sb > 0.001 {
                let (rgb1, i1) = eval_bulb_color_and_intensity(
                    cycle[next_i],
                    settings.garland_layout,
                    ta,
                    b,
                    palette_scratch,
                );
                (
                    [
                        rgb0[0] + (rgb1[0] - rgb0[0]) * sb,
                        rgb0[1] + (rgb1[1] - rgb0[1]) * sb,
                        rgb0[2] + (rgb1[2] - rgb0[2]) * sb,
                    ],
                    i0 + (i1 - i0) * sb,
                )
            } else {
                (rgb0, i0)
            };
            out.push(EvaluatedBulb {
                x: b.x,
                y: b.y,
                sway: b.sway,
                rgb,
                intensity: intensity.clamp(0.0, 1.0),
            });
        }
        return;
    }

    for b in bulbs {
        let (rgb, intensity) = eval_bulb_color_and_intensity(
            settings.garland_mode,
            settings.garland_layout,
            ta,
            b,
            palette_scratch,
        );
        out.push(EvaluatedBulb {
            x: b.x,
            y: b.y,
            sway: b.sway,
            rgb,
            intensity: intensity.clamp(0.0, 1.0),
        });
    }
}

fn compute_bulb_intensity(
    mode: GarlandMode,
    layout: GarlandLayout,
    t: f32,
    seq: usize,
    strand_depth: f32,
) -> f32 {
    let s = seq as f32;
    match mode {
        GarlandMode::Steady => 0.92,
        GarlandMode::Breathing => 0.22 + 0.78 * (0.5 + 0.5 * (t * 1.85 - s * 0.065).sin()),
        GarlandMode::Wave => 0.12 + 0.88 * (0.5 + 0.5 * (t * 3.8 - s * 0.52).sin()),
        GarlandMode::Comet => {
            if layout == GarlandLayout::TopIcicles {
                let mut wave = (t * 1.6 - strand_depth) % 1.0;
                if wave < 0.0 {
                    wave += 1.0;
                }
                0.08 + 0.92 * (1.0 - wave).powf(4.0)
            } else {
                let head = (t * 9.0) % 12.0;
                let dist = (head - (seq % 12) as f32 + 12.0) % 12.0;
                if dist < 6.0 {
                    0.08 + 0.92 * (1.0 - dist / 6.0).powf(2.2)
                } else {
                    0.08
                }
            }
        }
        GarlandMode::Twinkle => {
            0.08 + 0.92 * (0.5 + 0.5 * (t * (2.0 + (seq % 5) as f32 * 0.6) + s * 2.37).sin()).powf(6.0)
        }
        GarlandMode::Fireflies => ((t * 1.7 + s * 3.91).sin() * (t * 2.3 - s * 1.7).cos())
            .max(0.0)
            .powf(4.0),
        GarlandMode::ColorShift => 0.78 + 0.22 * (t * 2.4 - s * 0.35).sin(),
        GarlandMode::Aurora => {
            0.54 + 0.46 * (0.5 + 0.5 * (t * 1.35 - s * 0.24).sin()) * (0.82 + 0.18 * (t * 0.7 + s * 0.55).cos())
        }
        GarlandMode::CandleFlame => {
            let n1 = (t * (3.1 + (seq % 7) as f32 * 0.41) + s * 4.17).sin();
            let n2 = (t * (7.3 + (seq % 5) as f32 * 0.63) - s * 2.83).cos();
            let n3 = (t * 13.7 + s * 7.11).sin();
            (0.68 + 0.18 * n1 + 0.10 * n2 + 0.06 * n3).clamp(0.30, 1.0)
        }
        GarlandMode::Combo => 0.85,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glass_drop_rng_does_not_repeat_a_short_cycle() {
        let mut sim = Simulation::new(1920.0, 1080.0, &Settings::default());
        let seen: std::collections::HashSet<u32> =
            (0..1000).map(|_| sim.next_rand().to_bits()).collect();
        assert!(seen.len() > 900, "only {} distinct values", seen.len());
    }

    #[test]
    fn snow_layers_fit_the_slices_the_compute_shader_expects() {
        let wgsl = include_str!("sim_compute.wgsl");
        let mut next = 0;
        for i in 0..4 {
            assert_eq!(SLICE_OFFSETS[i], next, "slice {i} must start where {} ends", i.max(1) - 1);
            let decl = format!("const SLICE{i}_OFF: u32 = {}u;", SLICE_OFFSETS[i]);
            assert!(wgsl.contains(&decl), "shader is missing `{decl}`");
            next += SLICE_CAPS[i];
        }
        assert_eq!(next as usize, MAX_GPU_SNOW);
        assert!(wgsl.contains(&format!("const CASCADE_CAP: u32 = {CASCADE_CAP}u;")));
        assert!(wgsl.contains(&format!("const MAX_LEDGES: u32 = {MAX_LEDGES}u;")));

        for amount in [0, 1, 40, 340, 900, 5999, 6000, 100_000] {
            let counts = layer_counts_for_amount(amount, true);
            assert!(counts.iter().zip(SLICE_CAPS).all(|(c, cap)| *c <= cap), "{amount}");
            assert!(counts.iter().sum::<u32>() <= amount.min(6000), "{amount}");
        }
        assert_eq!(layer_counts_for_amount(500, false), [0; 4]);
    }

    #[test]
    fn window_ledge_slot_goes_new_kept_lost_free() {
        let mut sim = Simulation::new(1920.0, 1080.0, &Settings::default());
        let ledge = RawWindowLedge {
            hwnd: 7,
            x0: 100.0,
            x1: 500.0,
            y: 300.0,
            is_taskbar: false,
        };

        sim.update_window_ledges(&[ledge], 0.033, true);
        assert_eq!(sim.ledges[0].slot_state, 2);
        sim.consume_ledge_frame_deltas();
        assert_eq!(sim.ledges[0].slot_state, 1);

        // The window moved down: the slot is kept and reports the shift so snow sheds.
        sim.update_window_ledges(&[RawWindowLedge { y: 320.0, ..ledge }], 0.033, true);
        assert_eq!(sim.ledges[0].slot_state, 1);
        assert!(sim.ledges[0].dy > 19.0 && sim.ledges[0].shed_frac > 0.0);
        sim.consume_ledge_frame_deltas();

        // The window closed: one frame of "dump the snow", then the slot is free again.
        sim.update_window_ledges(&[], 0.033, true);
        assert_eq!(sim.ledges[0].slot_state, 3);
        sim.consume_ledge_frame_deltas();
        assert!(!sim.ledges[0].active && sim.ledges[0].slot_state == 0);
    }

    #[test]
    fn garland_palette_switch_uses_all_colors_without_rebuild() {
        use crate::settings::GarlandPalette;

        // Start with 2-color WarmVintage, then switch to 5-color Multicolor without rebuilding bulbs.
        let mut settings = Settings::default();
        settings.garland_palette = GarlandPalette::WarmVintage;
        settings.garland_mode = GarlandMode::Steady;
        let sim = Simulation::new(1920.0, 1080.0, &settings);

        settings.garland_palette = GarlandPalette::Multicolor;
        let mut evaluated = Vec::new();
        let mut pal_scratch = Vec::new();
        sim.evaluate_bulbs_into(0.0, &settings, &mut evaluated, &mut pal_scratch);
        let distinct_colors: std::collections::HashSet<[u32; 3]> = evaluated
            .iter()
            .map(|b| [b.rgb[0].to_bits(), b.rgb[1].to_bits(), b.rgb[2].to_bits()])
            .collect();
        assert_eq!(distinct_colors.len(), 5, "all 5 Multicolor shades must appear");
    }

    #[test]
    fn garland_tree_and_drifts_adapt_to_taskbar_work_rect() {
        let mut settings = Settings::default();
        settings.avoid_taskbar = true;
        settings.garland_layout = GarlandLayout::TopStraight;
        let mut sim = Simulation::new(1920.0, 1079.0, &settings);

        // Top taskbar (44px) shifts top garland down below the taskbar
        sim.set_work_rect([0.0, 44.0, 1920.0, 1079.0], &settings);
        assert!(sim.bulbs.iter().all(|b| b.y >= 54.0));
        assert_eq!(sim.drift_bounds(&settings), [0.0, 44.0, 1920.0, 1079.0]);

        // Bottom taskbar (40px): AboveTaskbar sits on y=1040, OverTaskbar spans full height 1079
        sim.set_work_rect([0.0, 0.0, 1920.0, 1040.0], &settings);
        settings.drift_taskbar_mode = DriftTaskbarMode::AboveTaskbar;
        assert_eq!(sim.drift_bounds(&settings), [0.0, 0.0, 1920.0, 1040.0]);
        let tr_above = sim.tree_rect(&settings);
        assert!((tr_above.y + tr_above.h - 1030.0).abs() < 1e-3);

        settings.drift_taskbar_mode = DriftTaskbarMode::OverTaskbar;
        assert_eq!(sim.drift_bounds(&settings), [0.0, 0.0, 1920.0, 1079.0]);
        settings.overlay_layer_mode = OverlayLayerMode::DesktopOnly;
        assert_eq!(sim.drift_bounds(&settings), [0.0, 0.0, 1920.0, 1040.0]);
        settings.overlay_layer_mode = OverlayLayerMode::AlwaysOnTop;

        // Left taskbar (62px) offsets garland X cleanly and disables offset when avoid_taskbar = false
        sim.set_work_rect([62.0, 0.0, 1920.0, 1079.0], &settings);
        assert!(sim.bulbs.iter().all(|b| b.x >= 79.0));
        settings.avoid_taskbar = false;
        sim.rebuild_garland(&settings);
        assert!(sim.bulbs.iter().any(|b| b.x < 30.0));
    }

    #[test]
    fn top_draped_wire_is_smooth_at_low_density_and_respects_hidden_wire() {
        let mut settings = Settings::default();
        settings.garland_layout = GarlandLayout::TopDraped;
        settings.garland_density = 0.40;
        let mut sim = Simulation::new(1920.0, 1080.0, &settings);
        // Even with sparse bulbs (~30), the catenary wire must be densely subdivided (> 140 segs).
        assert!(sim.bulbs.len() <= 40);
        assert!(sim.wire_segments.len() > 140);

        settings.garland_wire_style = WireStyle::Hidden;
        sim.rebuild_garland(&settings);
        assert!(sim.wire_segments.is_empty());
        assert!(!sim.bulbs.is_empty());

        // NeonTube keeps its diffusing tube carrier and places LEDs inside with zero drop leads
        settings.garland_style = GarlandStyle::NeonTube;
        sim.rebuild_garland(&settings);
        assert!(!sim.wire_segments.is_empty());
        assert!(sim.wire_segments.iter().all(|s| !s.is_drop));

        // MicroLeads on Perimeter adds delicate drop leads along the top edge
        settings.garland_style = GarlandStyle::Vintage;
        settings.garland_layout = GarlandLayout::Perimeter;
        settings.garland_wire_style = WireStyle::Normal;
        settings.garland_wire_material = WireMaterial::MicroLeads;
        sim.rebuild_garland(&settings);
        assert!(sim.wire_segments.iter().any(|s| s.is_drop));
    }

    #[test]
    fn color_shift_and_aurora_produce_smooth_interpolated_colors() {
        use crate::settings::GarlandPalette;
        let mut settings = Settings::default();
        settings.garland_palette = GarlandPalette::CustomPair;
        settings.custom_palette_colors[0] = [1.0, 0.0, 0.0];
        settings.custom_palette_colors[1] = [0.0, 0.0, 1.0];
        settings.custom_palette_count = 2;
        settings.garland_mode = GarlandMode::ColorShift;

        let sim = Simulation::new(1920.0, 1080.0, &settings);
        let mut out = Vec::new();
        let mut pal = Vec::new();
        // At t = 0.37s (shift_pos frac ~ 0.5), bulb 0 must be a blended intermediate color, not pure red or pure blue.
        sim.evaluate_bulbs_into(0.37, &settings, &mut out, &mut pal);
        let c0 = out[0].rgb;
        assert!(c0[0] > 0.15 && c0[0] < 0.85 && c0[2] > 0.15 && c0[2] < 0.85, "got {c0:?}");

        settings.garland_mode = GarlandMode::Aurora;
        sim.evaluate_bulbs_into(0.5, &settings, &mut out, &mut pal);
        assert!(out.iter().any(|b| b.rgb[0] > 0.15 && b.rgb[2] > 0.15));
    }

    #[test]
    fn hanging_bulbs_hang_below_carrier_wire_on_drop_leads() {
        let mut settings = Settings::default();
        settings.garland_style = GarlandStyle::Vintage;
        settings.garland_wire_style = WireStyle::Normal;
        settings.garland_bulb_scale = 1.0;

        for layout in [
            GarlandLayout::TopDraped,
            GarlandLayout::TopStraight,
            GarlandLayout::Perimeter,
            GarlandLayout::AroundTree,
            GarlandLayout::SpiralTree,
        ] {
            settings.garland_layout = layout;
            let sim = Simulation::new(1920.0, 1080.0, &settings);
            let drops: Vec<&WireSegment> = sim.wire_segments.iter().filter(|s| s.is_drop).collect();
            assert_eq!(
                drops.len(),
                sim.bulbs.len(),
                "every hanging bulb in {layout:?} must have its own drop lead"
            );
            for (d, b) in drops.iter().zip(sim.bulbs.iter()) {
                assert!(
                    b.y > d.y0 + 9.0,
                    "bulb center ({}) must hang cleanly below carrier wire ({}) in {layout:?}",
                    b.y,
                    d.y0
                );
                assert!(
                    d.y1 < b.y - 3.0,
                    "drop wire tip ({}) must stop at top of socket rather than piercing bulb center ({}) in {layout:?}",
                    d.y1,
                    b.y
                );
            }
        }
    }

    #[test]
    fn dynamic_wind_vortices_squalls_and_click_shockwaves_run_cleanly() {
        let mut settings = Settings::default();
        settings.wind = 0.0;
        settings.wind_wander_enabled = true;
        settings.wind_wander_strength = 1.0;
        settings.wind_wander_speed = 1.5;
        settings.snow_vortices_enabled = true;
        settings.snow_vortex_frequency = 2.0;
        settings.snow_squalls_enabled = true;
        settings.snow_squall_strength = 1.5;
        settings.mouse_interaction = true;
        settings.cursor_click_shockwave = true;

        let mut sim = Simulation::new(1920.0, 1080.0, &settings);

        // Rising edge of left button spawns exactly 1 shockwave; holding it down does not respawn
        sim.update_cursor(500.0, 400.0, 0.016, true, false, &settings);
        let (_, sw_count1) = sim.pack_shockwave_arrays();
        assert_eq!(sw_count1, 1);
        sim.update_cursor(505.0, 402.0, 0.016, true, false, &settings);
        let (_, sw_count2) = sim.pack_shockwave_arrays();
        assert_eq!(sw_count2, 1);

        // Advance simulation and verify shockwave expires, wind wanders, vortices & squalls activate
        let mut min_w = f32::MAX;
        let mut max_w = f32::MIN;
        let mut saw_vortex = false;
        let mut saw_squall = false;
        let mut prev_adv = sim.wind_adv_x;
        let mut prev_gust_adv = sim.gust_adv_x;
        let mut prev_wave = sim.garland_wave_phase;
        let period = std::f32::consts::TAU * 1024.0;
        for step in 0..400 {
            let t = step as f32 * 0.05;
            sim.update(0.05, t, false, &settings);
            let w = sim.effective_wind(&settings);
            min_w = min_w.min(w);
            max_w = max_w.max(w);

            // Integrated advection & garland sway phase must never jump across zero-crossings
            assert!((sim.wind_adv_x - prev_adv).abs() < 15.0);
            assert!((sim.gust_adv_x - prev_gust_adv).abs() < 20.0);
            let mut d_wave = (sim.garland_wave_phase - prev_wave).abs();
            if d_wave > period * 0.5 {
                d_wave = period - d_wave;
            }
            assert!(d_wave < 0.35, "garland wave phase jumped by {d_wave}");
            prev_adv = sim.wind_adv_x;
            prev_gust_adv = sim.gust_adv_x;
            prev_wave = sim.garland_wave_phase;

            let (_, _, vc) = sim.pack_vortex_arrays();
            if vc > 0 {
                saw_vortex = true;
            }
            if sim.pack_squall_uniform()[3] > 0.05 {
                saw_squall = true;
            }
        }
        assert!(max_w > 25.0 && min_w < -25.0, "wind should wander both ways: {min_w}..{max_w}");
        assert!(saw_vortex, "travelling snow vortices should spawn over time");
        assert!(saw_squall, "periodic squall wave should trigger over time");
        let (_, sw_after) = sim.pack_shockwave_arrays();
        assert_eq!(sw_after, 0, "shockwave should expire cleanly after expanding");
    }

    #[test]
    fn audio_react_drives_spectrum_bulbs_ripples_stereo_wind_and_drop_vortex() {
        let mut settings = Settings::default();
        settings.audio_react_enabled = true;
        settings.audio_react_sensitivity = 1.0;
        settings.audio_react_mode = AudioReactMode::Spectrum;
        settings.audio_react_garland = true;
        settings.audio_react_snow = true;
        settings.audio_react_stereo_wind = true;
        settings.garland_layout = GarlandLayout::TopStraight;
        settings.garland_mode = GarlandMode::Steady;
        settings.snow_vortices_enabled = false;
        settings.wind = 0.0;
        settings.wind_wander_enabled = false;

        let mut sim = Simulation::new(1920.0, 1080.0, &settings);

        // Feed a strong center-bass spectrum + beat kick + right stereo pan + chorus drop
        let mut lv = AudioLevels::default();
        lv.active = true;
        lv.bass = 0.92;
        lv.mid = 0.35;
        lv.treble = 0.12;
        lv.level = 0.85;
        lv.pulse = 0.88;
        lv.beat_seq = 1;
        lv.beat_strength = 0.82;
        lv.drop_energy = 0.84;
        lv.pan = 0.75;
        lv.bands[0] = 0.95;
        lv.bands[1] = 0.85;
        lv.bands[AUDIO_BANDS - 1] = 0.04;
        sim.set_audio_levels(lv);

        // First beat tick immediately spawns a garland ripple & bounce impulse
        sim.update(0.05, 1.0, false, &settings);
        assert!(
            sim.beat_ripples.iter().any(|r| r.active),
            "beat kick must spawn a garland ripple"
        );
        assert!(
            sim.audio_bounce_env > 0.5,
            "beat kick must trigger snow bounce envelope: {}",
            sim.audio_bounce_env
        );

        // Warm up audio crossfade over ~0.75s so garland smoothly enters Spectrum mode
        for step in 1..15 {
            sim.update(0.05, 1.0 + step as f32 * 0.05, false, &settings);
        }

        assert!(
            sim.audio_garland_mix > 0.90,
            "sustained music must smoothly ramp audio_garland_mix toward 1.0: {}",
            sim.audio_garland_mix
        );
        assert!(
            sim.audio_stereo_wind > 4.0 && sim.effective_wind(&settings) > 4.0,
            "right pan must push stereo wind rightward: {}",
            sim.audio_stereo_wind
        );
        assert!(
            sim.audio_drop_gust.abs() > 0.10,
            "strong drop_energy must drive full-field musical wind surge: {}",
            sim.audio_drop_gust
        );
        // Must NOT spawn artificial center vortex or bottom-center shockwave crater on audio beats/drops
        let (_, _, vc) = sim.pack_vortex_arrays();
        assert_eq!(vc, 0, "musical drops must not spawn an artificial center vortex");
        let (_, swc) = sim.pack_shockwave_arrays();
        assert_eq!(swc, 0, "bass kicks must not spawn a bottom-center shockwave ring");

        // Center bulbs (sub-bass) must shine brighter than outer edge bulbs (quiet treble) in Spectrum mode
        let mut evaluated = Vec::new();
        let mut pal = Vec::new();
        sim.evaluate_bulbs_into(1.0, &settings, &mut evaluated, &mut pal);
        assert!(evaluated.len() >= 10);
        let center_i = evaluated[evaluated.len() / 2].intensity;
        let edge_i = evaluated[0].intensity;
        assert!(
            center_i > edge_i + 0.35,
            "center bass bulb ({center_i}) should exceed quiet edge bulb ({edge_i})"
        );

        // Damped wire sway spring must settle smoothly back toward 0 when audio stops
        sim.set_audio_levels(AudioLevels::default());
        for step in 0..160 {
            sim.update(0.05, 1.0 + step as f32 * 0.05, false, &settings);
        }
        assert!(sim.audio_sway_pos.abs() < 0.05, "sway spring did not settle: {}", sim.audio_sway_pos);
        assert!(sim.audio_stereo_wind.abs() < 0.05, "stereo wind did not settle");
        assert!(sim.audio_bounce_env < 0.01, "bounce envelope did not settle");
    }

    #[test]
    fn top_icicles_lianas_respect_length_bounds_randomness_and_seed() {
        let mut settings = Settings::default();
        settings.garland_layout = GarlandLayout::TopIcicles;
        settings.garland_style = GarlandStyle::Vintage;
        settings.garland_icicle_min_bulbs = 1;
        settings.garland_icicle_max_bulbs = 1;
        settings.garland_icicle_randomness = 0.0;

        // 1-bulb liana edge case: zero NaNs, hangs strictly below carrier wire
        let sim_single = Simulation::new(1920.0, 1080.0, &settings);
        assert!(!sim_single.bulbs.is_empty());
        assert!(sim_single.bulbs.iter().all(|b| b.strand_depth.is_finite() && b.y > 18.0));

        // Randomized multi-length curtain: changing seed changes total bulb distribution & stays within bounds
        settings.garland_icicle_min_bulbs = 2;
        settings.garland_icicle_max_bulbs = 9;
        settings.garland_icicle_randomness = 1.0;
        settings.garland_icicle_seed = 101;
        let sim_a = Simulation::new(1920.0, 600.0, &settings);
        assert!(sim_a.bulbs.iter().all(|b| b.y < 600.0), "all liana bulbs must stay inside work_rect");
        let max_y_a = sim_a.bulbs.iter().map(|b| b.y).fold(0.0f32, f32::max);
        assert!(max_y_a > 160.0, "long lianas must reach well down the screen, max_y={max_y_a}");

        settings.garland_icicle_seed = 909;
        let sim_b = Simulation::new(1920.0, 600.0, &settings);
        let ys_a: Vec<i32> = sim_a.bulbs.iter().map(|b| b.y.round() as i32).collect();
        let ys_b: Vec<i32> = sim_b.bulbs.iter().map(|b| b.y.round() as i32).collect();
        assert_ne!(ys_a, ys_b, "changing seed must reroll randomized liana lengths");
    }

    #[test]
    fn act2_eq_layouts_stereo_split_vu_peak_hold_and_color_modes() {
        let mut settings = Settings::default();
        settings.audio_react_enabled = true;
        settings.audio_react_garland = true;
        settings.audio_react_mode = AudioReactMode::Spectrum;
        settings.audio_react_sensitivity = 1.0;
        settings.garland_layout = GarlandLayout::TopStraight;
        settings.garland_mode = GarlandMode::Steady;

        let mut sim = Simulation::new(1920.0, 1080.0, &settings);
        let mut lv = AudioLevels::default();
        lv.active = true;
        lv.bands[0] = 0.95;
        lv.bands[AUDIO_BANDS - 1] = 0.05;
        // Distinct stereo channels: Left loud across bass/mids, Right quiet
        lv.bands_l = [0.92; AUDIO_BANDS];
        lv.bands_r = [0.05; AUDIO_BANDS];
        lv.peak_bands = [0.90; AUDIO_BANDS];
        lv.level = 0.30;
        lv.peak_level = 0.85;
        lv.bass = 0.25;
        sim.set_audio_levels(lv);
        for step in 0..24 {
            sim.update(0.05, 0.5 + step as f32 * 0.05, false, &settings);
        }

        let mut out = Vec::new();
        let mut pal = Vec::new();

        // 1) LeftToRight: leftmost bulb (bass) shines far brighter than rightmost bulb (quiet treble)
        settings.audio_eq_layout = AudioEqLayout::LeftToRight;
        settings.audio_eq_color_mode = AudioEqColorMode::FrequencyGradient;
        settings.audio_eq_peak_hold = false;
        sim.evaluate_bulbs_into(1.0, &settings, &mut out, &mut pal);
        let left_i = out.first().unwrap().intensity;
        let right_i = out.last().unwrap().intensity;
        assert!(left_i > right_i + 0.45, "LeftToRight bass ({left_i}) must beat quiet treble ({right_i})");
        assert!(out.first().unwrap().rgb[0] > out.last().unwrap().rgb[0], "FrequencyGradient must tint bass warmer than treble");

        // 2) StereoSplit: left side follows bands_l (loud) while right side follows bands_r (quiet)
        settings.audio_eq_layout = AudioEqLayout::StereoSplit;
        sim.evaluate_bulbs_into(1.0, &settings, &mut out, &mut pal);
        let q1 = out[out.len() / 4].intensity;
        let q3 = out[(out.len() * 3) / 4].intensity;
        assert!(q1 > q3 + 0.45, "StereoSplit left ({q1}) must respond independently of right ({q3})");

        // 3) VuMeter + Peak-Hold: bulb near peak_level lights up clearly past the current VU bar
        settings.audio_eq_layout = AudioEqLayout::VuMeter;
        settings.audio_eq_color_mode = AudioEqColorMode::ThermalVu;
        settings.audio_eq_peak_hold = true;
        sim.evaluate_bulbs_into(1.0, &settings, &mut out, &mut pal);
        let mut out_no_peak = Vec::new();
        settings.audio_eq_peak_hold = false;
        sim.evaluate_bulbs_into(1.0, &settings, &mut out_no_peak, &mut pal);
        let max_peak_boost = out
            .iter()
            .zip(out_no_peak.iter())
            .map(|(a, b)| a.intensity - b.intensity)
            .fold(0.0f32, f32::max);
        assert!(max_peak_boost > 0.30, "Peak-Hold must light up a floating peak bulb, max boost={max_peak_boost}");

        // 4) Hot-signal stress test at max sensitivity (1.5): no clamp panics or NaNs in any EQ layout
        let mut hot = AudioLevels::default();
        hot.active = true;
        hot.bass = 1.0;
        hot.mid = 1.0;
        hot.treble = 1.0;
        hot.level = 1.0;
        hot.peak_level = 1.0;
        hot.pan = 1.0;
        hot.bands = [1.0; AUDIO_BANDS];
        hot.bands_l = [1.0; AUDIO_BANDS];
        hot.bands_r = [1.0; AUDIO_BANDS];
        hot.peak_bands = [1.0; AUDIO_BANDS];
        settings.audio_react_sensitivity = 1.5;
        settings.audio_eq_peak_hold = true;
        for g_layout in [GarlandLayout::TopStraight, GarlandLayout::TopIcicles] {
            settings.garland_layout = g_layout;
            sim.rebuild_garland(&settings);
            sim.set_audio_levels(hot);
            for eq_layout in [
                AudioEqLayout::CenterSym,
                AudioEqLayout::LeftToRight,
                AudioEqLayout::StereoSplit,
                AudioEqLayout::VuMeter,
            ] {
                settings.audio_eq_layout = eq_layout;
                sim.evaluate_bulbs_into(2.5, &settings, &mut out, &mut pal);
                assert!(
                    out.iter().all(|b| b.intensity.is_finite()
                        && b.rgb.iter().all(|c| c.is_finite())),
                    "non-finite bulb output in {g_layout:?}/{eq_layout:?}"
                );
            }
        }
    }

    #[test]
    fn act4_frontal_z_wind_smooth_phase_and_direction_reversal() {
        let mut settings = Settings::default();
        let mut sim = Simulation::new(1920.0, 1080.0, &settings);

        // At rest (wind_z = 0, gusts off) effective_wind_z and wind_z_smooth stay exact zero
        assert_eq!(sim.effective_wind_z(&settings), 0.0);
        sim.update(0.016, 0.1, false, &settings);
        assert_eq!(sim.wind_z_smooth, 0.0);

        // Smooth ramp toward headwind (+0.85) with no instantaneous jumps
        settings.wind_z = 0.85;
        let mut prev = sim.wind_z_smooth;
        for step in 0..90 {
            sim.update(1.0 / 60.0, step as f32 / 60.0, false, &settings);
            assert!(sim.wind_z_smooth.is_finite());
            assert!(
                (sim.wind_z_smooth - prev).abs() < 0.09,
                "z-wind step jump too large: {} -> {}",
                prev,
                sim.wind_z_smooth
            );
            prev = sim.wind_z_smooth;
        }
        assert!(
            (sim.wind_z_smooth - 0.85).abs() < 0.03,
            "wind_z_smooth must converge to +0.85, got {}",
            sim.wind_z_smooth
        );

        // Smooth reversal to tailwind (-0.90) + depth gusts enabled
        settings.wind_z = -0.90;
        settings.wind_z_gusts_enabled = true;
        for step in 0..180 {
            sim.update(1.0 / 60.0, (90 + step) as f32 / 60.0, false, &settings);
            assert!(sim.wind_z_smooth.is_finite());
            assert!(sim.wind_z_smooth >= -1.35 && sim.wind_z_smooth <= 1.35);
            assert!(
                (sim.wind_z_smooth - prev).abs() < 0.14,
                "reversal step jump too large: {} -> {}",
                prev,
                sim.wind_z_smooth
            );
            prev = sim.wind_z_smooth;
        }
        assert!(sim.wind_z_gust_phase > 0.0);
        assert!(sim.wind_z_smooth < -0.25, "must settle into negative tailwind");

        // Returning to idle cleanly settles back to exact zero
        settings.wind_z = 0.0;
        settings.wind_z_gusts_enabled = false;
        for step in 0..240 {
            sim.update(1.0 / 60.0, (270 + step) as f32 / 60.0, false, &settings);
        }
        assert_eq!(sim.wind_z_smooth, 0.0);
    }

    #[test]
    fn stage_c_garland_pendulum_plucks_silence_crossfade_and_fullfield_audio_snow() {
        let mut settings = Settings::default();
        settings.garland_enabled = true;
        settings.garland_cursor_react = true;
        settings.garland_layout = GarlandLayout::TopDraped;
        settings.garland_mode = GarlandMode::Steady;
        settings.audio_react_enabled = true;
        settings.audio_react_garland = true;
        settings.audio_react_snow = true;
        settings.audio_react_mode = AudioReactMode::Spectrum;
        settings.audio_react_sensitivity = 1.0;

        let mut sim = Simulation::new(1920.0, 1080.0, &settings);
        let target_b = sim.bulbs[sim.bulbs.len() / 2];

        // 1) Fast cursor swipe near a bulb emits a damped pendulum wave packet in swipe direction
        // Distant swipe (> 52px away) must not yank the garland
        sim.update_cursor(target_b.x - 40.0, target_b.y + 85.0, 1.0 / 60.0, false, false, &settings);
        sim.update_cursor(target_b.x + 40.0, target_b.y + 85.0, 1.0 / 60.0, false, false, &settings);
        let (_, p_imp_far) = sim.pack_garland_pluck_arrays();
        assert!(
            p_imp_far.iter().all(|im| im[2] < 0.5),
            "cursor 85px away from bulbs must not trigger a garland pluck"
        );

        // Park cursor outside the 52px hit radius before starting the rightward brush
        for _ in 0..8 {
            sim.update_cursor(target_b.x - 80.0, target_b.y, 1.0 / 60.0, false, false, &settings);
        }
        sim.update_cursor(target_b.x - 40.0, target_b.y, 1.0 / 60.0, false, false, &settings);
        sim.update_cursor(target_b.x - 10.0, target_b.y + 4.0, 1.0 / 60.0, false, false, &settings);
        sim.update_cursor(target_b.x + 25.0, target_b.y + 8.0, 1.0 / 60.0, false, false, &settings);
        let (p_pos, p_imp) = sim.pack_garland_pluck_arrays();
        assert!(
            p_imp.iter().any(|im| im[2] > 0.5 && im[0] > 1.0),
            "rightward cursor swipe across garland must emit positive rightward pendulum impulse"
        );
        assert!(p_pos.iter().any(|pp| pp[3] > 5.0), "pluck frequency must be initialized");

        // Rapid repeated swipes must never overwrite an active high-energy wave slot mid-swing
        let first_origin = sim.garland_plucks[0].x;
        let first_imp = sim.garland_plucks[0].imp_x;
        for step in 0..40 {
            let x = 120.0 + ((step * 63) % 1600) as f32;
            sim.update_cursor(x, target_b.y, 1.0 / 60.0, false, false, &settings);
            sim.update(1.0 / 60.0, step as f32 / 60.0, false, &settings);
        }
        assert!(
            sim.garland_plucks[0].active
                && (sim.garland_plucks[0].x - first_origin).abs() < 1e-3
                && (sim.garland_plucks[0].imp_x - first_imp).abs() < 1e-3,
            "fresh active pluck slot must not be stolen while still swinging"
        );

        // Plucks decay and deactivate cleanly after ~3.5s
        for step in 0..240 {
            sim.update(1.0 / 60.0, step as f32 / 60.0, false, &settings);
        }
        let (_, p_imp_after) = sim.pack_garland_pluck_arrays();
        assert!(p_imp_after.iter().all(|im| im[2] < 0.5), "old plucks must expire cleanly");

        // 2) Silence -> Music smooth fade-in -> brief pause hold -> sustained silence velvet fade-out
        let mut out_normal = Vec::new();
        let mut out_cur = Vec::new();
        let mut pal = Vec::new();
        sim.evaluate_bulbs_into(1.0, &settings, &mut out_normal, &mut pal);
        assert_eq!(sim.audio_garland_mix, 0.0);

        let mut loud = AudioLevels::default();
        loud.active = true;
        loud.level = 0.78;
        loud.bass = 0.85;
        loud.beat_seq = 1;
        loud.beat_strength = 0.85;
        loud.drop_seq = 1;
        loud.drop_energy = 0.80;
        loud.pan = -0.6;
        loud.bands = [0.2; AUDIO_BANDS];
        loud.bands[0] = 0.95;
        sim.set_audio_levels(loud);

        // Single 16ms frame must ramp smoothly (never snap 0 -> 1 in one frame)
        sim.update(1.0 / 60.0, 1.0, false, &settings);
        assert!(
            sim.audio_garland_mix > 0.02 && sim.audio_garland_mix < 0.25,
            "fade-in must be gradual, got {}",
            sim.audio_garland_mix
        );
        // Full-field bass breath & drop surge engage without spawning center vortex/shockwave
        assert!(sim.audio_z_pulse > 0.05, "bass kick must drive full-field Z-pulse");
        assert!(sim.audio_drop_gust < -0.20, "left-panned drop must drive leftward snow gust");

        for step in 0..60 {
            sim.update(1.0 / 60.0, 1.0 + step as f32 / 60.0, false, &settings);
        }
        assert!(sim.audio_garland_mix > 0.96, "music must converge to full mix");

        // Brief 0.6s pause (WASAPI still active, zero level) holds audio mix steady without flicker
        let mut quiet = AudioLevels::default();
        quiet.active = true;
        quiet.beat_seq = 1;
        quiet.drop_seq = 1;
        sim.set_audio_levels(quiet);
        let before_pause = sim.audio_garland_mix;
        for step in 0..36 {
            sim.update(1.0 / 60.0, 2.0 + step as f32 / 60.0, false, &settings);
        }
        assert!(
            (sim.audio_garland_mix - before_pause).abs() < 0.02,
            "brief 0.6s pause must hold mix steady without flickering back to normal"
        );

        // Sustained silence (> 4s) smoothly fades all the way back to exact normal garland light
        for step in 0..360 {
            sim.update(1.0 / 60.0, 3.0 + step as f32 / 60.0, false, &settings);
        }
        assert_eq!(sim.audio_garland_mix, 0.0, "sustained silence must settle to exact 0.0");
        sim.evaluate_bulbs_into(1.0, &settings, &mut out_cur, &mut pal);
        for (a, b) in out_normal.iter().zip(out_cur.iter()) {
            assert!((a.intensity - b.intensity).abs() < 1e-4);
            for c in 0..3 {
                assert!((a.rgb[c] - b.rgb[c]).abs() < 1e-4);
            }
        }
    }
}
