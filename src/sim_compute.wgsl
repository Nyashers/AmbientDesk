struct SimUniforms {
    // s0: width, height, time, dt
    s0: vec4<f32>,
    // s1: wind, turbulence, snow_speed, mouse_radius
    s1: vec4<f32>,
    // s2: cursor_x, cursor_y, prev_cursor_x, prev_cursor_y
    s2: vec4<f32>,
    // s3: bins_width_f, bin_width, depth_scale, wake_count_f
    s3: vec4<f32>,
    // s4_u: active_l0, active_l1, active_l2, active_l3
    s4_u: vec4<u32>,
    // s5_u: reserved, flake_shape_id, flags (1=snow,2=accum,4=mouse,8=edit,16=detailed,32=melt,64=paused,128=ledges_on,256=clear_ledges), ledge_count
    s5_u: vec4<u32>,
    // s6: cursor_vx, cursor_vy, window_gust_mult, cascade_active_f (>0.5 => cascade dispatch active)
    s6: vec4<f32>,
    // s7: ledge_min_y, ledge_max_y, clear_ledge_slots_f, reserved
    s7: vec4<f32>,
    // s8: wind_gust_strength, wind_updraft_strength, wind_depth_shear, snow_thermal_strength
    s8: vec4<f32>,
    // s9: drift_x0, drift_y0, drift_x1, drift_floor_y
    s9: vec4<f32>,
    // Trailing cursor vortex wake nodes
    wake_pos: array<vec4<f32>, 8>, // x, y, radius, age01
    wake_vel: array<vec4<f32>, 8>, // vx, vy, spin_sign, strength
    // Visible desktop window & taskbar ledges
    ledge_rect: array<vec4<f32>, 16>,   // x0, y, x1, slot_state (0=off,1=keep,2=new,3=lost_dump)
    ledge_motion: array<vec4<f32>, 16>, // dx, dy (or prev_x0,prev_x1 on lost), win_vx (or prev_y), shed_frac
    // s10: travelling diagonal squall wave (front_x, band_w, dir_sign, strength_env)
    s10: vec4<f32>,
    // s11: cursor_snow_mode_f, snow_vortex_strength, active_vortex_count_f, active_shockwave_count_f
    s11: vec4<f32>,
    // Travelling atmospheric vortices ("snow devils")
    vortex_pos: array<vec4<f32>, 3>,  // x, y, radius, strength_env
    vortex_meta: array<vec4<f32>, 3>, // vx, vy, spin_sign, dispersal_burst
    // Click air shockwave rings
    shockwave: array<vec4<f32>, 2>,   // x, y, ring_radius, strength_env
    // s12: integrated advection (wind_adv_x, gust_adv_x, smooth_gust_dir, audio_bounce)
    s12: vec4<f32>,
    // s13: frontal & radial depth wind (wind_z_eff, wind_z_radial, wind_z_center_x, wind_z_center_y)
    s13: vec4<f32>,
};

struct GpuSnowState {
    // pos_imp: x, y, impulse_x, impulse_y
    pos_imp: vec4<f32>,
    // kin: z, raw_size (ambient; scaled by z) or base_size (cascade), phase, flutter_freq
    kin: vec4<f32>,
    // opt: alpha_var, spin, angle, life_sec (cascade)
    opt: vec4<f32>,
    // meta_u: layer, tint_idx, rng_seed, slot_flags (cascade: 1=active)
    meta_u: vec4<u32>,
};

struct SnowInst {
    pos_vel: vec4<f32>,
    geom: vec4<f32>,
    tint: vec4<f32>,
    meta_u: vec4<u32>,
    light_col: vec4<f32>,
    light_dir: vec4<f32>,
};

@group(0) @binding(0) var<uniform> su: SimUniforms;
@group(0) @binding(1) var<storage, read_write> states: array<GpuSnowState>;
@group(0) @binding(2) var<storage, read_write> insts: array<SnowInst>;
@group(0) @binding(3) var<storage, read_write> bins_accum: array<atomic<u32>>;
@group(0) @binding(4) var<storage, read> bins_in: array<f32>;
@group(0) @binding(5) var<storage, read_write> bins_out: array<f32>;
@group(0) @binding(6) var bins_tex_out: texture_storage_2d<rgba8unorm, write>;
@group(0) @binding(7) var<storage, read_write> ledge_bins_accum: array<atomic<u32>>;
@group(0) @binding(8) var<storage, read> ledge_bins_in: array<f32>;
@group(0) @binding(9) var<storage, read_write> ledge_bins_out: array<f32>;
@group(0) @binding(10) var ledge_bins_tex_out: texture_storage_2d<rgba8unorm, write>;

@group(1) @binding(0) var sim_glow_tex: texture_2d<f32>;
@group(1) @binding(1) var sim_glow_samp: sampler;

const SLICE0_OFF: u32 = 0u;
const SLICE1_OFF: u32 = 2048u;
const SLICE2_OFF: u32 = 4916u;
const SLICE3_OFF: u32 = 7210u;
const AMBIENT_SLOTS: u32 = 8192u;
const CASCADE_OFF: u32 = 8192u;
const CASCADE_CAP: u32 = 768u;
const TOTAL_SLOTS: u32 = 8960u;
const MAX_LEDGES: u32 = 16u;
const TAU: f32 = 6.28318530718;

fn pcg_next(state_in: u32) -> u32 {
    var s = state_in * 747796405u + 2891336453u;
    let word = ((s >> ((s >> 28u) + 4u)) ^ s) * 277803737u;
    return (word >> 22u) ^ word;
}

fn rand01(rng: ptr<function, u32>) -> f32 {
    let next = pcg_next(*rng);
    *rng = next;
    return f32(next & 0x00FFFFFFu) / 16777216.0;
}

// Signed [-0.5, 0.5] hash on integer lattice without float quantization seams.
fn hash21_flow(p: vec2<f32>) -> f32 {
    let ux = bitcast<u32>(i32(floor(p.x)));
    let uy = bitcast<u32>(i32(floor(p.y)));
    let h = pcg_next(ux ^ (uy * 1597334677u));
    return f32(h & 0x00FFFFFFu) / 16777216.0 - 0.5;
}

// C2-continuous quintic noise so analytical curl derivatives remain smooth without grid creases.
fn flow_noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = p - i;
    let q = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    let a = hash21_flow(i);
    let b = hash21_flow(i + vec2<f32>(1.0, 0.0));
    let c = hash21_flow(i + vec2<f32>(0.0, 1.0));
    let d = hash21_flow(i + vec2<f32>(1.0, 1.0));
    return mix(mix(a, b, q.x), mix(c, d, q.x), q.y);
}

fn eval_gust_pocket(p_px: vec2<f32>, z_off: f32, time: f32, gust_adv_x: f32) -> f32 {
    // Integrated advection prevents phase-velocity jumps when wandering wind shifts speed or direction
    let adv_1 = vec2<f32>(gust_adv_x, 22.0 * time);
    let adv_2 = vec2<f32>(gust_adv_x * 1.40, -16.0 * time);
    let g1 = flow_noise((p_px - adv_1) * vec2<f32>(0.0014, 0.0019) + vec2<f32>(z_off * 1.7, -z_off * 0.9));
    let g2 = flow_noise((p_px - adv_2) * vec2<f32>(0.0029, 0.0024) + vec2<f32>(-z_off * 1.1, z_off * 2.3));
    return smoothstep(-0.04, 0.48, g1 * 0.72 + g2 * 0.36);
}

fn eval_stream_psi(p_px: vec2<f32>, z_off: f32, time: f32, wind_adv: vec2<f32>, detailed: bool) -> f32 {
    let p1 = (p_px - wind_adv * 0.55) * 0.0026
        + vec2<f32>(z_off * 2.1 + time * 0.12, -z_off * 1.5 + time * 0.08);
    var psi = flow_noise(p1);

    let rot = mat2x2<f32>(vec2<f32>(0.80, 0.60), vec2<f32>(-0.60, 0.80));
    let p2 = (rot * (p_px - wind_adv * 0.85)) * 0.0064
        + vec2<f32>(-z_off * 1.4 - time * 0.22, z_off * 2.7 + time * 0.26);
    psi += flow_noise(p2) * 0.46;

    if (detailed) {
        let p3 = (rot * ((p_px - wind_adv) * 0.0155)) + vec2<f32>(z_off * 3.1 + time * 0.38, -time * 0.31);
        psi += flow_noise(p3) * 0.18;
    }
    return psi;
}

// Overlapping depth corridors per slice: vec4(z_min, z_max, fade_in_end, fade_out_start).
// Classic rest ranges sit strictly inside [fade_in_end, fade_out_start], keeping fade == 1.0 at rest.
fn snow_z_corridor(layer: u32) -> vec4<f32> {
    if (layer == 0u) {
        return vec4<f32>(0.18, 0.82, 0.26, 0.68);
    } else if (layer == 1u) {
        return vec4<f32>(0.34, 1.08, 0.48, 0.94);
    } else if (layer == 2u) {
        return vec4<f32>(0.58, 1.44, 0.74, 1.28);
    }
    return vec4<f32>(0.88, 1.88, 1.08, 1.68);
}

fn eval_corridor_fade(z: f32, corr: vec4<f32>) -> f32 {
    let fin = smoothstep(corr.x, corr.z, z);
    let fout = 1.0 - smoothstep(corr.w, corr.y, z);
    return clamp(fin * fout, 0.0, 1.0);
}

@compute @workgroup_size(64)
fn cs_bins_clear(@builtin(global_invocation_id) id: vec3<u32>) {
    let x = id.x;
    let bins_len = u32(max(su.s3.x, 1.0));
    let flags = su.s5_u.z;
    if (x < bins_len) {
        atomicStore(&bins_accum[x], 0u);
        if ((flags & 32u) != 0u) {
            bins_out[x] = 0.0;
        }
    }
    let clear_slots = clamp(u32(su.s7.z + 0.5), 0u, MAX_LEDGES);
    let total_ledge_bins = clear_slots * bins_len;
    if (x < total_ledge_bins) {
        // Keep element [MAX_LEDGES * bins_len] untouched because it holds the persistent cascade ring cursor
        atomicStore(&ledge_bins_accum[x], 0u);
        if ((flags & (32u | 256u)) != 0u) {
            ledge_bins_out[x] = 0.0;
        }
    }
}

fn dist_point_seg_sim(p: vec2<f32>, a: vec2<f32>, b: vec2<f32>) -> f32 {
    let ab = b - a;
    let denom = dot(ab, ab);
    if (denom <= 1e-4) {
        return length(p - a);
    }
    let t = clamp(dot(p - a, ab) / denom, 0.0, 1.0);
    return length(p - (a + ab * t));
}

// Evaluates how strongly a moving cursor capsule sweeps (x=plow laterally) vs scoops/flings (y=launch into air)
// snow at `(bin_px_x, surf_y)`. Race-free so any bin can query both itself and its upwind neighbor.
fn eval_cursor_drift_brush(
    bin_px_x: f32,
    surf_y: f32,
    h_val: f32,
    cursor: vec2<f32>,
    prev_cursor: vec2<f32>,
    cvel: vec2<f32>,
    radius_x: f32,
    radius_y: f32,
    dt: f32,
) -> vec2<f32> {
    if (h_val <= 0.15 || cursor.x <= -2000.0) {
        return vec2<f32>(0.0);
    }
    let cspeed = length(cvel);
    if (cspeed <= 22.0) {
        return vec2<f32>(0.0);
    }
    let seg_a = select(cursor, prev_cursor, prev_cursor.x > -2000.0 && length(cursor - prev_cursor) < 420.0);
    let p_scaled = vec2<f32>(bin_px_x / max(radius_x, 1.0), surf_y / max(radius_y, 1.0));
    let a_scaled = vec2<f32>(seg_a.x / max(radius_x, 1.0), seg_a.y / max(radius_y, 1.0));
    let b_scaled = vec2<f32>(cursor.x / max(radius_x, 1.0), cursor.y / max(radius_y, 1.0));
    let d_norm = dist_point_seg_sim(p_scaled, a_scaled, b_scaled);
    if (d_norm >= 1.0) {
        return vec2<f32>(0.0);
    }
    let fall = (1.0 - d_norm) * (1.0 - d_norm * 0.35);
    let speed_01 = clamp((cspeed - 22.0) / 520.0, 0.0, 1.0);
    let horiz_k = clamp(abs(cvel.x) / max(cspeed, 1.0), 0.0, 1.0);
    let fling_bias = smoothstep(0.24, 0.88, speed_01);

    // Slow-to-medium swipes plow snow laterally into an advancing berm; fast flicks scoop & fling chunks
    let plow_frac = clamp(fall * (0.28 + 0.72 * horiz_k) * (1.0 - fling_bias * 0.50) * (0.18 + 0.36 * speed_01) * min(dt * 36.0, 1.0), 0.0, 0.30);
    let fling_frac = clamp(fall * (0.08 + 0.92 * fling_bias) * (0.12 + 0.42 * speed_01) * min(dt * 32.0, 1.0), 0.0, 0.34);
    return vec2<f32>(plow_frac, fling_frac);
}

fn spawn_cascade_flake(
    sx: f32,
    sy: f32,
    vx_hint: f32,
    vy_hint: f32,
    seed_in: u32,
    bins_len: u32,
    launch_flags: u32,
    mass_px: f32,
) {
    let head_idx = MAX_LEDGES * bins_len;
    let c_off = atomicAdd(&ledge_bins_accum[head_idx], 1u) % CASCADE_CAP;
    let cid = CASCADE_OFF + c_off;

    var rng = pcg_next(seed_in ^ (c_off * 1664525u + 1013904223u));
    let rx = rand01(&rng);
    let ry = rand01(&rng);
    let rsz = rand01(&rng);
    let rvx = rand01(&rng);

    let is_flung = (launch_flags & 2u) != 0u;
    let x = sx + (rx - 0.5) * select(14.0, 18.0, is_flung);
    let y = sy - ry * select(8.0, 10.0, is_flung);
    let z = 0.92 + rsz * 0.34;
    let base_size = select(2.8 + rsz * 3.0, 3.2 + rsz * 3.2, is_flung);
    let imp_x = select(
        vx_hint * 0.42 + (rvx - 0.5) * 95.0,
        clamp(vx_hint * (0.72 + rvx * 0.36) + (rx - 0.5) * 115.0, -780.0, 780.0),
        is_flung,
    );
    let imp_y = select(
        select(
            max(vy_hint, -10.0) * 0.25 + 12.0 + ry * 38.0,
            clamp(vy_hint, -320.0, -20.0) * (0.55 + ry * 0.45),
            vy_hint < -20.0,
        ),
        clamp(vy_hint * (0.68 + ry * 0.42) - 45.0 * rvx, -680.0, -55.0),
        is_flung,
    );
    let ang = rand01(&rng) * TAU;
    let spin = (rand01(&rng) - 0.5) * select(5.0, 8.5, is_flung);
    let flake_seed = max(rng, 1u);
    // Pack exact conserved snow mass (in 1/1024 px-height units) into tint_idx (unused for cascade snow)
    let mass_q = u32(clamp(mass_px, 0.02, 2.5) * 1024.0 + 0.5);

    var st: GpuSnowState;
    st.pos_imp = vec4<f32>(x, y, imp_x, imp_y);
    st.kin = vec4<f32>(z, base_size, ang, 0.95 + rsz * 0.5);
    st.opt = vec4<f32>(0.94, spin, ang, 0.0); // opt.w tracks cascade age in seconds
    st.meta_u = vec4<u32>(2u, mass_q, flake_seed, launch_flags | 1u);
    states[cid] = st;

    insts[cid].pos_vel = vec4<f32>(x, y, imp_x, max(38.0 + imp_y, -640.0));
    insts[cid].geom = vec4<f32>(base_size, z, ang, 0.94);
    insts[cid].tint = vec4<f32>(1.0, 1.0, 1.0, 0.0);
    insts[cid].meta_u = vec4<u32>(su.s5_u.y, 2u, 0u, flake_seed);
    insts[cid].light_col = vec4<f32>(0.0);
    insts[cid].light_dir = vec4<f32>(0.0, -1.0, 0.0, 0.85);
}

@compute @workgroup_size(64)
fn cs_snow_step(@builtin(global_invocation_id) id: vec3<u32>) {
    if ((su.s5_u.z & 1u) == 0u) {
        return;
    }

    let tid = id.x;
    let l0 = su.s4_u.x;
    let l1 = su.s4_u.y;
    let l2 = su.s4_u.z;
    let l3 = su.s4_u.w;
    let active_total = l0 + l1 + l2 + l3;

    var gid = 0u;
    var inst_id = 0u;
    var is_cascade = false;
    if (tid < active_total) {
        inst_id = tid;
        if (tid < l0) {
            gid = SLICE0_OFF + tid;
        } else if (tid < l0 + l1) {
            gid = SLICE1_OFF + (tid - l0);
        } else if (tid < l0 + l1 + l2) {
            gid = SLICE2_OFF + (tid - l0 - l1);
        } else {
            gid = SLICE3_OFF + (tid - l0 - l1 - l2);
        }
    } else {
        let c_idx = tid - active_total;
        if (su.s6.w < 0.5 || c_idx >= CASCADE_CAP) {
            return;
        }
        is_cascade = true;
        gid = CASCADE_OFF + c_idx;
        inst_id = CASCADE_OFF + c_idx;
        if ((states[gid].meta_u.w & 1u) == 0u) {
            insts[inst_id].pos_vel = vec4<f32>(-9999.0, -9999.0, 0.0, 0.0);
            insts[inst_id].geom = vec4<f32>(0.0, 0.0, 0.0, 0.0);
            return;
        }
    }

    var st = states[gid];
    let width = max(su.s0.x, 1.0);
    let height = max(su.s0.y, 1.0);
    let time = su.s0.z;
    let dt = max(su.s0.w, 0.0);

    let flags = su.s5_u.z;
    let accum_on = (flags & 2u) != 0u;
    let mouse_on = (flags & 4u) != 0u;
    let edit_mode = (flags & 8u) != 0u;
    let detailed = (flags & 16u) != 0u;
    let paused = (flags & 64u) != 0u || dt <= 0.00001;
    let ledges_on = (flags & 128u) != 0u;
    let ledge_count = min(su.s5_u.w, MAX_LEDGES);

    var z = st.kin.x;
    let raw_size = st.kin.y;
    var base_size = select(raw_size * z, raw_size, is_cascade);
    let phase = st.kin.z;
    let flutter_freq = st.kin.w;
    var alpha_var = st.opt.x;
    let spin = st.opt.y;
    var angle = st.opt.z;
    let layer_idx = st.meta_u.x;
    let corr = snow_z_corridor(layer_idx);
    let wind_z_eff = clamp(su.s13.x, -1.35, 1.35);
    let wind_z_radial = clamp(su.s13.y, 0.0, 1.5);
    let z_center = vec2<f32>(
        width * clamp(su.s13.z, 0.10, 0.90),
        height * clamp(su.s13.w, 0.10, 0.90),
    );
    let z_wind_abs = abs(wind_z_eff);

    var x = st.pos_imp.x;
    var y = st.pos_imp.y;
    let prev_y = y;
    var imp_x = st.pos_imp.z;
    var imp_y = st.pos_imp.w;
    var vx = 0.0;
    var vy = 0.0;
    var local_vorticity = 0.0;

    let roll_ang = time * flutter_freq * 1.15 + phase * 1.37 + spin * 0.45;
    let is_bokeh_shape = su.s5_u.y == 1u;
    let tilt = select(
        select(0.78 + 0.22 * abs(cos(roll_ang)), 0.42 + 0.58 * abs(cos(roll_ang)), su.s5_u.y >= 2u),
        1.0,
        is_bokeh_shape
    );

    if (!paused) {
        let wind_base = su.s1.x * (0.82 + 0.14 * sin(time * 0.37) + 0.06 * cos(time * 0.83));
        let turb = su.s1.y;
        let speed_mult = su.s1.z;
        let mouse_r = max(su.s1.w, 20.0);
        let mouse_r_sq = mouse_r * mouse_r;
        let is_flung = is_cascade && ((st.meta_u.w & 2u) != 0u);
        let src_ledge_plus1 = (st.meta_u.w >> 8u) & 0xFFu;
        let damp_base = select(select(0.06, 0.18, is_cascade), 0.42, is_flung);
        let damping = pow(damp_base, dt);
        let gusts_on = (flags & 512u) != 0u;
        let gust_s = clamp(su.s8.x, 0.0, 2.0);
        let updraft_s = clamp(su.s8.y, 0.0, 2.0);

        // Aerodynamic sail & inertia factor: light fluffy snowflakes catch updrafts more strongly.
        let size_light = clamp(1.26 - base_size * 0.048, 0.74, 1.24);
        let sail = size_light * select(1.0, 0.78, is_bokeh_shape);

        let w_time = time * flutter_freq + phase;
        var flutter_x = (sin(w_time * 1.35) + 0.35 * sin(w_time * 2.7 + 1.1))
            * turb * 0.34 * min(z, 1.2)
            + cos(roll_ang) * (1.0 - tilt) * 18.0;
        var flutter_y = cos(w_time * 1.15) * (turb * 0.10 + 4.5);
        let aero_lift = sin(roll_ang * 2.0) * (1.0 - tilt) * 26.0 * min(z, 1.3);

        var wind_local_x = wind_base * z;
        var eddy_x = 0.0;
        var eddy_y = 0.0;

        if (gusts_on) {
            let p_cur = vec2<f32>(x, y);
            let wind_adv = vec2<f32>(su.s12.x, 18.0 * time);
            let gust_wave = eval_gust_pocket(p_cur, z * 0.7, time, su.s12.y);

            // True 2D divergence-free Curl Noise + vorticity spin
            let eps = 12.0;
            let psi_c = eval_stream_psi(p_cur, z, time, wind_adv, detailed);
            let psi_r = eval_stream_psi(p_cur + vec2<f32>(eps, 0.0), z, time, wind_adv, detailed);
            let psi_l = eval_stream_psi(p_cur - vec2<f32>(eps, 0.0), z, time, wind_adv, detailed);
            let psi_u = eval_stream_psi(p_cur + vec2<f32>(0.0, eps), z, time, wind_adv, detailed);
            let psi_d = eval_stream_psi(p_cur - vec2<f32>(0.0, eps), z, time, wind_adv, detailed);
            let curl_v = vec2<f32>(psi_u - psi_d, -(psi_r - psi_l)) * (185.0 / (2.0 * eps));
            let curl_omega = -(psi_r + psi_l + psi_u + psi_d - 4.0 * psi_c) * 14.0;

            let turb_eff = (turb * 0.92 + 18.0) * gust_s;
            let curl_gain = 0.90 + 1.10 * gust_wave;
            let depth_w = 0.45 + 0.55 * z;
            eddy_x = curl_v.x * turb_eff * 1.18 * curl_gain * sail * depth_w;
            eddy_y = curl_v.y * turb_eff * (0.42 + 0.48 * updraft_s) * curl_gain * sail * depth_w;

            // Smooth continuous gust direction (zero sign-flip snap when wandering wind crosses zero)
            let w_dir_s = clamp(su.s12.z, -1.0, 1.0);
            let calm_blend = 1.0 - abs(w_dir_s);
            let gust_dir = w_dir_s + cos(time * 0.28 + phase) * calm_blend;
            let gust_surge = (abs(su.s1.x) * 0.62 + 24.0) * gust_dir * gust_wave * gust_s * sail * z;
            wind_local_x = (wind_base * 0.85 * z) + gust_surge;
            eddy_y -= gust_wave * (8.0 + turb * 0.24) * updraft_s * sail * z;

            // Per-flake asynchronous helical vortex loop (individual swoop upward & spin)
            let s_bits = (st.meta_u.z >> 8u) ^ st.meta_u.z;
            let seed_a = f32(s_bits & 0xFFu) / 255.0;
            let seed_b = f32((s_bits >> 8u) & 0xFFu) / 255.0;
            let loop_freq = 0.42 + seed_a * 0.36;
            let loop_gate = sin(time * (loop_freq * 0.41) + seed_b * 19.3 + phase);
            let loop_wave = sin(time * loop_freq + phase * 2.9 + seed_b * TAU);
            let loop_burst = pow(max(loop_wave, 0.0), 2.5) * smoothstep(0.02, 0.58, loop_gate);
            if (loop_burst > 0.005) {
                let spin_dir = select(-1.0, 1.0, seed_b >= 0.5);
                let loop_theta = time * (2.6 + seed_a * 1.4) * spin_dir + phase * 2.1;
                let loop_amp = (18.0 + turb * 0.45 + 28.0 * gust_wave) * max(gust_s, 0.35) * sail * min(z, 1.35);
                let loop_up = (32.0 + turb * 0.52) * updraft_s * (0.75 + 0.55 * gust_wave) * sail * min(z, 1.35);
                flutter_x += cos(loop_theta) * loop_burst * loop_amp;
                eddy_y -= clamp(sin(loop_theta), -0.35, 1.0) * loop_burst * loop_up;
                local_vorticity += loop_burst * spin_dir * (1.8 + 1.4 * updraft_s);
            }

            // Air vorticity directly spins flakes caught inside swirling eddies
            local_vorticity += curl_omega * gust_s * (0.8 + 0.6 * gust_wave);
        } else {
            // Classic gentle sinusoidal wind eddies when vortex gusts are toggled OFF
            let nx = x * 0.0022 + z * 1.75;
            let ny = y * 0.0026 - z * 1.35;
            eddy_x = (sin(nx * 1.7 + ny * 1.3 + time * 0.62)
                + 0.55 * cos(nx * 0.8 - ny * 2.1 - time * 0.47))
                * turb * 0.58 * z;
            eddy_y = cos(nx * 1.4 - ny * 1.1 + time * 0.52) * turb * 0.14 * z;

            if (detailed) {
                let gust = sin(ny * 2.4 - time * 1.15 + nx * 0.9) * turb * 0.24 * z;
                let fine_sway = cos(w_time * 3.1 - nx * 1.9) * turb * 0.12 * min(z, 1.3);
                eddy_x += gust;
                flutter_x += fine_sway;
                eddy_y += sin(nx * 2.2 + time * 0.88) * turb * 0.06 * z;
            }
        }

        // 1. 3D depth wind shear (continuous across z so moving through Z-corridors never snaps)
        let shear_k = clamp(su.s8.z, 0.0, 1.0);
        if (shear_k > 0.005) {
            let s_mul_lo = mix(-0.35, 0.48, clamp((z - 0.41) / 0.30, 0.0, 1.0));
            let s_mul_mid = mix(0.48, 1.0, clamp((z - 0.71) / 0.30, 0.0, 1.0));
            let s_mul_hi = mix(1.0, 1.42, clamp((z - 1.01) / 0.42, 0.0, 1.0));
            let s_mul_target = select(select(s_mul_lo, s_mul_mid, z >= 0.71), s_mul_hi, z >= 1.01);
            let shear_mul = mix(1.0, s_mul_target, shear_k);

            let cross_far = -18.0 * cos(time * 0.17);
            let cross_mid = -6.0 * sin(time * 0.21);
            let cross_near = 10.0 * sin(time * 0.15);
            let c_lo = mix(cross_far, cross_mid, clamp((z - 0.41) / 0.30, 0.0, 1.0));
            let c_mid = mix(cross_mid, 0.0, clamp((z - 0.71) / 0.30, 0.0, 1.0));
            let c_hi = mix(0.0, cross_near, clamp((z - 1.01) / 0.42, 0.0, 1.0));
            let shear_cross = select(select(c_lo, c_mid, z >= 0.71), c_hi, z >= 1.01) * shear_k;
            wind_local_x = wind_local_x * shear_mul + shear_cross * sail;
        }

        // 2. Travelling diagonal squall waves (passing blizzard bands)
        let squall_on = (flags & 2048u) != 0u;
        if (squall_on && su.s10.w > 0.005) {
            let diag_x = x - (y - height * 0.5) * 0.36 * su.s10.z;
            let sq_dist = abs(diag_x - su.s10.x) / max(su.s10.y, 40.0);
            let sq_w = (1.0 - smoothstep(0.0, 1.0, sq_dist)) * su.s10.w;
            if (sq_w > 0.005) {
                wind_local_x += su.s10.z * (135.0 * sq_w * sail * (0.55 + 0.55 * z));
                eddy_y += (sin(x * 0.014 + time * 2.2 + phase) * 16.0 - 14.0) * sq_w * sail;
                local_vorticity += su.s10.z * sq_w * 2.4;
            }
        }

        // 3. Travelling local atmospheric vortices ("snow devils")
        let vortices_on = (flags & 1024u) != 0u;
        let v_cnt = min(u32(su.s11.z + 0.5), 3u);
        if (vortices_on && v_cnt > 0u) {
            let v_gain = clamp(su.s11.y, 0.1, 2.0);
            for (var vi = 0u; vi < v_cnt; vi++) {
                let vp = su.vortex_pos[vi];
                let vm = su.vortex_meta[vi];
                if (vp.w <= 0.004 && vm.w <= 0.004) {
                    continue;
                }
                let vr = max(vp.z, 40.0);
                let vdx = x - vp.x;
                let vdy = y - vp.y;
                let bound = vr * 1.25;
                if (abs(vdx) < bound && abs(vdy) < bound) {
                    let vd2 = vdx * vdx + vdy * vdy;
                    if (vd2 < bound * bound && vd2 > 4.0) {
                        let vd = sqrt(vd2);
                        let rn = vd / vr;
                        let center_damp = smoothstep(6.0, 32.0, vd);
                        let rad_dir = vec2<f32>(vdx, vdy) / vd;
                        let tang = vec2<f32>(-rad_dir.y, rad_dir.x) * vm.z;
                        let ring_prof = smoothstep(0.06, 0.36, rn) * (1.0 - smoothstep(0.45, 1.25, rn));
                        let swirl_v = tang * (235.0 * vp.w * v_gain * ring_prof * center_damp * sail);
                        let inward = clamp((rn - 0.30) * 2.0, -0.35, 1.0) * (1.0 - smoothstep(0.65, 1.25, rn)) * center_damp;
                        let suction_v = -rad_dir * (88.0 * vp.w * v_gain * inward * sail);
                        let v_lift = -95.0 * vp.w * v_gain * (1.0 - smoothstep(0.25, 1.05, rn)) * sail;
                        let burst_v = rad_dir * (290.0 * vm.w * v_gain * (1.0 - smoothstep(0.20, 1.15, rn)) * center_damp * sail);
                        imp_x += (swirl_v.x + suction_v.x + burst_v.x) * dt * 2.9;
                        imp_y += (swirl_v.y + suction_v.y + burst_v.y) * dt * 2.9;
                        eddy_y += v_lift;
                        local_vorticity += vm.z * ring_prof * vp.w * v_gain * 4.8;
                    }
                }
            }
        }

        // 4. Thermal convection updrafts around glowing garland bulbs (smooth top cushion prevents garland stalling)
        let thermal_on = (flags & 8192u) != 0u;
        let thermal_s = clamp(su.s8.w, 0.0, 2.0);
        if (thermal_on && thermal_s > 0.01 && !is_cascade) {
            let h_uv = clamp(vec2<f32>(x / width, y / height), vec2<f32>(0.0), vec2<f32>(1.0));
            let heat_e = textureSampleLevel(sim_glow_tex, sim_glow_samp, h_uv, 0.0).a;
            let top_soft = smoothstep(14.0, 48.0, y);
            let heat = smoothstep(0.08, 0.72, heat_e) * thermal_s * sail * top_soft;
            if (heat > 0.005) {
                eddy_y -= heat * 34.0;
                eddy_x += sin(time * 1.15 + phase * 2.1 + x * 0.025) * heat * 16.0;
            }
        }

        // 5. Calm air pockets: drifting zones where snow slows and hovers peacefully
        let calm_on = (flags & 4096u) != 0u;
        var calm_grav_mul = 1.0;
        var calm_z_mul = 1.0;
        if (calm_on && !is_cascade) {
            let calm_p = (vec2<f32>(x, y) - vec2<f32>(time * 22.0, -time * 11.0)) * 0.00115 + vec2<f32>(3.7, -2.1);
            let calm_w = smoothstep(0.22, 0.44, flow_noise(calm_p));
            if (calm_w > 0.005) {
                wind_local_x *= mix(1.0, 0.16, calm_w);
                eddy_x *= mix(1.0, 0.25, calm_w);
                eddy_y *= mix(1.0, 0.25, calm_w);
                flutter_x += cos(time * 1.15 + phase * 1.7) * 9.0 * calm_w;
                flutter_y += sin(time * 1.05 + phase * 2.1) * 5.0 * calm_w;
                calm_grav_mul = mix(1.0, 0.24, calm_w);
                calm_z_mul = mix(1.0, 0.22, calm_w);
            }
        }

        // 6. Frontal & radial depth wind along overlapping Z-corridors
        var vz_rate = 0.0;
        var rad_vx = 0.0;
        var rad_vy = 0.0;
        if (!is_cascade && z_wind_abs > 0.002) {
            let sail_z = 0.76 + 0.34 * size_light;
            let z_speed_scale = 0.68 * (0.45 + 0.55 * speed_mult);
            let z_depth_factor = 0.20 + 0.80 * z;
            let dz_over_z = wind_z_eff * z_speed_scale * z_depth_factor * sail_z * calm_z_mul;
            vz_rate = dz_over_z * z;

            if (wind_z_radial > 0.002) {
                let to_p = vec2<f32>(x - z_center.x, y - z_center.y);
                let to_len = length(to_p);
                let max_span = max(width, height) * 0.72;
                let clamped_len = min(to_len, max_span);
                let rad_vec = select(vec2<f32>(0.0), to_p * (clamped_len / max(to_len, 1.0)), to_len > 0.5);
                let rad_v = rad_vec * (dz_over_z * wind_z_radial);
                rad_vx = clamp(rad_v.x, -560.0, 560.0);
                rad_vy = clamp(rad_v.y, -560.0, 560.0);
            }
        }

        vx = wind_local_x + eddy_x + flutter_x;
        let cascade_fall = select(
            0.0,
            select(32.0 + 36.0 * min(st.opt.w, 1.5), 88.0 + 275.0 * min(st.opt.w, 1.45), is_flung),
            is_cascade,
        );
        let gravity_vy = (24.0 + 38.0 * z) * speed_mult * calm_grav_mul;
        let raw_vy = gravity_vy + eddy_y + flutter_y - aero_lift + cascade_fall;
        let allow_updraft = !is_cascade && ((gusts_on && updraft_s > 0.01) || (vortices_on && v_cnt > 0u) || (thermal_on && thermal_s > 0.01) || (squall_on && su.s10.w > 0.01));
        if (allow_updraft) {
            // Smooth top cushion (no hard jump at y=12 that caused 30Hz vertical shaking!)
            let top_fade = smoothstep(4.0, 64.0, y);
            let damped_vy = select(raw_vy, mix(max(gravity_vy * 0.45, raw_vy), raw_vy, top_fade), raw_vy < 0.0);
            let up_cap = max(clamp(updraft_s, 0.15, 1.8), select(0.45, 1.10, vortices_on && v_cnt > 0u));
            let min_vy = mix(10.0, -88.0 * up_cap * sail, top_fade);
            vy = max(damped_vy, min_vy);
        } else {
            vy = max(raw_vy, 6.0);
        }
        vx += rad_vx;
        vy += rad_vy;

        // Avoid slapping freshly flung snow backward on the frames immediately after the cursor flicked it
        let allow_cursor_force = mouse_on && !edit_mode && !(is_flung && st.opt.w < 0.22);
        if (allow_cursor_force) {
            let cursor = su.s2.xy;
            let cvel = su.s6.xy;
            let c_mode = u32(su.s11.x + 0.5);
            let dx = x - cursor.x;
            let dy = y - cursor.y;
            let eff_r = select(mouse_r, mouse_r * 1.25, detailed);
            if (cursor.x > -2000.0 && abs(dx) < eff_r && abs(dy) < eff_r) {
                let dist_sq = dx * dx + dy * dy;
                if (dist_sq < eff_r * eff_r && dist_sq > 4.0) {
                    let dist = sqrt(dist_sq);
                    let falloff = (eff_r - dist) / eff_r;
                    let c_damp = smoothstep(4.0, 26.0, dist);
                    let rdir = vec2<f32>(dx, dy) / dist;
                    let tang = vec2<f32>(-rdir.y, rdir.x);

                    if (c_mode == 1u) {
                        // Cursor Vortex / Galaxy Swirl mode (smooth center deadzone prevents buzzing)
                        let orbit_r = mouse_r * 0.38;
                        let rn_c = dist / max(eff_r, 1.0);
                        let ring_k = smoothstep(0.06, 0.30, rn_c) * falloff * c_damp;
                        let swirl_f = 480.0 * ring_k * sail * dt;
                        let radial_err = clamp((dist - orbit_r) / max(mouse_r * 0.48, 14.0), -0.85, 1.0);
                        let pull_f = -radial_err * 220.0 * falloff * c_damp * sail * dt;
                        imp_x += tang.x * swirl_f + rdir.x * pull_f;
                        imp_y += tang.y * swirl_f + rdir.y * pull_f - 44.0 * falloff * dt;
                        local_vorticity += ring_k * 4.8;
                    } else if (c_mode == 2u) {
                        // Cursor Magnetic Attract / Firefly Swarm mode (smooth center deadzone prevents buzzing)
                        let inner_r = mouse_r * 0.28;
                        let pull_k = clamp((dist - inner_r) / max(mouse_r * 0.48, 14.0), -0.50, 1.0);
                        let pull_f = -pull_k * 290.0 * falloff * c_damp * sail * dt;
                        let flutter_dir = select(-1.0, 1.0, sin(phase * 3.1) >= 0.0);
                        let orbit_f = 125.0 * falloff * c_damp * flutter_dir * sail * dt;
                        imp_x += rdir.x * pull_f + tang.x * orbit_f;
                        imp_y += rdir.y * pull_f + tang.y * orbit_f - 54.0 * falloff * dt;
                        local_vorticity += flutter_dir * falloff * 2.0;
                    } else {
                        // Classic Repel / Blow Away mode: lift & deflect laterally instead of slamming snow down into mounds under cursor
                        if (dist_sq < mouse_r_sq) {
                            let force = ((mouse_r - dist) / mouse_r) * 340.0 * dt;
                            let push_y = min(rdir.y, 0.18);
                            imp_x += rdir.x * force * 1.08;
                            imp_y += push_y * force - 42.0 * falloff * dt;
                        }
                    }

                    let cspeed = length(cvel);
                    if (cspeed > 12.0) {
                        let cdir = cvel / cspeed;
                        let forward_bias = clamp(0.45 + 0.55 * dot(rdir, cdir), 0.15, 1.0);
                        let wake = cvel * (falloff * falloff * 0.44 * forward_bias * dt);
                        let swirl_sign = sign(cvel.x * dy - cvel.y * dx);
                        let swirl_mag = min(cspeed, 1600.0) * 0.18 * falloff * dt;
                        imp_x += wake.x + tang.x * swirl_mag * swirl_sign;
                        imp_y += wake.y + tang.y * swirl_mag * swirl_sign;
                        local_vorticity += swirl_sign * falloff * min(cspeed * 0.005, 4.0);
                    }
                }
            }

            // Aerodynamic trailing Karman vortex wake behind mouse movement
            let wake_n = min(u32(su.s3.w + 0.5), 8u);
            let wake_gain = select(0.55, 1.0, detailed);
            for (var wi = 0u; wi < wake_n; wi++) {
                let wp = su.wake_pos[wi];
                let wv = su.wake_vel[wi];
                let wr = max(wp.z, 24.0);
                let wdx = x - wp.x;
                let wdy = y - wp.y;
                if (abs(wdx) < wr && abs(wdy) < wr) {
                    let wd2 = wdx * wdx + wdy * wdy;
                    if (wd2 < wr * wr && wd2 > 4.0) {
                        let wd = sqrt(wd2);
                        let q = 1.0 - wd / wr;
                        // Peak swirl ring inside vortex core
                        let ring = q * smoothstep(0.02, 0.36, wd / wr);
                        let life_str = wv.w * wake_gain;
                        let tang = vec2<f32>(-wdy, wdx) / wd;
                        let wspd = min(length(wv.xy), 1500.0);
                        let swirl = tang * (wv.z * wspd * 0.42 * ring * life_str * dt);
                        let drag = wv.xy * (0.20 * q * q * life_str * dt);
                        imp_x += swirl.x + drag.x;
                        imp_y += swirl.y + drag.y;
                        local_vorticity += wv.z * ring * life_str * 4.5;
                    }
                }
            }
        }

        // Click & musical beat Shockwave expanding air rings
        if (!edit_mode) {
            let sw_cnt = min(u32(su.s11.w + 0.5), 2u);
            for (var si = 0u; si < sw_cnt; si++) {
                let sw = su.shockwave[si];
                if (sw.w <= 0.005) {
                    continue;
                }
                let sdx = x - sw.x;
                let sdy = y - sw.y;
                let max_d = sw.z + 66.0;
                if (abs(sdx) < max_d && abs(sdy) < max_d) {
                    let sdist = sqrt(sdx * sdx + sdy * sdy);
                    let ring_diff = abs(sdist - sw.z);
                    if (ring_diff < 64.0 && sdist > 1.0) {
                        let band = 1.0 - smoothstep(0.0, 64.0, ring_diff);
                        let sdir = vec2<f32>(sdx, sdy) / sdist;
                        let stang = vec2<f32>(-sdir.y, sdir.x);
                        let blast = 1320.0 * band * sw.w * sail * dt;
                        imp_x += sdir.x * blast + stang.x * (blast * 0.14);
                        imp_y += sdir.y * blast - (200.0 * band * sw.w * dt);
                        local_vorticity += band * sw.w * 4.4;
                    }
                }
            }
        }

        // Full-field musical beat breath: smooth screen-wide buoyant wave + gentle airy shimmer on kicks
        let audio_bounce = clamp(su.s12.w, 0.0, 1.5);
        if (audio_bounce > 0.02 && !is_cascade) {
            let top_soft_b = smoothstep(10.0, 72.0, y);
            let wave_env = 0.65 + 0.35 * sin(x * 0.0055 - time * 2.2 + z * 1.4);
            let beat_phase = sin(phase * 3.7 + x * 0.011 + y * 0.009);
            imp_y -= audio_bounce * 135.0 * wave_env * sail * top_soft_b * dt;
            imp_x += beat_phase * audio_bounce * 46.0 * sail * dt;
            local_vorticity += beat_phase * audio_bounce * 1.8;
        }

        // Moving window bow gusts & edge Bernoulli updrafts (Y-bounds pruned)
        let in_ledge_band = ledges_on && ledge_count > 0u && y >= su.s7.x && y <= su.s7.y;
        if (in_ledge_band) {
            for (var si = 0u; si < ledge_count; si++) {
                let lr = su.ledge_rect[si];
                let s_code = u32(lr.w + 0.5);
                if (s_code != 1u || lr.z <= lr.x) {
                    continue;
                }
                if (x >= lr.x - 28.0 && x <= lr.z + 28.0 && y >= lr.y - 62.0 && y <= lr.y + 24.0) {
                    let lm = su.ledge_motion[si];
                    let win_vx = lm.z;
                    let win_dy = lm.y;
                    let y_norm = clamp(1.0 - abs(y - lr.y) / 62.0, 0.0, 1.0);
                    let w_motion = abs(win_vx) + abs(win_dy) * 18.0;
                    if (w_motion > 12.0) {
                        let lift = -min(w_motion, 950.0) * 0.24 * y_norm * dt;
                        imp_x += win_vx * (0.34 * y_norm * dt);
                        imp_y += lift;
                    } else if (detailed && abs(wind_base) > 6.0 && y <= lr.y + 4.0) {
                        let edge_l = clamp(1.0 - abs(x - lr.x) / 38.0, 0.0, 1.0);
                        let edge_r = clamp(1.0 - abs(x - lr.z) / 38.0, 0.0, 1.0);
                        let shear = max(edge_l, edge_r) * y_norm * min(abs(wind_base), 90.0);
                        imp_y -= shear * 0.35 * dt;
                    }
                }
            }
        }

        imp_x = clamp(imp_x, -820.0, 820.0);
        imp_y = clamp(imp_y, -820.0, 820.0);

        x += (vx + imp_x) * dt;
        y += (vy + imp_y) * dt;
        if (!is_cascade && z_wind_abs > 0.002) {
            z += vz_rate * dt;
        }
        imp_x *= damping;
        imp_y *= damping;

        if (detailed) {
            let air_shear = clamp((vx + imp_x) * 0.0035, -1.6, 1.6);
            angle += (spin + air_shear + local_vorticity) * dt;
        } else {
            angle += (spin + local_vorticity * 0.6) * dt;
        }

        var z_respawn_far = false;
        var z_respawn_near = false;
        if (!is_cascade) {
            if (z > corr.y) {
                z_respawn_far = true;
            } else if (z < corr.x) {
                z_respawn_near = true;
            } else if (wind_z_eff > 0.06 && wind_z_radial > 0.12) {
                let radial_out = (x < -120.0 && rad_vx < -8.0)
                    || (x > width + 120.0 && rad_vx > 8.0)
                    || (y < -120.0 && rad_vy < -8.0);
                if (radial_out) {
                    z_respawn_far = true;
                }
            }
            if (!z_respawn_far && !z_respawn_near) {
                let span = width + 240.0;
                if (x < -120.0) {
                    x += span * ceil((-120.0 - x) / span);
                } else if (x > width + 120.0) {
                    x -= span * floor((x + 120.0) / span);
                }
            }
        }

        let bins_len = u32(max(su.s3.x, 1.0));
        let bin_w = max(su.s3.y, 1.0);
        let bin_i = clamp(i32(floor(x / bin_w)), 0, i32(bins_len) - 1);
        let bin_u = u32(bin_i);

        var landed = false;

        // Prevent a moving cursor from immediately re-piling ambient snow directly underneath the brush
        let cur_p = su.s2.xy;
        let cur_spd_now = length(su.s6.xy);
        let cursor_clearing = mouse_on
            && !edit_mode
            && !is_cascade
            && cur_p.x > -2000.0
            && cur_spd_now > 24.0
            && abs(x - cur_p.x) < 62.0
            && abs(y - cur_p.y) < 52.0;

        // Window & taskbar shelf collision for mid-depth snow (layers 1 & 2) + descending cascades/flung chunks
        let net_vy = vy + imp_y;
        let cascade_can_land = is_cascade && (st.opt.w > 0.08) && (!is_flung || net_vy > 0.0);
        let can_hit_ledge = ledges_on
            && !z_respawn_far
            && !z_respawn_near
            && (flags & 32u) == 0u
            && y >= su.s7.x
            && y <= su.s7.y
            && ((layer_idx == 1u || layer_idx == 2u) || cascade_can_land);
        if (can_hit_ledge && ledge_count > 0u) {
            for (var si = 0u; si < ledge_count; si++) {
                if (is_flung && src_ledge_plus1 == si + 1u && st.opt.w < 0.42) {
                    continue;
                }
                let lr = su.ledge_rect[si];
                let s_code = u32(lr.w + 0.5);
                if (s_code != 1u || lr.z - lr.x < 10.0) {
                    continue;
                }
                if (x >= lr.x + 2.0 && x <= lr.z - 2.0) {
                    let lh = ledge_bins_in[si * bins_len + bin_u];
                    let surf_y = lr.y - lh;
                    if (prev_y <= surf_y + 6.0 && y >= surf_y && y >= prev_y - 0.5) {
                        if (lh < 24.0 && !cursor_clearing) {
                            let base_off = si * bins_len;
                            if (is_flung) {
                                // Normalized [0.22, 0.56, 0.22] kernel strictly conserves scooped snow mass
                                let carried = clamp(f32(st.meta_u.y) / 1024.0, 0.02, 2.5) * 0.90;
                                let acc_l = u32(carried * 0.56 * 1024.0 + 0.5);
                                let side_l = u32(carried * 0.22 * 1024.0 + 0.5);
                                atomicAdd(&ledge_bins_accum[base_off + bin_u], acc_l);
                                if (bin_u > 0u) {
                                    atomicAdd(&ledge_bins_accum[base_off + bin_u - 1u], side_l);
                                }
                                if (bin_u + 1u < bins_len) {
                                    atomicAdd(&ledge_bins_accum[base_off + bin_u + 1u], side_l);
                                }
                            } else {
                                let add_l = select(0.92 * z, 0.65 * z, is_cascade);
                                let acc_l = u32(max(add_l, 0.0) * 1024.0 + 0.5);
                                let side_l = u32(max(add_l * 0.52, 0.0) * 1024.0 + 0.5);
                                atomicAdd(&ledge_bins_accum[base_off + bin_u], acc_l);
                                if (bin_u > 0u) {
                                    atomicAdd(&ledge_bins_accum[base_off + bin_u - 1u], side_l);
                                }
                                if (bin_u + 1u < bins_len) {
                                    atomicAdd(&ledge_bins_accum[base_off + bin_u + 1u], side_l);
                                }
                            }
                        }
                        landed = true;
                        break;
                    }
                }
            }
        }

        let drift_x0 = su.s9.x;
        let drift_x1 = max(su.s9.z, drift_x0 + 1.0);
        let drift_floor = select(height, clamp(su.s9.w, 40.0, height), su.s9.w > 1.0);
        let in_drift_x = x >= drift_x0 && x < drift_x1;
        let bin_h = select(0.0, bins_in[bin_u], (flags & 32u) == 0u && in_drift_x);
        let floor_y = select(height + 24.0, drift_floor - bin_h, accum_on && in_drift_x);
        let allow_floor_land = !is_flung || (st.opt.w > 0.14 && net_vy > 0.0);

        if (!landed && !z_respawn_far && !z_respawn_near && allow_floor_land && y >= floor_y) {
            // Flakes drift up to 120 px past the screen; without the x test they would all
            // pile into the first and last bin.
            if (accum_on && !cursor_clearing && (flags & 32u) == 0u && in_drift_x && bin_h < 72.0) {
                var acc_u = 0u;
                var side_u = 0u;
                if (is_flung) {
                    // Normalized [0.22, 0.56, 0.22] deposit strictly conserves scooped mass (zero runaway snow mounds)
                    let carried = clamp(f32(st.meta_u.y) / 1024.0, 0.02, 2.5) * 0.90;
                    acc_u = u32(carried * 0.56 * 1024.0 + 0.5);
                    side_u = u32(carried * 0.22 * 1024.0 + 0.5);
                } else {
                    let add = 0.52 * z;
                    acc_u = u32(max(add, 0.0) * 1024.0 + 0.5);
                    side_u = u32(max(add * 0.55, 0.0) * 1024.0 + 0.5);
                }
                atomicAdd(&bins_accum[bin_u], acc_u);
                if (bin_u > 0u) {
                    let lx = (f32(bin_u - 1u) + 0.5) * bin_w;
                    if (lx >= drift_x0) {
                        atomicAdd(&bins_accum[bin_u - 1u], side_u);
                    }
                }
                if (bin_u + 1u < bins_len) {
                    let rx = (f32(bin_u + 1u) + 0.5) * bin_w;
                    if (rx <= drift_x1) {
                        atomicAdd(&bins_accum[bin_u + 1u], side_u);
                    }
                }
            }
            landed = true;
        }

        if (is_cascade) {
            let age_c = st.opt.w + dt;
            st.opt.w = age_c;
            if (age_c > 5.0) {
                alpha_var = clamp(1.0 - (age_c - 5.0) * 0.85, 0.0, 1.0);
            }
            if (landed || age_c >= 6.2 || x < -140.0 || x > width + 140.0) {
                st.meta_u.w = 0u;
                states[gid] = st;
                insts[inst_id].pos_vel = vec4<f32>(-9999.0, -9999.0, 0.0, 0.0);
                insts[inst_id].geom = vec4<f32>(0.0, 0.0, 0.0, 0.0);
                return;
            }
        } else if (z_respawn_far || z_respawn_near || landed) {
            var rng = st.meta_u.z;
            let rx = rand01(&rng);
            let ry = rand01(&rng);
            let rz = rand01(&rng);
            let rmix = rand01(&rng);
            let rsrc = rand01(&rng);
            let rang = rand01(&rng);
            st.meta_u.z = rng;

            let c_span = max(corr.y - corr.x, 0.05);
            let do_far_source = z_respawn_far || (landed && wind_z_eff > 0.05 && rmix < 0.50);
            if (do_far_source) {
                // Respawn invisibly at the far end of the Z-corridor with center-biased perspective spread
                // so headwind radial expansion never carves an empty hole around the vanishing point.
                z = corr.x + rz * min(0.05, c_span * 0.10);
                let z_mid = 0.5 * (corr.x + corr.y);
                let z_ratio = clamp(corr.x / max(z_mid, 0.2), 0.34, 0.85);
                let shrink = mix(1.0, z_ratio, clamp(wind_z_radial * 0.85, 0.0, 1.0));
                if (rsrc < 0.72) {
                    x = z_center.x + (rx - 0.5) * width * shrink;
                    y = z_center.y + (ry - 0.56) * height * shrink;
                } else {
                    x = rx * width;
                    y = ry * height;
                }
            } else if (z_respawn_near) {
                // Respawn invisibly at the near end of the Z-corridor with outer-ring bias
                // so receding tailwind convergence keeps borders lush without clumping at center.
                z = corr.y - rz * min(0.05, c_span * 0.10);
                if (rsrc < 0.65 && wind_z_radial > 0.15) {
                    let ang_s = rx * TAU;
                    let rad_s = 0.42 + 0.64 * sqrt(ry);
                    x = z_center.x + cos(ang_s) * width * 0.56 * rad_s;
                    y = z_center.y + sin(ang_s) * height * 0.56 * rad_s;
                } else {
                    x = rx * (width + 80.0) - 40.0;
                    y = ry * (height + 80.0) - 40.0;
                }
            } else {
                // Classic top-edge respawn (with smart depth placement when Z-wind is active)
                x = rx * (width + 200.0) - 100.0;
                y = -24.0 - ry * 70.0;
                if (wind_z_eff > 0.05) {
                    z = corr.x + rz * c_span * 0.55;
                } else if (wind_z_eff < -0.05) {
                    z = corr.x + (0.45 + rz * 0.52) * c_span;
                }
            }
            imp_x = 0.0;
            imp_y = 0.0;
            vx = 0.0;
            vy = (24.0 + 38.0 * z) * speed_mult;
            angle = rang * TAU;
        }

        z = clamp(z, corr.x, corr.y);
        base_size = select(raw_size * z, raw_size, is_cascade);
        st.pos_imp = vec4<f32>(x, y, imp_x, imp_y);
        st.kin.x = z;
        st.opt.x = alpha_var;
        st.opt.z = angle;
        states[gid] = st;
    } else {
        vx = su.s1.x * z;
        vy = (24.0 + 38.0 * z) * su.s1.z;
    }

    let corridor_fade = select(eval_corridor_fade(z, corr), 1.0, is_cascade);

    var wobble_scale = 1.0;
    if (detailed) {
        wobble_scale = 0.90 + 0.14 * sin(time * flutter_freq * 1.4 + phase);
    }

    // Sample LightField once per flake in compute (replaces 6x5 = 30 vertex texture samples)
    let res = max(su.s0.xy, vec2<f32>(1.0));
    let vis_size = base_size * wobble_scale * su.s3.z;
    let c_uv = clamp(vec2<f32>(x, y) / res, vec2<f32>(0.0), vec2<f32>(1.0));
    let step_px = clamp(max(18.0, vis_size * 2.2), 14.0, 48.0);
    let duv = vec2<f32>(step_px / res.x, step_px / res.y);
    let gc = textureSampleLevel(sim_glow_tex, sim_glow_samp, c_uv, 0.0);
    let gr = textureSampleLevel(sim_glow_tex, sim_glow_samp, clamp(c_uv + vec2<f32>(duv.x, 0.0), vec2<f32>(0.0), vec2<f32>(1.0)), 0.0);
    let gl = textureSampleLevel(sim_glow_tex, sim_glow_samp, clamp(c_uv - vec2<f32>(duv.x, 0.0), vec2<f32>(0.0), vec2<f32>(1.0)), 0.0);
    let gd = textureSampleLevel(sim_glow_tex, sim_glow_samp, clamp(c_uv + vec2<f32>(0.0, duv.y), vec2<f32>(0.0), vec2<f32>(1.0)), 0.0);
    let gu = textureSampleLevel(sim_glow_tex, sim_glow_samp, clamp(c_uv - vec2<f32>(0.0, duv.y), vec2<f32>(0.0), vec2<f32>(1.0)), 0.0);
    let grad = vec2<f32>(gr.a - gl.a, gd.a - gu.a);
    let grad_len = length(grad);
    let ldir = select(vec2<f32>(0.0, -1.0), grad / max(grad_len, 0.0001), grad_len > 0.004);
    let dir_str = clamp((grad_len / max(gc.a + 0.08, 0.10)) * 1.45, 0.0, 1.0);

    insts[inst_id].pos_vel = vec4<f32>(x, y, vx + imp_x, vy + imp_y);
    insts[inst_id].geom = vec4<f32>(base_size * wobble_scale, z, angle, alpha_var * corridor_fade);
    insts[inst_id].tint = vec4<f32>(1.0, 1.0, 1.0, 0.0);
    insts[inst_id].meta_u = vec4<u32>(su.s5_u.y, st.meta_u.x, 1u, st.meta_u.z);
    insts[inst_id].light_col = gc;
    insts[inst_id].light_dir = vec4<f32>(ldir, dir_str, tilt);
}

fn read_ledge_shifted(
    slot: u32,
    di: i32,
    shift_bins: i32,
    bins_len: u32,
    bin_w: f32,
    lx0: f32,
    lx1: f32,
    shed: f32,
) -> f32 {
    if (di < 0 || di >= i32(bins_len)) {
        return 0.0;
    }
    let n_px = (f32(di) + 0.5) * bin_w;
    if (n_px < lx0 || n_px > lx1) {
        return 0.0;
    }
    let s_di = di - shift_bins;
    var p_n = 0.0;
    if (s_di >= 0 && s_di < i32(bins_len)) {
        p_n = ledge_bins_in[slot * bins_len + u32(s_di)] * (1.0 - shed);
    }
    let a_n = f32(atomicLoad(&ledge_bins_accum[slot * bins_len + u32(di)])) / 1024.0;
    return min(p_n + a_n, 24.0);
}

@compute @workgroup_size(64)
fn cs_ledge_update(@builtin(global_invocation_id) id: vec3<u32>) {
    let bx = id.x;
    let slot = id.y;
    let bins_len = u32(max(su.s3.x, 1.0));
    if (bx >= bins_len || slot >= MAX_LEDGES) {
        return;
    }

    let idx = slot * bins_len + bx;
    let coord = vec2<i32>(i32(bx), i32(slot));
    let flags = su.s5_u.z;

    if ((flags & (32u | 256u)) != 0u) {
        ledge_bins_out[idx] = 0.0;
        textureStore(ledge_bins_tex_out, coord, vec4<f32>(0.0, 0.0, 0.0, 1.0));
        return;
    }

    let lr = su.ledge_rect[slot];
    let lm = su.ledge_motion[slot];
    let st_code = u32(lr.w + 0.5);
    let bin_w = max(su.s3.y, 1.0);
    let bin_px_x = (f32(bx) + 0.5) * bin_w;
    let paused = (flags & 64u) != 0u || su.s0.w <= 0.00001;
    let dt = clamp(su.s0.w, 0.0, 0.05);

    if (st_code == 0u) {
        ledge_bins_out[idx] = 0.0;
        textureStore(ledge_bins_tex_out, coord, vec4<f32>(0.0, 0.0, 0.0, 1.0));
        return;
    }

    // Window vanished (closed/minimized): convert its accumulated cap into a cloud of falling flakes
    if (st_code == 3u) {
        let old_h = ledge_bins_in[idx];
        if (!paused && old_h > 0.25 && bin_px_x >= lm.x && bin_px_x <= lm.y) {
            let count = select(1u, 2u, old_h > 4.5);
            let h_seed = (bx * 73856093u) ^ (slot * 19349663u) ^ u32(su.s0.z * 60.0);
            for (var k = 0u; k < count; k++) {
                spawn_cascade_flake(bin_px_x, lm.z - min(old_h, 16.0) * 0.45, 0.0, 16.0, h_seed + k * 7919u, bins_len, 1u, 0.45);
            }
        }
        ledge_bins_out[idx] = 0.0;
        textureStore(ledge_bins_tex_out, coord, vec4<f32>(0.0, 0.0, 0.0, 1.0));
        return;
    }

    let add_c = f32(atomicLoad(&ledge_bins_accum[idx])) / 1024.0;
    let in_new = (bin_px_x >= lr.x) && (bin_px_x <= lr.z);

    if (st_code == 2u) {
        let next_h = select(0.0, clamp(add_c, 0.0, 24.0), in_new);
        ledge_bins_out[idx] = next_h;
        textureStore(ledge_bins_tex_out, coord, vec4<f32>(next_h / 32.0, 0.0, 0.0, 1.0));
        return;
    }

    // Slot state 1 (keep / moved): read shifted previous height along with horizontal translation dx
    let shift_bins = i32(round(lm.x / bin_w));
    let src_i = i32(bx) - shift_bins;
    var prev_c = 0.0;
    if (src_i >= 0 && src_i < i32(bins_len)) {
        prev_c = ledge_bins_in[slot * bins_len + u32(src_i)];
    }

    let moved = (abs(lm.x) > 1.5) || (abs(lm.y) > 1.5);
    let shed = clamp(lm.w, 0.0, 1.0);
    var dropped_h = 0.0;
    var kept_h = prev_c;

    if (!in_new) {
        if (moved) {
            dropped_h = prev_c;
        }
        kept_h = 0.0;
    } else if (shed > 0.005) {
        dropped_h = prev_c * shed;
        kept_h = prev_c - dropped_h;
    }

    if (!paused && dropped_h > 0.28) {
        var r_seed = (bx * 83492791u) ^ (slot * 2971215073u) ^ u32(su.s0.z * 120.0);
        let roll = rand01(&r_seed);
        let prob = clamp(0.32 + dropped_h * 0.22 + shed * 0.55, 0.25, 1.0);
        if (roll <= prob) {
            spawn_cascade_flake(bin_px_x, (lr.y - lm.y) - prev_c * 0.35, lm.z, lm.y * 8.0, r_seed, bins_len, 1u, 0.45);
        }
    }

    if (!in_new) {
        ledge_bins_out[idx] = 0.0;
        textureStore(ledge_bins_tex_out, coord, vec4<f32>(0.0, 0.0, 0.0, 1.0));
        return;
    }

    var h_c = min(kept_h + add_c, 24.0);

    // Wind gust stripping on sharp window ledges + interactive cursor snow-spray
    if (!paused && h_c > 0.25) {
        let gusts_on = (flags & 512u) != 0u;
        let gust_s = clamp(su.s8.x, 0.0, 2.0);
        let updraft_s = clamp(su.s8.y, 0.0, 2.0);
        let base_w = su.s1.x;
        var eff_wind_x = base_w;
        if (gusts_on && gust_s > 0.01) {
            let g_pock = eval_gust_pocket(vec2<f32>(bin_px_x, lr.y), f32(slot) * 0.45, su.s0.z, su.s12.y);
            let w_dir = clamp(su.s12.z, -1.0, 1.0);
            eff_wind_x += (abs(base_w) * 0.65 + 32.0) * w_dir * g_pock * gust_s;
        }
        let wind_abs = abs(eff_wind_x);
        if (wind_abs > 58.0) {
            let gust_wave = sin(bin_px_x * 0.032 - su.s12.y * 0.036 + f32(slot) * 1.9);
            if (gust_wave > 0.32) {
                let w_erode = min(h_c, h_c * min((wind_abs - 58.0) * 0.011, 0.48) * dt * (0.5 + 0.5 * gust_wave));
                h_c = max(h_c - w_erode, 0.0);
                if (w_erode > 0.04) {
                    var w_seed = (bx * 2654435761u) ^ (slot * 2246822519u) ^ u32(su.s0.z * 90.0);
                    if (rand01(&w_seed) <= min(w_erode * 1.4, 0.45)) {
                        let lift_vy = select(10.0, -24.0 * clamp(updraft_s, 0.0, 1.5), gusts_on && updraft_s > 0.2);
                        spawn_cascade_flake(bin_px_x, (lr.y - lm.y) - h_c, eff_wind_x * 0.65, lift_vy, w_seed, bins_len, 1u, 0.35);
                    }
                }
            }
        }
        let mouse_on = (flags & 4u) != 0u;
        let edit_mode = (flags & 8u) != 0u;
        let brush_on = (flags & 16384u) != 0u;
        let squall_on = (flags & 2048u) != 0u;
        let surf_y = (lr.y - lm.y) - h_c;

        // Squall wave stripping snow dust ("позёмка") off window rooftops
        if (squall_on && su.s10.w > 0.05 && h_c > 0.35) {
            let diag_x = bin_px_x - (lr.y - su.s0.y * 0.5) * 0.36 * su.s10.z;
            let sq_d = abs(diag_x - su.s10.x) / max(su.s10.y, 40.0);
            let sq_w = (1.0 - smoothstep(0.0, 1.0, sq_d)) * su.s10.w;
            if (sq_w > 0.08) {
                let sq_erode = min(h_c * 0.35, sq_w * (1.8 + h_c * 0.25) * dt);
                h_c = max(h_c - sq_erode, 0.0);
                var sq_seed = (bx * 3266489917u) ^ (slot * 668265263u) ^ u32(su.s0.z * 110.0);
                if (rand01(&sq_seed) <= clamp(sq_w * 0.26, 0.02, 0.48)) {
                    spawn_cascade_flake(
                        bin_px_x,
                        surf_y,
                        su.s10.z * (145.0 + sq_w * 95.0),
                        -48.0 - sq_w * 42.0,
                        sq_seed,
                        bins_len,
                        1u,
                        0.35,
                    );
                }
            }
        }

        // Click & beat shockwave blasting snow off window ledges
        if (!edit_mode && h_c > 0.30) {
            let sw_cnt = min(u32(su.s11.w + 0.5), 2u);
            for (var si = 0u; si < sw_cnt; si++) {
                let sw = su.shockwave[si];
                if (sw.w <= 0.02) {
                    continue;
                }
                let sdx = bin_px_x - sw.x;
                let sdy = surf_y - sw.y;
                let sdist = sqrt(sdx * sdx + sdy * sdy);
                let rdiff = abs(sdist - sw.z);
                if (rdiff < 52.0) {
                    let band = (1.0 - smoothstep(0.0, 52.0, rdiff)) * sw.w;
                    let blow = min(h_c * 0.45, band * (3.2 + h_c * 0.35) * dt * 12.0);
                    h_c = max(h_c - blow, 0.0);
                    var sw_seed = (bx * 2246822519u) ^ (slot * 374761393u) ^ u32(su.s0.z * 210.0);
                    if (rand01(&sw_seed) <= clamp(band * 0.55, 0.05, 0.72)) {
                        let out_x = select(0.0, (sdx / max(sdist, 1.0)) * 210.0 * band, sdist > 1.0);
                        spawn_cascade_flake(bin_px_x, surf_y, out_x, -110.0 - 95.0 * band, sw_seed, bins_len, 1u, 0.40);
                    }
                }
            }
        }

        // Musical bass kick powder hop off window ledges (minimal erosion so caps stay lush)
        let audio_b = clamp(su.s12.w, 0.0, 1.5);
        if (audio_b > 0.36 && h_c > 0.7) {
            var ab_seed = (bx * 1597334677u) ^ (slot * 2654435761u) ^ u32(su.s0.z * 180.0);
            if (rand01(&ab_seed) <= clamp((audio_b - 0.32) * 0.14, 0.01, 0.14)) {
                let hop_erode = min(h_c * 0.06, 0.14 * audio_b * dt * 8.0);
                h_c = max(h_c - hop_erode, 0.0);
                let hop_vx = (rand01(&ab_seed) - 0.5) * 90.0 + su.s1.x * 0.35;
                spawn_cascade_flake(bin_px_x, surf_y, hop_vx, -72.0 - audio_b * 68.0, ab_seed, bins_len, 1u, 0.20);
            }
        }
    }

    // Cursor snow-plow & ballistic fling runs even on empty target bins so pushed snow can advance onto bare ledge
    if (!paused) {
        let mouse_on = (flags & 4u) != 0u;
        let edit_mode = (flags & 8u) != 0u;
        let brush_on = (flags & 16384u) != 0u;
        if (mouse_on && brush_on && !edit_mode) {
            let cursor = su.s2.xy;
            let prev_cursor = su.s2.zw;
            let cvel = su.s6.xy;
            let cspeed = length(cvel);
            let ledge_y_cur = lr.y - lm.y;
            let out_pf = eval_cursor_drift_brush(
                bin_px_x,
                ledge_y_cur - h_c * 0.5,
                h_c,
                cursor,
                prev_cursor,
                cvel,
                56.0,
                34.0,
                dt,
            );
            let pushed_out = h_c * out_pf.x;
            let flung = h_c * out_pf.y;

            // Gather snow plowed into this bin from the upwind neighbor on the same window ledge
            let dir_i = select(-1, 1, cvel.x >= 0.0);
            let up_i = i32(bx) - dir_i;
            var pushed_in = 0.0;
            if (up_i >= 0 && up_i < i32(bins_len)) {
                let up_px_x = (f32(up_i) + 0.5) * bin_w;
                if (up_px_x >= lr.x && up_px_x <= lr.z) {
                    let up_h = read_ledge_shifted(slot, up_i, shift_bins, bins_len, bin_w, lr.x, lr.z, shed);
                    let up_pf = eval_cursor_drift_brush(
                        up_px_x,
                        ledge_y_cur - up_h * 0.5,
                        up_h,
                        cursor,
                        prev_cursor,
                        cvel,
                        56.0,
                        34.0,
                        dt,
                    );
                    pushed_in = up_h * up_pf.x * 0.92;
                }
            }

            // If snow is pushed off the left/right edge of the window ledge, spill it off into a falling cascade!
            let next_px_x = (f32(i32(bx) + dir_i) + 0.5) * bin_w;
            let edge_spill = select(0.0, pushed_out, next_px_x < lr.x || next_px_x > lr.z);
            h_c = clamp(h_c - pushed_out - flung + pushed_in, 0.0, 24.0);

            let launch_mass = flung + edge_spill;
            if (launch_mass > 0.08) {
                let fling_flags = 1u | 2u | ((slot + 1u) << 8u);
                let launch_vy = clamp(cvel.y * 0.62 - 110.0 - min(cspeed * 0.16, 195.0), -640.0, -75.0);
                let launch_vx = cvel.x * 0.84;
                var c_seed = (bx * 1597334677u) ^ (slot * 3812015801u) ^ u32(su.s0.z * 180.0);
                let n_chunks = select(1u, 2u, launch_mass > 1.25);
                let spawn_p = clamp(launch_mass * 0.85, 0.25, 0.92);
                // Expected deposited mass across n_chunks equals launch_mass (zero free snow creation!)
                let per_chunk_mass = clamp(launch_mass / (f32(n_chunks) * spawn_p), 0.05, 1.40);
                for (var k = 0u; k < n_chunks; k++) {
                    if (rand01(&c_seed) <= spawn_p) {
                        spawn_cascade_flake(
                            bin_px_x,
                            ledge_y_cur - h_c,
                            launch_vx,
                            launch_vy,
                            c_seed + k * 7919u,
                            bins_len,
                            fling_flags,
                            per_chunk_mass,
                        );
                    }
                }
            }
        }
    }

    if (paused || bins_len <= 2u) {
        let clamped_p = clamp(h_c, 0.0, 24.0);
        ledge_bins_out[idx] = clamped_p;
        textureStore(ledge_bins_tex_out, coord, vec4<f32>(clamped_p / 32.0, 0.0, 0.0, 1.0));
        return;
    }

    var next_h = h_c;
    let decay = 0.045 * dt;
    let smooth_k = clamp(9.6 * dt, 0.0, 0.5);
    if (h_c > 0.008 || add_c > 0.0001) {
        let h_l = read_ledge_shifted(slot, i32(bx) - 1, shift_bins, bins_len, bin_w, lr.x, lr.z, shed);
        let h_r = read_ledge_shifted(slot, i32(bx) + 1, shift_bins, bins_len, bin_w, lr.x, lr.z, shed);
        next_h = max(h_c + (h_l + h_r - 2.0 * h_c) * smooth_k - decay, 0.0);
    }

    next_h = clamp(next_h, 0.0, 24.0);
    ledge_bins_out[idx] = next_h;
    textureStore(ledge_bins_tex_out, coord, vec4<f32>(next_h / 32.0, 0.0, 0.0, 1.0));
}

@compute @workgroup_size(64)
fn cs_bins_smooth(@builtin(global_invocation_id) id: vec3<u32>) {
    let x = id.x;
    let bins_len = u32(max(su.s3.x, 1.0));
    if (x >= bins_len) {
        return;
    }

    let flags = su.s5_u.z;
    if ((flags & 32u) != 0u) {
        bins_out[x] = 0.0;
        textureStore(bins_tex_out, vec2<i32>(i32(x), 0), vec4<f32>(0.0, 0.0, 0.0, 1.0));
        return;
    }

    let paused = (flags & 64u) != 0u || su.s0.w <= 0.00001;
    let accum_on = (flags & 2u) != 0u;
    if (paused) {
        let cur = clamp(bins_in[x], 0.0, 72.0);
        bins_out[x] = cur;
        textureStore(bins_tex_out, vec2<i32>(i32(x), 0), vec4<f32>(cur / 120.0, 0.0, 0.0, 1.0));
        return;
    }

    let bin_w = max(su.s3.y, 1.0);
    let bin_px_x = (f32(x) + 0.5) * bin_w;
    let drift_x0 = su.s9.x;
    let drift_x1 = max(su.s9.z, drift_x0 + 1.0);
    let height = max(su.s0.y, 1.0);
    let drift_floor = select(height, clamp(su.s9.w, 40.0, height), su.s9.w > 1.0);
    if (bin_px_x < drift_x0 || bin_px_x > drift_x1) {
        bins_out[x] = 0.0;
        textureStore(bins_tex_out, vec2<i32>(i32(x), 0), vec4<f32>(0.0, 0.0, 0.0, 1.0));
        return;
    }

    let add_c = f32(atomicLoad(&bins_accum[x])) / 1024.0;
    let h_c = min(bins_in[x] + add_c, 72.0);
    if (!accum_on || bins_len <= 2u) {
        bins_out[x] = h_c;
        textureStore(bins_tex_out, vec2<i32>(i32(x), 0), vec4<f32>(h_c / 120.0, 0.0, 0.0, 1.0));
        return;
    }

    let decay = 0.08 * su.s0.w;
    // Diffuse per second, not per frame, so drifts keep the same shape at 24 and 144 FPS
    // (0.16 per frame at 60 FPS, as before).
    let smooth_k = clamp(9.6 * su.s0.w, 0.0, 0.5);
    let edge_k = min(smooth_k * 1.75, 1.0);
    var next_h = h_c;
    if (x == 0u) {
        let h_r = min(bins_in[1u] + f32(atomicLoad(&bins_accum[1u])) / 1024.0, 72.0);
        if (h_c > 0.01 || h_r > 0.01) {
            next_h = max(mix(h_c, h_r, edge_k) - decay, 0.0);
        }
    } else if (x + 1u == bins_len) {
        let h_l = min(bins_in[x - 1u] + f32(atomicLoad(&bins_accum[x - 1u])) / 1024.0, 72.0);
        if (h_c > 0.01 || h_l > 0.01) {
            next_h = max(mix(h_c, h_l, edge_k) - decay, 0.0);
        }
    } else {
        let h_l = min(bins_in[x - 1u] + f32(atomicLoad(&bins_accum[x - 1u])) / 1024.0, 72.0);
        let h_r = min(bins_in[x + 1u] + f32(atomicLoad(&bins_accum[x + 1u])) / 1024.0, 72.0);
        if (h_c > 0.01 || add_c > 0.0001) {
            next_h = max(h_c + (h_l + h_r - 2.0 * h_c) * smooth_k - decay, 0.0);
        }
    }

    next_h = clamp(next_h, 0.0, 72.0);
    let mouse_on = (flags & 4u) != 0u;
    let edit_mode = (flags & 8u) != 0u;
    let brush_on = (flags & 16384u) != 0u;
    let squall_on = (flags & 2048u) != 0u;
    let drift_top_y = drift_floor - next_h;

    // Squall wave ground-blizzard blow-off ("позёмка") lifting snow dust from bottom drifts
    if (squall_on && su.s10.w > 0.05 && next_h > 0.7) {
        let diag_x = bin_px_x - (drift_top_y - height * 0.5) * 0.36 * su.s10.z;
        let sq_d = abs(diag_x - su.s10.x) / max(su.s10.y, 40.0);
        let sq_w = (1.0 - smoothstep(0.0, 1.0, sq_d)) * su.s10.w;
        if (sq_w > 0.08) {
            let sq_erode = min(next_h * 0.22, sq_w * (1.9 + next_h * 0.12) * su.s0.w);
            next_h = max(next_h - sq_erode, 0.0);
            var sq_seed = (x * 2654435761u) ^ u32(su.s0.z * 135.0);
            if (rand01(&sq_seed) <= clamp(sq_w * 0.24, 0.02, 0.42)) {
                spawn_cascade_flake(
                    bin_px_x,
                    drift_floor - next_h,
                    su.s10.z * (165.0 + sq_w * 115.0),
                    -62.0 - sq_w * 58.0,
                    sq_seed,
                    bins_len,
                    1u,
                    0.35,
                );
            }
        }
    }

    // Click & beat shockwave blasting clouds of snow dust off bottom snowdrifts
    if (!edit_mode && next_h > 0.5) {
        let sw_cnt = min(u32(su.s11.w + 0.5), 2u);
        for (var si = 0u; si < sw_cnt; si++) {
            let sw = su.shockwave[si];
            if (sw.w <= 0.02) {
                continue;
            }
            let sdx = bin_px_x - sw.x;
            let sdy = drift_top_y - sw.y;
            let sdist = sqrt(sdx * sdx + sdy * sdy);
            let rdiff = abs(sdist - sw.z);
            if (rdiff < 56.0) {
                let band = (1.0 - smoothstep(0.0, 56.0, rdiff)) * sw.w;
                let blow = min(next_h * 0.38, band * (3.6 + next_h * 0.22) * su.s0.w * 12.0);
                next_h = max(next_h - blow, 0.0);
                var sw_seed = (x * 1597334677u) ^ u32(su.s0.z * 230.0);
                if (rand01(&sw_seed) <= clamp(band * 0.52, 0.05, 0.72)) {
                    let out_x = select(0.0, (sdx / max(sdist, 1.0)) * 220.0 * band, sdist > 1.0);
                    spawn_cascade_flake(
                        bin_px_x,
                        drift_floor - next_h,
                        out_x,
                        -125.0 - 115.0 * band,
                        sw_seed,
                        bins_len,
                        1u,
                        0.40,
                    );
                }
            }
        }
    }

    // Musical bass kick powder hop off bottom snowdrifts (conservative erosion so drifts stay deep)
    let audio_b = clamp(su.s12.w, 0.0, 1.5);
    if (audio_b > 0.36 && next_h > 0.9) {
        var ab_seed = (x * 2246822519u) ^ u32(su.s0.z * 195.0);
        if (rand01(&ab_seed) <= clamp((audio_b - 0.32) * 0.15, 0.01, 0.15)) {
            let hop_erode = min(next_h * 0.04, 0.16 * audio_b * su.s0.w * 8.0);
            next_h = max(next_h - hop_erode, 0.0);
            let hop_vx = (rand01(&ab_seed) - 0.5) * 110.0 + su.s1.x * 0.35;
            spawn_cascade_flake(
                bin_px_x,
                drift_floor - next_h,
                hop_vx,
                -88.0 - audio_b * 78.0,
                ab_seed,
                bins_len,
                1u,
                0.20,
            );
        }
    }

    if (mouse_on && brush_on && !edit_mode) {
        let cursor = su.s2.xy;
        let prev_cursor = su.s2.zw;
        let cvel = su.s6.xy;
        let cspeed = length(cvel);
        let dt_b = clamp(su.s0.w, 0.0, 0.05);
        // Evaluate both outflow and upwind inflow against symmetric pre-brush heights and fixed radius_y
        // so lateral snow-plowing strictly conserves snow volume and never fabricates giant mounds.
        let out_pf = eval_cursor_drift_brush(
            bin_px_x,
            drift_floor - min(h_c, 36.0) * 0.5,
            h_c,
            cursor,
            prev_cursor,
            cvel,
            62.0,
            48.0,
            dt_b,
        );
        let pushed_out = min(next_h, h_c * out_pf.x);
        let flung = min(max(next_h - pushed_out, 0.0), h_c * out_pf.y);

        let dir_i = select(-1, 1, cvel.x >= 0.0);
        let up_i = i32(x) - dir_i;
        var pushed_in = 0.0;
        if (up_i >= 0 && up_i < i32(bins_len)) {
            let up_px_x = (f32(up_i) + 0.5) * bin_w;
            if (up_px_x >= drift_x0 && up_px_x <= drift_x1) {
                let up_h = min(bins_in[u32(up_i)] + f32(atomicLoad(&bins_accum[u32(up_i)])) / 1024.0, 72.0);
                let up_pf = eval_cursor_drift_brush(
                    up_px_x,
                    drift_floor - min(up_h, 36.0) * 0.5,
                    up_h,
                    cursor,
                    prev_cursor,
                    cvel,
                    62.0,
                    48.0,
                    dt_b,
                );
                pushed_in = up_h * up_pf.x * 0.90;
            }
        }

        next_h = clamp(next_h - pushed_out - flung + pushed_in, 0.0, 72.0);

        if (flung > 0.08) {
            let launch_vx = cvel.x * 0.86;
            let launch_vy = clamp(cvel.y * 0.62 - 120.0 - min(cspeed * 0.16, 200.0), -640.0, -85.0);
            var c_seed = (x * 747796405u) ^ u32(su.s0.z * 240.0);
            let n_chunks = select(1u, 2u, flung > 1.5);
            let spawn_p = clamp(flung * 0.72, 0.22, 0.90);
            // Expected deposited mass across n_chunks equals flung (strict mass conservation!)
            let per_chunk_mass = clamp(flung / (f32(n_chunks) * spawn_p), 0.05, 1.40);
            for (var k = 0u; k < n_chunks; k++) {
                if (rand01(&c_seed) <= spawn_p) {
                    spawn_cascade_flake(
                        bin_px_x,
                        drift_floor - next_h,
                        launch_vx,
                        launch_vy,
                        c_seed + k * 7919u,
                        bins_len,
                        1u | 2u,
                        per_chunk_mass,
                    );
                }
            }
        }
    }

    bins_out[x] = next_h;
    textureStore(bins_tex_out, vec2<i32>(i32(x), 0), vec4<f32>(next_h / 120.0, 0.0, 0.0, 1.0));
}
