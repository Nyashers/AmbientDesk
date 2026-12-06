struct FrameUniforms {
    // u0: screen_size.xy, time, dt
    u0: vec4<f32>,
    // u1: tree_rect (x, y, w, h)
    u1: vec4<f32>,
    // u2: tree_opacity, tree_enabled, edit_mode, accumulate_enabled
    u2: vec4<f32>,
    // u3: depth_scale, depth_blur, motion_blur, snow_opacity
    u3: vec4<f32>,
    // u4: custom_light_color.rgb, scene_tint_strength
    u4: vec4<f32>,
    // u5: scene_glow, halo_opacity, snow_light_reactivity, glow_scale
    u5: vec4<f32>,
    // u6: frost_width, frost_opacity, frost_detail, frost_light_response
    u6: vec4<f32>,
    // u7: mouse_pos.xy, prev_mouse_pos.xy
    u7: vec4<f32>,
    // u8: frost_brush_radius, wipe_active, frost_regrow_speed, garland_style_f
    u8: vec4<f32>,
    // u9_u: blend_mode, frost_mode, frost_reset_action, flags (1u=custom_light, 2u=desktop_ready, 4u=screen_light, 8u=shadow_fade, 16u=light_reset)
    u9_u: vec4<u32>,
    // u10: frost_blur, frost_refract, desktop_tex_w, desktop_tex_h
    u10: vec4<f32>,
    // u11: screen_light_strength, screen_light_threshold, shadow_darken, shadow_fade
    u11: vec4<f32>,
    // u12: frost_prism_strength, frost_drips_amount, window_ledges_on_f, frost_drips_on_f
    u12: vec4<f32>,
    // u13_u: drop_count, ledge_count, reserved, reserved
    u13_u: vec4<u32>,
    // u14: cond_width, cond_opacity, cond_blur, cond_refract
    u14: vec4<f32>,
    // u15: cond_beads, cond_light_response, garland_wind_sway, wind
    u15: vec4<f32>,
    // u16: drift_x0, drift_y0, drift_x1, drift_floor_y
    u16: vec4<f32>,
    // u17: bulb_scale, lens_flare_strength, lens_flare_scale, lens_flare_angle_rad
    u17: vec4<f32>,
    // u18: wire_thickness_mult, cursor_light_radius, cursor_light_strength, lens_flare_style_f
    u18: vec4<f32>,
    // u19: wire_material_f, wire_twist_density, bokeh_ring_strength, bokeh_chromatic_fringe
    u19: vec4<f32>,
    // u20: bokeh_shape_f, focus_plane_f, motion_blur_style_f, snow_ice_core
    u20: vec4<f32>,
    // u21: snow_crystal_twinkle, garland_wave_phase, garland_gust_phase, audio_sparkle_boost
    u21: vec4<f32>,
    // u22: wire_custom_color.rgb, wire_custom_color_enabled_f
    u22: vec4<f32>,
    // u23: frost_pattern_f, frost_crystal_scale, cond_style_f, cond_drop_scale
    u23: vec4<f32>,
    // u24: lens_flare_sharpness, lens_flare_chroma, lens_flare_ghosts, lens_flare_shimmer
    u24: vec4<f32>,
    // u25: lens_flare_threshold, cond_glare_strength, frost_blend_mode_f, desktop_blit_rotation_f (0=0,1=90,2=180,3=270)
    u25: vec4<f32>,
    // Active sliding condensation drops: (x, y, radius, alpha)
    drops: array<vec4<f32>, 32>,
    // Previous positions of drops for trail capsule wipe & motion orientation: (prev_x, prev_y, speed01, vx)
    drop_prev: array<vec4<f32>, 32>,
    // Active visible desktop window ledges: (x0, y, x1, active_f)
    ledges: array<vec4<f32>, 16>,
    // Damped spring-pendulum cursor wave packets along garland strands:
    // garland_pluck_pos: (origin_x, origin_y, age_sec, freq_rad)
    // garland_pluck_imp: (imp_x, imp_y, active_f, 0.0)
    garland_pluck_pos: array<vec4<f32>, 16>,
    garland_pluck_imp: array<vec4<f32>, 16>,
};

@group(0) @binding(0)
var<uniform> u: FrameUniforms;

// ==================== SHARED FULLSCREEN QUAD ====================

struct QuadOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_fullscreen(@builtin(vertex_index) vid: u32) -> QuadOut {
    var pts = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(3.0, -1.0),
        vec2<f32>(-1.0, 3.0)
    );
    let p = pts[vid];
    var out: QuadOut;
    out.pos = vec4<f32>(p, 0.0, 1.0);
    out.uv = vec2<f32>(p.x * 0.5 + 0.5, 0.5 - p.y * 0.5);
    return out;
}

// ==================== PROCEDURAL NOISE HELPERS ====================

fn hash21(p: vec2<f32>) -> f32 {
    var p3 = fract(vec3<f32>(p.x, p.y, p.x) * 0.1031);
    p3 += dot(p3, p3.yzx + 33.33);
    return fract((p3.x + p3.y) * p3.z);
}

fn hash22(p: vec2<f32>) -> vec2<f32> {
    var p3 = fract(vec3<f32>(p.x, p.y, p.x) * vec3<f32>(0.1031, 0.1030, 0.0973));
    p3 += dot(p3, p3.yzx + 33.33);
    return fract((p3.xx + p3.yz) * p3.zy);
}

fn vnoise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let uf = f * f * (3.0 - 2.0 * f);
    let a = hash21(i);
    let b = hash21(i + vec2<f32>(1.0, 0.0));
    let c = hash21(i + vec2<f32>(0.0, 1.0));
    let d = hash21(i + vec2<f32>(1.0, 1.0));
    return mix(mix(a, b, uf.x), mix(c, d, uf.x), uf.y);
}

fn fbm4(p_in: vec2<f32>) -> f32 {
    var p = p_in;
    var acc = 0.0;
    var amp = 0.5;
    let rot = mat2x2<f32>(vec2<f32>(0.8, 0.6), vec2<f32>(-0.6, 0.8));
    for (var i = 0; i < 4; i++) {
        acc += amp * vnoise(p);
        p = rot * p * 2.07 + vec2<f32>(17.1, 31.7);
        amp *= 0.5;
    }
    return acc;
}

fn ridged_frost(p_in: vec2<f32>) -> f32 {
    var p = p_in;
    var acc = 0.0;
    var amp = 0.55;
    let rot = mat2x2<f32>(vec2<f32>(0.82, 0.57), vec2<f32>(-0.57, 0.82));
    for (var i = 0; i < 4; i++) {
        let n = 1.0 - abs(vnoise(p) * 2.0 - 1.0);
        acc += amp * (n * n);
        p = rot * p * 2.25 + vec2<f32>(11.3, 23.9);
        amp *= 0.52;
    }
    return acc;
}

// ==================== TREE QUAD ====================

@group(1) @binding(0) var tree_tex: texture_2d<f32>;
@group(1) @binding(1) var linear_samp: sampler;
@group(2) @binding(0) var env_light_tex: texture_2d<f32>;
@group(2) @binding(1) var env_light_samp: sampler;

struct TreeOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) local_px: vec2<f32>,
};

@vertex
fn vs_tree(@builtin(vertex_index) vid: u32) -> TreeOut {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(0.0, 1.0),
        vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0), vec2<f32>(0.0, 1.0)
    );
    let c = corners[vid];
    let px = u.u1.xy + c * u.u1.zw;
    let ndc = vec2<f32>(
        (px.x / u.u0.x) * 2.0 - 1.0,
        1.0 - (px.y / u.u0.y) * 2.0
    );
    var out: TreeOut;
    out.pos = vec4<f32>(ndc, 0.0, 1.0);
    out.uv = c;
    out.local_px = c * u.u1.zw;
    return out;
}

@fragment
fn fs_tree(in: TreeOut) -> @location(0) vec4<f32> {
    if (u.u2.y < 0.5) {
        discard;
    }
    var col = textureSampleLevel(tree_tex, linear_samp, in.uv, 0.0) * u.u2.x;
    if (col.a > 0.005) {
        let tex_dims = max(vec2<f32>(textureDimensions(tree_tex, 0)), vec2<f32>(64.0));
        let duv_t = 2.5 / tex_dims;
        let a_l = textureSampleLevel(tree_tex, linear_samp, in.uv - vec2<f32>(duv_t.x, 0.0), 0.0).a * u.u2.x;
        let a_r = textureSampleLevel(tree_tex, linear_samp, in.uv + vec2<f32>(duv_t.x, 0.0), 0.0).a * u.u2.x;
        let a_u = textureSampleLevel(tree_tex, linear_samp, in.uv - vec2<f32>(0.0, duv_t.y), 0.0).a * u.u2.x;
        let a_d = textureSampleLevel(tree_tex, linear_samp, in.uv + vec2<f32>(0.0, duv_t.y), 0.0).a * u.u2.x;
        let edge_rim = clamp((col.a - min(min(a_l, a_r), min(a_u, a_d))) * 1.45, 0.0, 1.0);

        let s_uv = clamp(in.pos.xy / max(u.u0.xy, vec2<f32>(1.0)), vec2<f32>(0.0), vec2<f32>(1.0));
        let gc = textureSampleLevel(env_light_tex, env_light_samp, s_uv, 0.0);
        let l_rgb = max(gc.rgb, vec3<f32>(0.0));
        let l_e = max(gc.a, 0.0);
        let l_norm = 1.0 - exp(-l_e * 1.55);
        let react = max(u.u5.z, 0.0);
        let shadow_on = (u.u9_u.w & 8u) != 0u;
        let darkness = clamp(1.0 - l_norm * 1.18, 0.0, 1.0);
        let darken_k = select(0.0, clamp(u.u11.z, 0.0, 0.95), shadow_on);

        var rgb = col.rgb / max(col.a, 0.0001);
        rgb = rgb * mix(1.0, 0.72, darken_k * 0.45 * darkness);
        rgb = clamp(rgb + l_rgb * react * (0.24 + 0.62 * edge_rim), vec3<f32>(0.0), vec3<f32>(1.0));
        col = vec4<f32>(rgb * col.a, col.a);
    }
    if (u.u2.z > 0.5) {
        let edge_x = min(in.local_px.x, u.u1.z - in.local_px.x);
        let edge_y = min(in.local_px.y, u.u1.w - in.local_px.y);
        let edge = min(edge_x, edge_y);
        if (edge < 2.5) {
            let dash = step(0.45, fract((in.local_px.x + in.local_px.y) / 16.0));
            let frame_a = 0.85 * dash;
            col = vec4<f32>(mix(col.rgb, vec3<f32>(0.22, 0.74, 0.97) * frame_a, frame_a), max(col.a, frame_a));
        }
    }
    return col;
}

// ==================== SNOWDRIFTS ====================

@group(1) @binding(0) var bins_tex: texture_2d<f32>;
@group(1) @binding(1) var bins_samp: sampler;

fn eval_drift_lit_color(
    px: vec2<f32>,
    slope_h: f32,
    slope_span_px: f32,
    depth_t: f32,
    base_top: vec3<f32>,
    base_bot: vec3<f32>,
) -> vec3<f32> {
    let grain = vnoise(px * 0.14);
    let fine_grain = vnoise(px * 0.42 + vec2<f32>(11.3, 4.7));
    // Sculpted micro-relief normal combines macroscopic drift slope with powdery crust variation
    let slope_pert = slope_h + (grain - 0.5) * 1.35 + (fine_grain - 0.5) * 0.55;
    let surf_n = normalize(vec2<f32>(slope_pert, -max(slope_span_px, 1.0)));

    // Twilight matte snow base with cool sky ambient wrap and soft bottom ambient occlusion
    let sky_wrap = clamp(dot(surf_n, vec2<f32>(-0.18, -0.98)) * 0.5 + 0.5, 0.0, 1.0);
    let ao = mix(1.0, 0.66, depth_t * depth_t);
    var rgb = mix(base_top, base_bot, clamp(depth_t * 0.92, 0.0, 1.0))
        * (0.86 + 0.18 * sky_wrap)
        * (0.96 + 0.06 * (grain - 0.5))
        * ao;

    // Subtle cool rim along the upper powdery crest so hills read cleanly against dark windows
    let crest_rim = (1.0 - smoothstep(0.0, 0.26, depth_t)) * sky_wrap;
    rgb += vec3<f32>(0.05, 0.07, 0.10) * crest_rim;

    let res = max(u.u0.xy, vec2<f32>(1.0));
    let s_uv = clamp(px / res, vec2<f32>(0.0), vec2<f32>(1.0));
    let duv = vec2<f32>(22.0 / res.x, 22.0 / res.y);
    let gc = textureSampleLevel(env_light_tex, env_light_samp, s_uv, 0.0);
    let gr = textureSampleLevel(env_light_tex, env_light_samp, clamp(s_uv + vec2<f32>(duv.x, 0.0), vec2<f32>(0.0), vec2<f32>(1.0)), 0.0);
    let gl = textureSampleLevel(env_light_tex, env_light_samp, clamp(s_uv - vec2<f32>(duv.x, 0.0), vec2<f32>(0.0), vec2<f32>(1.0)), 0.0);
    let gd = textureSampleLevel(env_light_tex, env_light_samp, clamp(s_uv + vec2<f32>(0.0, duv.y), vec2<f32>(0.0), vec2<f32>(1.0)), 0.0);
    let gu = textureSampleLevel(env_light_tex, env_light_samp, clamp(s_uv - vec2<f32>(0.0, duv.y), vec2<f32>(0.0), vec2<f32>(1.0)), 0.0);
    let grad = vec2<f32>(gr.a - gl.a, gd.a - gu.a);
    let grad_len = length(grad);
    let ldir = select(vec2<f32>(0.0, -1.0), grad / max(grad_len, 0.0001), grad_len > 0.003);

    let l_rgb = max(gc.rgb, vec3<f32>(0.0));
    let l_e = max(gc.a, 0.0);
    let l_norm = 1.0 - exp(-l_e * 1.45);
    let l_tint = select(vec3<f32>(1.0, 0.96, 0.88), clamp(l_rgb / max(l_e, 0.001), vec3<f32>(0.0), vec3<f32>(1.0)), l_e > 0.002);
    let react = max(u.u5.z, 0.0);

    // Shadow adaptation: unlit drifts settle naturally into darkness so they never glare or overpower light
    let shadow_on = (u.u9_u.w & 8u) != 0u;
    let darkness = clamp(1.0 - l_norm * 1.18, 0.0, 1.0);
    let darken_k = select(0.0, clamp(u.u11.z, 0.0, 0.95), shadow_on);
    rgb = mix(rgb, rgb * vec3<f32>(0.44, 0.52, 0.66), darken_k * 0.78 * darkness);

    // Colored directional slope lighting + subsurface crest scatter with soft filmic roll-off
    // (preserves light hue instead of clipping drifts into flat chalk white)
    let raw_ndotl = clamp(dot(surf_n, ldir), 0.0, 1.0);
    let wrap_ndotl = clamp(dot(surf_n, ldir) * 0.55 + 0.45, 0.0, 1.0);
    let crest_sss = (1.0 - depth_t * 0.76) * (0.32 + 0.68 * wrap_ndotl);
    if (l_norm * react > 0.005) {
        let lr = clamp(l_norm * react, 0.0, 1.5);
        // Back-facing slopes keep cool shadow contrast while light-facing slopes pick up warm colored bounce
        let shade_mul = mix(1.0, 0.62 + 0.46 * wrap_ndotl, min(lr, 1.0));
        let tinted_base = mix(rgb, rgb * (vec3<f32>(0.50) + l_tint * 0.92), clamp(lr * 0.72, 0.0, 0.88));
        let direct_bounce = l_tint * (0.30 * lr * (0.25 + 0.75 * raw_ndotl) * (0.55 + 0.45 * (1.0 - depth_t)));
        let sss_glow = l_rgb * (0.34 * react * crest_sss);
        let lit_raw = tinted_base * shade_mul + direct_bounce + sss_glow;
        let knee = max(lit_raw - vec3<f32>(0.78), vec3<f32>(0.0));
        rgb = clamp(lit_raw - knee * (knee / (knee + vec3<f32>(0.36))), vec3<f32>(0.0), vec3<f32>(0.97));
    }

    // Fine crystalline sparkle on lit snow crests
    let sp = hash21(floor(px * 0.54));
    if (sp > 0.985 && depth_t < 0.32) {
        let tw = 0.40 + 0.60 * sin(u.u0.z * 3.5 + sp * 90.0);
        let sp_str = (0.04 + 0.24 * l_norm * react) * tw;
        rgb = clamp(rgb + mix(vec3<f32>(0.92, 0.96, 1.0), l_tint, 0.58) * sp_str, vec3<f32>(0.0), vec3<f32>(0.98));
    }
    return rgb;
}

@fragment
fn fs_drifts(in: QuadOut) -> @location(0) vec4<f32> {
    if (u.u2.w < 0.5) {
        discard;
    }
    let x_px = in.uv.x * u.u0.x;
    let y_px = in.uv.y * u.u0.y;
    let drift_x0 = u.u16.x;
    let drift_x1 = max(u.u16.z, drift_x0 + 1.0);
    let drift_floor = select(u.u0.y, clamp(u.u16.w, 40.0, u.u0.y), u.u16.w > 1.0);
    let raised_above_bottom = drift_floor < u.u0.y - 4.0;
    if (x_px < drift_x0 || x_px > drift_x1 || y_px > drift_floor + select(0.5, 2.5, raised_above_bottom)) {
        discard;
    }
    let bins_w = max(f32(textureDimensions(bins_tex, 0).x), 64.0);
    let du = 1.0 / bins_w;
    let drift_h = textureSampleLevel(bins_tex, bins_samp, vec2<f32>(in.uv.x, 0.5), 0.0).r * 120.0;
    if (drift_h <= 0.4) {
        discard;
    }
    let h_l = textureSampleLevel(bins_tex, bins_samp, vec2<f32>(clamp(in.uv.x - du, 0.0, 1.0), 0.5), 0.0).r * 120.0;
    let h_r = textureSampleLevel(bins_tex, bins_samp, vec2<f32>(clamp(in.uv.x + du, 0.0, 1.0), 0.5), 0.0).r * 120.0;

    var end_taper = 1.0;
    if (drift_x0 > 4.0) {
        end_taper *= smoothstep(0.0, 20.0, x_px - drift_x0);
    }
    if (drift_x1 < u.u0.x - 4.0) {
        end_taper *= smoothstep(0.0, 20.0, drift_x1 - x_px);
    }

    let micro = (vnoise(vec2<f32>(in.pos.x * 0.14, 1.7)) - 0.5) * min(drift_h * 0.22, 2.8)
        + (vnoise(vec2<f32>(in.pos.x * 0.42, 5.3)) - 0.5) * min(drift_h * 0.10, 1.1);
    let eff_h = max((drift_h + micro) * end_taper, 0.0);
    if (eff_h <= 0.35) {
        discard;
    }

    let top_y = drift_floor - eff_h;
    let dist_from_top = y_px - top_y;
    if (dist_from_top < -1.5) {
        discard;
    }
    if (raised_above_bottom && y_px > drift_floor) {
        let under = y_px - drift_floor;
        let sh_a = (1.0 - smoothstep(0.0, 2.2, under)) * smoothstep(0.4, 3.0, eff_h) * 0.24;
        if (sh_a <= 0.004) {
            discard;
        }
        let sh_col = vec3<f32>(0.06, 0.10, 0.18);
        return vec4<f32>(sh_col * sh_a, sh_a);
    }
    let aa = smoothstep(-1.5, 1.0, dist_from_top);
    let depth_t = clamp(dist_from_top / max(eff_h, 1.0), 0.0, 1.0);
    let rgb = eval_drift_lit_color(
        in.pos.xy,
        h_l - h_r,
        2.0 * u.u0.x * du,
        depth_t,
        vec3<f32>(0.64, 0.72, 0.83),
        vec3<f32>(0.36, 0.45, 0.58),
    );
    let thick_a = smoothstep(0.35, 3.2, eff_h);
    let alpha = aa * mix(0.45, 0.88, thick_a) * clamp(u.u3.w, 0.15, 1.0);
    return vec4<f32>(rgb * alpha, alpha);
}

// ==================== WINDOW & TASKBAR LEDGE SNOWDRIFTS ====================

struct WinDriftOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) px: vec2<f32>,
    @location(1) span: vec4<f32>, // x0, y_ledge, x1, row_v
};

@vertex
fn vs_window_drifts(
    @builtin(vertex_index) vid: u32,
    @builtin(instance_index) iid: u32,
) -> WinDriftOut {
    let l = u.ledges[iid];
    if (iid >= 16u || l.w < 0.5 || l.z - l.x < 8.0) {
        var dead: WinDriftOut;
        dead.pos = vec4<f32>(2.0, 2.0, 0.0, 1.0);
        dead.px = vec2<f32>(0.0);
        dead.span = vec4<f32>(0.0);
        return dead;
    }

    var corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(0.0, 1.0),
        vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0), vec2<f32>(0.0, 1.0)
    );
    let c = corners[vid];
    let qx0 = l.x - 2.0;
    let qx1 = l.z + 2.0;
    let qy0 = l.y - 28.0;
    let qy1 = l.y + 3.0;
    let px = vec2<f32>(mix(qx0, qx1, c.x), mix(qy0, qy1, c.y));
    let res = max(u.u0.xy, vec2<f32>(1.0));
    let ndc = vec2<f32>(
        (px.x / res.x) * 2.0 - 1.0,
        1.0 - (px.y / res.y) * 2.0
    );

    var out: WinDriftOut;
    out.pos = vec4<f32>(ndc, 0.0, 1.0);
    out.px = px;
    out.span = vec4<f32>(l.x, l.y, l.z, (f32(iid) + 0.5) / 16.0);
    return out;
}

@fragment
fn fs_window_drifts(in: WinDriftOut) -> @location(0) vec4<f32> {
    if (u.u12.z < 0.5) {
        discard;
    }
    let x0 = in.span.x;
    let y_ledge = in.span.y;
    let x1 = in.span.z;
    let row_v = in.span.w;

    let end_taper = smoothstep(0.0, 14.0, in.px.x - x0) * smoothstep(0.0, 14.0, x1 - in.px.x);
    if (end_taper <= 0.002) {
        discard;
    }

    let u_x = clamp(in.px.x / max(u.u0.x, 1.0), 0.0, 1.0);
    let bins_w = max(f32(textureDimensions(bins_tex, 0).x), 64.0);
    let du = 1.0 / bins_w;
    let u_l = clamp(u_x - du, 0.0, 1.0);
    let u_r = clamp(u_x + du, 0.0, 1.0);
    let h_norm = textureSampleLevel(bins_tex, bins_samp, vec2<f32>(u_x, row_v), 0.0).r;
    let drift_h = h_norm * 32.0 * end_taper;
    if (drift_h <= 0.30) {
        discard;
    }

    let px_l = u_l * max(u.u0.x, 1.0);
    let px_r = u_r * max(u.u0.x, 1.0);
    let taper_l = smoothstep(0.0, 14.0, px_l - x0) * smoothstep(0.0, 14.0, x1 - px_l);
    let taper_r = smoothstep(0.0, 14.0, px_r - x0) * smoothstep(0.0, 14.0, x1 - px_r);
    let h_l = textureSampleLevel(bins_tex, bins_samp, vec2<f32>(u_l, row_v), 0.0).r * 32.0 * taper_l;
    let h_r = textureSampleLevel(bins_tex, bins_samp, vec2<f32>(u_r, row_v), 0.0).r * 32.0 * taper_r;

    let micro = (vnoise(vec2<f32>(in.px.x * 0.16, f32(row_v) * 19.0 + 2.3)) - 0.5) * min(drift_h * 0.22, 2.2)
        + (vnoise(vec2<f32>(in.px.x * 0.45, f32(row_v) * 37.0 + 7.1)) - 0.5) * min(drift_h * 0.10, 0.9);
    let eff_h = max(drift_h + micro * end_taper, 0.20);

    let dist_up = y_ledge - in.px.y;
    if (dist_up > eff_h + 1.5 || dist_up < -1.5) {
        discard;
    }

    // Soft ambient contact shadow along top window edge beneath settled snow
    if (dist_up < 0.0) {
        let contact = (1.0 - smoothstep(0.0, 1.5, -dist_up)) * smoothstep(0.35, 2.8, drift_h) * 0.22;
        if (contact <= 0.003) {
            discard;
        }
        return vec4<f32>(0.02 * contact, 0.04 * contact, 0.08 * contact, contact);
    }

    let top_aa = 1.0 - smoothstep(eff_h - 1.35, eff_h + 1.05, dist_up);
    let crest_t = clamp(dist_up / max(eff_h, 1.0), 0.0, 1.0);
    let rgb = eval_drift_lit_color(
        in.pos.xy,
        h_l - h_r,
        2.0 * max(u.u0.x, 1.0) * du,
        1.0 - crest_t,
        vec3<f32>(0.68, 0.76, 0.86),
        vec3<f32>(0.40, 0.49, 0.62),
    );

    let thick_a = clamp(0.44 + eff_h * 0.12, 0.0, 0.88);
    let alpha = top_aa * thick_a * clamp(u.u3.w, 0.15, 1.0);
    if (alpha <= 0.003) {
        discard;
    }
    return vec4<f32>(rgb * alpha, alpha);
}

// ==================== GARLAND WIRES, LED STRIP & NEON DIFFUSER TUBE ====================

@group(1) @binding(0) var wire_glow_tex: texture_2d<f32>;
@group(1) @binding(1) var wire_samp: sampler;

struct WireIn {
    @location(0) pos: vec2<f32>,
    @location(1) edge: f32,
    @location(2) sway: f32,
    @location(3) kind_f: f32,
    @location(4) arc_px: f32,
};

struct WireOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) edge: f32,
    @location(1) kind_f: f32,
    @location(2) screen_uv: vec2<f32>,
    @location(3) arc_px: f32,
};

fn rot2d(p: vec2<f32>, ang: f32) -> vec2<f32> {
    let ca = cos(ang);
    let sa = sin(ang);
    return vec2<f32>(p.x * ca - p.y * sa, p.x * sa + p.y * ca);
}

fn eval_garland_sway(pos_px: vec2<f32>, sway_w: f32) -> vec2<f32> {
    var dx = 0.0;
    var dy_extra = 0.0;
    let amp = max(u.u15.z, 0.0);
    if (amp > 0.002 && sway_w > 0.001) {
        let wind = u.u15.w;
        let time = u.u0.z;
        let wave_phase = u.u21.y;
        let gust_phase = u.u21.z;
        let lean_x = clamp(wind / 95.0, -1.25, 1.25) * 10.5;
        // Uses monotonically integrated phases (u21.y, u21.z) so dynamic wandering wind never causes phase snaps!
        // Depends only on pos_px.x (not pos_px.y) so drop-leads and hanging bulbs move in lockstep.
        let wave = sin(pos_px.x * 0.0080 - wave_phase) * 0.65
            + 0.35 * sin(pos_px.x * 0.017 + time * 1.95);
        let gust_env = 0.62 + 0.38 * sin(pos_px.x * 0.0032 - gust_phase);
        dx += (lean_x + wave * (4.8 + min(abs(wind), 140.0) * 0.065) * gust_env) * amp * sway_w;
    }

    // Damped spring-pendulum traveling waves excited by cursor swipes (free inertial oscillation, zero rigid barrier)
    let cursor_react = (u.u9_u.w & 128u) != 0u;
    if (cursor_react && sway_w > 0.01) {
        let sw_k = max(sway_w, 0.25);
        for (var pi = 0u; pi < 16u; pi++) {
            let imp = u.garland_pluck_imp[pi];
            if (imp.z < 0.5) {
                continue;
            }
            let pp = u.garland_pluck_pos[pi];
            let age = pp.z;
            if (age <= 0.0 || age > 3.4) {
                continue;
            }
            let dx_o = pos_px.x - pp.x;
            let dy_o = pos_px.y - pp.y;
            let d_along = length(vec2<f32>(dx_o, dy_o * 0.85));
            let t_loc = age - d_along * 0.0024;
            if (t_loc > 0.0) {
                let y_gate = exp(-(dy_o * dy_o) / (2.0 * 115.0 * 115.0));
                let fade_out = 1.0 - smoothstep(2.6, 3.35, age);
                let env = exp(-d_along / 155.0) * y_gate * exp(-t_loc * 1.45) * (1.0 - exp(-t_loc * 18.0)) * fade_out;
                let osc = sin(t_loc * pp.w);
                dx += imp.x * osc * env * sw_k;
                dy_extra += imp.y * osc * env * sw_k;
            }
        }
    }

    // Smooth soft saturation (tanh) instead of hard clamp so overlapping waves never freeze flat at peak
    dx = 28.0 * tanh(clamp(dx / 28.0, -6.0, 6.0));
    let dy_soft = 9.5 * tanh(clamp(dy_extra / 9.5, -6.0, 6.0));
    let dy = -(dx * dx) * 0.0052 + dy_soft;
    return vec2<f32>(dx, dy);
}

fn eval_garland_cursor_boost(pos_px: vec2<f32>) -> f32 {
    if ((u.u9_u.w & 128u) == 0u || u.u7.x <= -5000.0) {
        return 0.0;
    }
    let dist = length(pos_px - u.u7.xy);
    if (dist >= 105.0) {
        return 0.0;
    }
    let k = 1.0 - dist / 105.0;
    return k * k * 0.28;
}

@vertex
fn vs_wire(in: WireIn) -> WireOut {
    let swayed = in.pos + eval_garland_sway(in.pos, in.sway);
    let screen_uv = clamp(swayed / max(u.u0.xy, vec2<f32>(1.0)), vec2<f32>(0.0), vec2<f32>(1.0));
    let ndc = vec2<f32>(
        screen_uv.x * 2.0 - 1.0,
        1.0 - screen_uv.y * 2.0
    );
    var out: WireOut;
    out.pos = vec4<f32>(ndc, 0.0, 1.0);
    out.edge = in.edge;
    out.kind_f = in.kind_f;
    out.screen_uv = screen_uv;
    out.arc_px = in.arc_px;
    return out;
}

@fragment
fn fs_wire(in: WireOut) -> @location(0) vec4<f32> {
    let wire_thick = u.u18.x;
    if (wire_thick <= 0.05) {
        discard;
    }
    let style = u32(u.u8.w + 0.5);
    let wire_mat = u32(u.u19.x + 0.5);
    let vol_3d = (u.u9_u.w & 32u) != 0u;
    let is_drop = in.kind_f > 0.5;
    let e = in.edge;
    let ae = abs(e);

    let gl_c = textureSampleLevel(wire_glow_tex, wire_samp, in.screen_uv, 0.0);
    let local_e = clamp(gl_c.a, 0.0, 1.5);
    let local_light = select(
        clamp(u.u4.rgb, vec3<f32>(0.0), vec3<f32>(1.0)),
        clamp(gl_c.rgb / max(gl_c.a, 0.002), vec3<f32>(0.0), vec3<f32>(1.0)),
        gl_c.a > 0.005
    );

    // 1. Translucent Neon Diffuser Tube ("Лента в тубусе / дюралайт")
    if (style == 6u) {
        let tube_aa = 1.0 - smoothstep(0.84, 1.0, ae);
        if (tube_aa <= 0.002) {
            discard;
        }
        // Smooth multi-tap along nearby screen space so light diffuses continuously inside the silicone tube
        let px_uv = 1.0 / max(u.u0.xy, vec2<f32>(1.0));
        var gl_d = gl_c * 0.42;
        gl_d += textureSampleLevel(wire_glow_tex, wire_samp, in.screen_uv + vec2<f32>(-10.0 * px_uv.x, 0.0), 0.0) * 0.16;
        gl_d += textureSampleLevel(wire_glow_tex, wire_samp, in.screen_uv + vec2<f32>(10.0 * px_uv.x, 0.0), 0.0) * 0.16;
        gl_d += textureSampleLevel(wire_glow_tex, wire_samp, in.screen_uv + vec2<f32>(0.0, -10.0 * px_uv.y), 0.0) * 0.13;
        gl_d += textureSampleLevel(wire_glow_tex, wire_samp, in.screen_uv + vec2<f32>(0.0, 10.0 * px_uv.y), 0.0) * 0.13;

        let diff_e = clamp(gl_d.a * 1.25, 0.0, 1.6);
        let diff_hue = select(
            local_light,
            clamp(gl_d.rgb / max(gl_d.a, 0.002), vec3<f32>(0.0), vec3<f32>(1.0)),
            gl_d.a > 0.004
        );
        let nz = sqrt(max(1.0 - ae * ae, 0.0));
        let rim = (1.0 - nz) * (1.0 - nz);

        // Outer translucent casing tint (smoky dark for Black, crystal-clear silicone for Translucent/etc.)
        let wire_custom_on = u.u22.w > 0.5;
        let wire_custom_rgb = clamp(u.u22.rgb, vec3<f32>(0.0), vec3<f32>(1.0));
        var shell_col = vec3<f32>(0.76, 0.84, 0.92);
        var shell_a = 0.28;
        if (wire_mat == 0u) {
            shell_col = vec3<f32>(0.09, 0.10, 0.12);
            shell_a = 0.46;
        } else if (wire_mat == 1u) {
            shell_col = vec3<f32>(0.22, 0.30, 0.27);
            shell_a = 0.38;
        }
        if (wire_custom_on) {
            shell_col = mix(shell_col, wire_custom_rgb, 0.78);
            shell_a = max(shell_a, 0.36);
        }

        let lit_w = clamp(diff_e * 0.85, 0.0, 1.0);
        let core_t = ae * 2.1;
        let core_hot = exp(-(core_t * core_t)) * clamp(diff_e * 0.72, 0.0, 0.86);
        let inner_col = clamp(
            diff_hue * (0.48 + 0.72 * mix(0.42, 1.0, nz)) + vec3<f32>(1.0, 0.99, 0.96) * (core_hot * 0.56),
            vec3<f32>(0.0),
            vec3<f32>(1.0)
        );

        var rgb = mix(shell_col, inner_col, lit_w);
        var alpha = mix(shell_a, 0.93, lit_w) * tube_aa;
        if (vol_3d) {
            // Glossy curved glass/silicone highlight along upper cylinder wall + crisp Fresnel edge
            let gt = (e + 0.48) * 4.2;
            let gloss = exp(-(gt * gt)) * (0.44 + 0.28 * lit_w);
            let rim_hi = rim * (0.34 + 0.22 * lit_w);
            let rim_col = mix(vec3<f32>(0.90, 0.95, 1.0), diff_hue, 0.35 * lit_w);
            rgb = clamp(rgb + vec3<f32>(1.0, 0.99, 0.98) * gloss + rim_col * rim_hi, vec3<f32>(0.0), vec3<f32>(1.0));
            alpha = clamp(alpha + (gloss * 0.40 + rim_hi * 0.48) * tube_aa, 0.0, 0.98);
        }
        return vec4<f32>(rgb * alpha, alpha);
    }

    // 2. Flat Flexible LED Strip ("Светодиодная лента")
    if (style == 5u) {
        let strip_aa = 1.0 - smoothstep(0.84, 1.0, ae);
        if (strip_aa <= 0.002) {
            discard;
        }
        var pcb_col = vec3<f32>(0.065, 0.070, 0.082);
        var base_a = 0.92;
        if (wire_mat == 1u) {
            pcb_col = vec3<f32>(0.08, 0.16, 0.11);
            base_a = 0.90;
        } else if (wire_mat == 2u || wire_mat == 3u) {
            pcb_col = vec3<f32>(0.84, 0.87, 0.91);
            base_a = 0.56;
        } else if (wire_mat == 4u) {
            pcb_col = vec3<f32>(0.24, 0.16, 0.10);
            base_a = 0.92;
        }
        if (u.u22.w > 0.5) {
            pcb_col = clamp(u.u22.rgb, vec3<f32>(0.0), vec3<f32>(1.0));
        }
        var rgb = pcb_col;
        if (vol_3d) {
            // Subtle copper bus rails along the PCB strip + delicate outer tape bevel
            let rt = (ae - 0.58) * 10.0;
            let rail = exp(-(rt * rt)) * 0.24;
            let bevel = smoothstep(0.70, 0.92, ae) * 0.12;
            rgb = clamp(rgb + vec3<f32>(0.74, 0.58, 0.36) * rail + vec3<f32>(bevel), vec3<f32>(0.0), vec3<f32>(1.0));
        }
        let bounce = clamp(local_e * 0.65, 0.0, 0.78);
        rgb = clamp(rgb + local_light * (bounce * 0.58), vec3<f32>(0.0), vec3<f32>(1.0));
        let alpha = clamp(mix(base_a, 0.96, bounce * 0.45), 0.0, 0.98) * strip_aa;
        return vec4<f32>(rgb * alpha, alpha);
    }

    // 3. Classic Bulb Cables, Tight Organic Braided Twin-Wire & Translucent Micro-Leads
    let braid_on = (u.u9_u.w & 1024u) != 0u;
    if (braid_on) {
        let twist_dens = clamp(u.u19.y, 0.5, 2.0);
        let pitch_px = 17.5 / twist_dens;
        let theta = in.arc_px * (6.2831853 / pitch_px);

        // Organic irregular slack pockets along the garland: most of the cord is tightly laid over
        // itself as one solid twisted cable, while occasional natural pockets slightly part to show
        // delicate micro-gaps ("окошки") between the strands.
        let w_a = sin(in.arc_px * 0.021 + 0.6);
        let w_b = sin(in.arc_px * 0.053 + 2.3);
        let w_c = cos(in.arc_px * 0.011 - 0.9);
        let slack_raw = (w_a * 0.55 + w_b * 0.45) * 0.5 + 0.5;
        let pocket = smoothstep(0.56, 0.92, slack_raw) * smoothstep(-0.18, 0.62, w_c);

        let amp_tight = select(0.24, 0.16, is_drop);
        let amp_loose = select(0.54, 0.34, is_drop);
        let amp = mix(amp_tight, amp_loose, pocket);
        let fine_mat = wire_mat == 3u || wire_mat == 4u;
        let sr = mix(select(0.49, 0.44, fine_mat), select(0.43, 0.39, fine_mat), pocket);
        let c_shift = select(0.05 * sin(in.arc_px * 0.037), 0.0, is_drop);

        let wave_s = sin(theta);
        let c1 = amp * wave_s + c_shift;
        let c2 = -amp * wave_s + c_shift;
        let z1 = cos(theta);

        let u1 = (e - c1) / sr;
        let u2 = (e - c2) / sr;

        var front_u = u2;
        var back_u = u1;
        if (z1 >= 0.0) {
            front_u = u1;
            back_u = u2;
        }
        let front_d = abs(front_u);
        let back_d = abs(back_u);

        let sep = abs(c1 - c2) / max(amp * 2.0, 0.01);
        // Diagonal contact shadow cast by the overlapping top strand onto the underlying strand
        let overlap_groove = smoothstep(0.58, 1.02, front_d) * (1.0 - smoothstep(1.02, 1.56, front_d));
        let under_shadow = 1.0 - smoothstep(0.0, 1.20, front_d);
        let back_ao = clamp(
            mix(0.46, 0.86, smoothstep(0.0, 0.80, sep)) * (1.0 - overlap_groove * 0.54 - under_shadow * 0.32),
            0.22,
            0.92
        );
        let front_lift = 1.0 + 0.12 * (1.0 - sep * 0.65);

        var f_rgb = vec3<f32>(0.0);
        var f_a = 0.0;
        var b_rgb = vec3<f32>(0.0);
        var b_a = 0.0;

        let fd_c = min(front_d, 1.0);
        let bd_c = min(back_d, 1.0);
        let f_cyl = sqrt(max(1.0 - fd_c * fd_c, 0.0));
        let b_cyl = sqrt(max(1.0 - bd_c * bd_c, 0.0));
        let f_glint = clamp(1.0 - abs(front_u + 0.24) * 1.95, 0.0, 1.0);
        let b_glint = clamp(1.0 - abs(back_u + 0.24) * 1.95, 0.0, 1.0);
        let f_rim = (1.0 - f_cyl) * (1.0 - f_cyl);
        let b_rim = (1.0 - b_cyl) * (1.0 - b_cyl);
        let f_cov = 1.0 - smoothstep(0.62, 1.04, front_d);
        let b_cov = 1.0 - smoothstep(0.62, 1.04, back_d);

        let loc_e = clamp(local_e, 0.0, 1.0);
        let wire_custom_on = u.u22.w > 0.5;
        let wire_custom_rgb = clamp(u.u22.rgb, vec3<f32>(0.0), vec3<f32>(1.0));
        if (wire_mat == 2u) {
            // Braided translucent clear silicone sleeves with two spiraling metallic inner cores
            let f_core = 1.0 - smoothstep(0.08, 0.38, front_d);
            let b_core = 1.0 - smoothstep(0.08, 0.38, back_d);
            let sleeve_base = select(vec3<f32>(0.84, 0.90, 0.98), mix(vec3<f32>(0.84, 0.90, 0.98), wire_custom_rgb, 0.80), wire_custom_on);
            let sleeve = mix(sleeve_base, local_light, 0.34 + 0.32 * loc_e);
            let core_tint = select(vec3<f32>(0.78, 0.83, 0.90), mix(vec3<f32>(0.78, 0.83, 0.90), wire_custom_rgb, 0.55), wire_custom_on);
            let f_core_c = core_tint * (0.62 + 0.42 * f_glint);
            let b_core_c = core_tint * 0.94 * (0.58 + 0.38 * b_glint);
            f_rgb = clamp(mix(sleeve * (0.64 + 0.48 * f_rim), f_core_c, f_core * 0.64) + local_light * (0.30 * loc_e), vec3<f32>(0.0), vec3<f32>(1.0));
            b_rgb = clamp(mix(sleeve * (0.60 + 0.44 * b_rim), b_core_c, b_core * 0.64) + local_light * (0.24 * loc_e), vec3<f32>(0.0), vec3<f32>(1.0));
            let drop_k = select(1.0, 0.85, is_drop);
            f_a = f_cov * clamp((0.28 + 0.32 * f_rim + 0.25 * f_core + 0.16 * loc_e) * drop_k, 0.0, 0.84);
            b_a = b_cov * clamp((0.26 + 0.30 * b_rim + 0.24 * b_core + 0.14 * loc_e) * drop_k, 0.0, 0.80);
        } else if (wire_mat == 3u) {
            // Braided ultra-fine semi-translucent twin micro-filaments
            let f_fine = 1.0 - smoothstep(0.36, 0.98, front_d);
            let b_fine = 1.0 - smoothstep(0.36, 0.98, back_d);
            let fil_base = select(vec3<f32>(0.70, 0.76, 0.85), wire_custom_rgb, wire_custom_on);
            let base_c = mix(fil_base, local_light, select(0.42, 0.26, wire_custom_on) + 0.28 * loc_e);
            f_rgb = clamp(base_c * (0.72 + 0.42 * f_cyl * f_cyl) + vec3<f32>(0.24) * f_glint, vec3<f32>(0.0), vec3<f32>(1.0));
            b_rgb = clamp(base_c * (0.68 + 0.38 * b_cyl * b_cyl) + vec3<f32>(0.18) * b_glint, vec3<f32>(0.0), vec3<f32>(1.0));
            let drop_k = select(0.58, 0.48, is_drop);
            f_a = f_fine * clamp(drop_k + 0.22 * loc_e, 0.0, 0.84);
            b_a = b_fine * clamp(drop_k + 0.18 * loc_e, 0.0, 0.80);
        } else if (wire_mat == 4u) {
            // Gleaming braided twin copper/metallic wire
            let base_copper = select(vec3<f32>(0.58, 0.40, 0.25), wire_custom_rgb, wire_custom_on);
            let f_spec = f_cyl * f_cyl;
            let b_spec = b_cyl * b_cyl;
            let sheen_c = mix(vec3<f32>(0.32, 0.22, 0.12), vec3<f32>(0.28, 0.28, 0.30), select(0.0, 0.65, wire_custom_on));
            f_rgb = clamp(base_copper * (0.62 + 0.56 * f_spec) + sheen_c * f_glint + local_light * (0.40 * f_spec), vec3<f32>(0.0), vec3<f32>(1.0));
            b_rgb = clamp(base_copper * (0.58 + 0.50 * b_spec) + sheen_c * 0.75 * b_glint + local_light * (0.32 * b_spec), vec3<f32>(0.0), vec3<f32>(1.0));
            f_a = f_cov * 0.90;
            b_a = b_cov * 0.88;
        } else {
            // Braided black rubber cord (0u) or dark evergreen twin-cord (1u) or custom painted cord
            let default_col = select(vec3<f32>(0.050, 0.055, 0.066), vec3<f32>(0.095, 0.205, 0.138), wire_mat == 1u);
            let base_col = select(default_col, wire_custom_rgb, wire_custom_on);
            let glint_str = select(0.28, 0.30, wire_mat == 1u) * (0.50 + 0.80 * loc_e);
            f_rgb = clamp(base_col * (0.66 + 0.50 * f_cyl) + local_light * (f_glint * glint_str) + vec3<f32>(0.085) * f_glint * f_cyl, vec3<f32>(0.0), vec3<f32>(1.0));
            b_rgb = clamp(base_col * (0.62 + 0.46 * b_cyl) + local_light * (b_glint * glint_str * 0.8) + vec3<f32>(0.065) * b_glint * b_cyl, vec3<f32>(0.0), vec3<f32>(1.0));
            let base_a = select(0.94, 0.84, is_drop);
            f_a = f_cov * base_a;
            b_a = b_cov * base_a;
        }

        let front_premul = clamp(f_rgb * front_lift, vec3<f32>(0.0), vec3<f32>(1.0)) * f_a;
        let back_premul = (b_rgb * back_ao) * b_a;
        let out_rgb = clamp(front_premul + back_premul * (1.0 - f_a), vec3<f32>(0.0), vec3<f32>(1.0));
        let out_a = clamp(f_a + b_a * (1.0 - f_a), 0.0, 1.0);
        if (out_a <= 0.002) {
            discard;
        }
        return vec4<f32>(out_rgb, out_a);
    }

    let edge_aa = 1.0 - smoothstep(0.55, 1.0, ae);
    if (edge_aa <= 0.002) {
        discard;
    }
    let cyl = pow(max(1.0 - ae * 0.92, 0.0), 1.4);
    let top_glint = clamp(1.0 - abs(e + 0.26) * 1.9, 0.0, 1.0);
    let nz = sqrt(max(1.0 - ae * ae, 0.0));
    let rim = (1.0 - nz) * (1.0 - nz);

    let wire_custom_on = u.u22.w > 0.5;
    let wire_custom_rgb = clamp(u.u22.rgb, vec3<f32>(0.0), vec3<f32>(1.0));
    if (wire_mat == 2u) {
        // Translucent clear PVC/silicone wire with inner silver strand & light piping
        let core_w = 1.0 - smoothstep(0.08, 0.34, ae);
        let core_base = select(vec3<f32>(0.72, 0.77, 0.84), mix(vec3<f32>(0.72, 0.77, 0.84), wire_custom_rgb, 0.55), wire_custom_on);
        let core_col = core_base * (0.65 + 0.35 * top_glint);
        let clear_base = select(vec3<f32>(0.84, 0.90, 0.98), mix(vec3<f32>(0.84, 0.90, 0.98), wire_custom_rgb, 0.80), wire_custom_on);
        let clear_col = mix(clear_base, local_light, 0.34 + 0.30 * clamp(local_e, 0.0, 1.0));
        let rgb = clamp(mix(clear_col * (0.68 + 0.45 * rim), core_col, core_w * 0.52) + local_light * (0.28 * clamp(local_e, 0.0, 1.0)), vec3<f32>(0.0), vec3<f32>(1.0));
        let drop_k = select(1.0, 0.84, is_drop);
        let alpha = edge_aa * clamp((0.26 + 0.32 * rim + 0.16 * core_w + 0.16 * clamp(local_e, 0.0, 1.0)) * drop_k, 0.0, 0.78);
        return vec4<f32>(rgb * alpha, alpha);
    } else if (wire_mat == 3u) {
        // Ultra-fine semi-translucent micro-leads to every bulb
        let fine_aa = 1.0 - smoothstep(0.32, 0.96, ae);
        if (fine_aa <= 0.002) {
            discard;
        }
        let shimmer = pow(max(1.0 - ae, 0.0), 1.6);
        let fil_base = select(vec3<f32>(0.68, 0.74, 0.82), wire_custom_rgb, wire_custom_on);
        let base_c = mix(fil_base, local_light, select(0.42, 0.26, wire_custom_on) + 0.26 * clamp(local_e, 0.0, 1.0));
        let rgb = clamp(base_c * (0.72 + 0.42 * shimmer) + vec3<f32>(0.22) * top_glint, vec3<f32>(0.0), vec3<f32>(1.0));
        let drop_k = select(0.56, 0.46, is_drop);
        let alpha = fine_aa * clamp(drop_k + 0.22 * clamp(local_e, 0.0, 1.0), 0.0, 0.80);
        return vec4<f32>(rgb * alpha, alpha);
    } else if (wire_mat == 4u) {
        // Gleaming copper-silver fairy wire
        let w_edge = ae * 1.18;
        let a = (1.0 - smoothstep(0.45, 1.0, w_edge)) * 0.88;
        if (a <= 0.002) {
            discard;
        }
        let spec = pow(clamp(1.0 - w_edge, 0.0, 1.0), 1.8);
        let base_copper = select(vec3<f32>(0.54, 0.38, 0.25), wire_custom_rgb, wire_custom_on);
        let rgb = clamp(base_copper * (0.70 + 0.46 * spec) + local_light * (0.38 * spec), vec3<f32>(0.0), vec3<f32>(1.0));
        return vec4<f32>(rgb * a, a);
    } else {
        // Black rubber cable (0u) or Dark evergreen cord (1u) or custom painted cord
        let default_col = select(vec3<f32>(0.045, 0.048, 0.056), vec3<f32>(0.09, 0.19, 0.13), wire_mat == 1u);
        let base_col = select(default_col, wire_custom_rgb, wire_custom_on);
        let glint_str = select(0.22, 0.26, wire_mat == 1u) * (0.45 + 0.75 * clamp(local_e, 0.0, 1.0));
        let rgb = clamp(base_col * (0.76 + 0.36 * cyl) + local_light * (top_glint * glint_str) + vec3<f32>(0.05) * cyl, vec3<f32>(0.0), vec3<f32>(1.0));
        let alpha = edge_aa * select(0.92, 0.82, is_drop);
        return vec4<f32>(rgb * alpha, alpha);
    }
}

// ==================== GARLAND BULBS & ADDITIVE GLOW ====================

struct BulbInst {
    @location(0) pos_int: vec4<f32>, // x, y, intensity, style_f
    @location(1) rgb_pad: vec4<f32>, // r, g, b, sway
};

struct BulbQuadOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) local: vec2<f32>,
    @location(1) rgb: vec3<f32>,
    @location(2) intensity: f32,
    @location(3) style_f: f32,
    @location(4) extra: vec2<f32>, // bulb: (tilt_rad, bulb_scale); glow: (glow_ratio, flare_ratio)
};

@vertex
fn vs_bulb(
    @builtin(vertex_index) vid: u32,
    inst: BulbInst,
) -> BulbQuadOut {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, -1.0), vec2<f32>(-1.0, 1.0),
        vec2<f32>(1.0, -1.0), vec2<f32>(1.0, 1.0), vec2<f32>(-1.0, 1.0)
    );
    let c = corners[vid];
    let bulb_scale = clamp(u.u17.x, 0.45, 2.4);
    let local_extent = 10.5;
    let radius = local_extent * bulb_scale;
    let sway_off = eval_garland_sway(inst.pos_int.xy, inst.rgb_pad.w);
    let base_px = inst.pos_int.xy + sway_off;
    let px = base_px + c * radius;
    let ndc = vec2<f32>(
        (px.x / u.u0.x) * 2.0 - 1.0,
        1.0 - (px.y / u.u0.y) * 2.0
    );
    let tilt_on = (u.u9_u.w & 64u) != 0u;
    let tilt = select(0.0, clamp(-sway_off.x * 0.022, -0.45, 0.45), tilt_on);
    let c_boost = eval_garland_cursor_boost(base_px);
    var out: BulbQuadOut;
    out.pos = vec4<f32>(ndc, 0.0, 1.0);
    out.local = c * local_extent;
    out.rgb = inst.rgb_pad.xyz;
    out.intensity = clamp(inst.pos_int.z + c_boost, 0.0, 1.25);
    out.style_f = inst.pos_int.w;
    out.extra = vec2<f32>(tilt, bulb_scale);
    return out;
}

fn resolve_socket_tint(base: vec3<f32>) -> vec3<f32> {
    if (u.u22.w > 0.5) {
        let custom_cap = clamp(u.u22.rgb * 0.86, vec3<f32>(0.05), vec3<f32>(0.94));
        return mix(base, custom_cap, 0.72);
    }
    return base;
}

@fragment
fn fs_bulb(in: BulbQuadOut) -> @location(0) vec4<f32> {
    let inten = clamp(in.intensity, 0.0, 1.15);
    let style = u32(in.style_f + 0.5);
    let vol_3d = (u.u9_u.w & 32u) != 0u;
    let tilt = in.extra.x;
    let aa_px = clamp(0.85 / max(in.extra.y, 0.5), 0.30, 1.35);

    var off = in.local;
    if (abs(tilt) > 0.002 && style != 5u && style != 6u) {
        var pivot_y = -7.2;
        if (style == 1u) {
            pivot_y = -3.6;
        } else if (style == 2u) {
            pivot_y = -6.8;
        } else if (style == 3u) {
            pivot_y = -7.2;
        } else if (style == 4u) {
            pivot_y = -7.5;
        }
        let pivot = vec2<f32>(0.0, pivot_y);
        off = rot2d(off - pivot, tilt) + pivot;
    }

    if (style == 0u) {
        // Vintage teardrop + metallic socket cap
        let sock_d = max(abs(off.x) - 2.35, abs(off.y + 5.2) - 2.25);
        if (sock_d < 0.75 * aa_px) {
            let sa = (1.0 - smoothstep(-0.55 * aa_px, 0.75 * aa_px, sock_d)) * 0.92;
            var s_col = resolve_socket_tint(vec3<f32>(0.12, 0.14, 0.13));
            if (vol_3d) {
                let rib = 0.80 + 0.20 * sin(off.y * 5.2);
                let ms_t = (off.x + 0.75) * 1.15;
                let metal_spec = exp(-(ms_t * ms_t)) * 0.26;
                s_col = clamp(resolve_socket_tint(vec3<f32>(0.15, 0.16, 0.14)) * rib + vec3<f32>(0.95, 0.88, 0.72) * metal_spec, vec3<f32>(0.0), vec3<f32>(1.0));
            }
            return vec4<f32>(s_col * sa, sa);
        }
        let b = vec2<f32>(off.x, off.y - 2.0);
        let rn = vec2<f32>(b.x / 4.3, b.y / 6.5);
        let r_ell = length(rn);
        let d = r_ell - 1.0;
        let aa = 1.0 - smoothstep(-0.16 * aa_px, 0.16 * aa_px, d);
        if (aa <= 0.001) {
            discard;
        }
        let lit = clamp(in.rgb + vec3<f32>(0.26), vec3<f32>(0.0), vec3<f32>(1.0));
        let off_col = in.rgb * 0.42;
        let mix_t = smoothstep(0.20, 0.72, inten);
        var col = mix(off_col, lit, mix_t);
        if (vol_3d) {
            // 3D glass Fresnel rim + curved specular + warm U-filament
            let rim = smoothstep(0.58, 1.0, r_ell);
            col = mix(col, in.rgb * 0.52, rim * 0.45);
            let fil_d = length(vec2<f32>(b.x / 1.5, (b.y + 0.6) / 3.3));
            let fil = exp(-fil_d * fil_d * 2.8);
            col = mix(col, vec3<f32>(1.0, 0.98, 0.90), fil * clamp(0.88 * inten, 0.0, 0.95));
            let spec1 = exp(-dot(vec2<f32>((b.x + 1.65) * 0.95, (b.y + 1.55) * 0.48), vec2<f32>((b.x + 1.65) * 0.95, (b.y + 1.55) * 0.48)));
            let spec2 = exp(-dot(vec2<f32>((b.x - 1.7) * 1.15, (b.y - 2.1) * 0.85), vec2<f32>((b.x - 1.7) * 1.15, (b.y - 2.1) * 0.85))) * 0.30;
            col = clamp(col + vec3<f32>(1.0, 0.99, 0.97) * (spec1 * 0.56 + spec2 * (0.35 + 0.65 * inten)), vec3<f32>(0.0), vec3<f32>(1.0));
        } else if (inten > 0.35) {
            let fil = 1.0 - smoothstep(0.0, 1.0, length(vec2<f32>(b.x / 1.4, (b.y + 0.5) / 3.0)));
            col = mix(col, vec3<f32>(1.0, 0.97, 0.86), fil * 0.85 * inten);
        }
        let alpha = aa * mix(0.64, 1.0, clamp(inten, 0.0, 1.0));
        return vec4<f32>(col * alpha, alpha);
    } else if (style == 2u) {
        // Matte diffuser globe + compact top hanging socket cap
        let cap_d = max(abs(off.x) - 1.75, abs(off.y + 6.0) - 1.25);
        if (cap_d < 0.7 * aa_px) {
            let sa = (1.0 - smoothstep(-0.5 * aa_px, 0.7 * aa_px, cap_d)) * 0.92;
            var s_col = resolve_socket_tint(vec3<f32>(0.13, 0.14, 0.15));
            if (vol_3d) {
                let ms_t = (off.x + 0.55) * 1.4;
                let metal_spec = exp(-(ms_t * ms_t)) * 0.24;
                s_col = clamp(resolve_socket_tint(vec3<f32>(0.16, 0.17, 0.18)) + vec3<f32>(0.90, 0.88, 0.84) * metal_spec, vec3<f32>(0.0), vec3<f32>(1.0));
            }
            return vec4<f32>(s_col * sa, sa);
        }
        let r_g = length(off) / 5.4;
        let d = length(off) - 5.4;
        let aa = 1.0 - smoothstep(-0.75 * aa_px, 0.75 * aa_px, d);
        if (aa <= 0.001) {
            discard;
        }
        var col = vec3<f32>(0.0);
        if (vol_3d) {
            let sphere_core = exp(-r_g * r_g * 2.0);
            let shade = clamp(0.84 - 0.24 * (off.x * 0.14 + off.y * 0.16), 0.58, 1.05);
            let spec = exp(-dot(vec2<f32>((off.x + 1.9) * 0.55, (off.y + 1.9) * 0.55), vec2<f32>((off.x + 1.9) * 0.55, (off.y + 1.9) * 0.55))) * 0.38;
            let lit = clamp((in.rgb * shade + vec3<f32>(0.24) + vec3<f32>(0.28) * sphere_core) + vec3<f32>(spec), vec3<f32>(0.0), vec3<f32>(1.0));
            let off_col = clamp(in.rgb * (0.32 * shade + 0.12 * sphere_core) + vec3<f32>(spec * 0.45), vec3<f32>(0.0), vec3<f32>(1.0));
            col = mix(off_col, lit, clamp(inten, 0.0, 1.0));
        } else {
            let lit = clamp(in.rgb + vec3<f32>(0.28), vec3<f32>(0.0), vec3<f32>(1.0));
            col = mix(in.rgb * 0.42, lit, clamp(inten, 0.0, 1.0));
        }
        let alpha = aa * mix(0.66, 1.0, clamp(inten, 0.0, 1.0));
        return vec4<f32>(col * alpha, alpha);
    } else if (style == 3u) {
        // Faceted 4-point Crystal / Star ornament + tiny hanging top clasp
        let clasp_d = max(abs(off.x) - 1.25, abs(off.y + 6.9) - 0.95);
        if (clasp_d < 0.65 * aa_px) {
            let sa = (1.0 - smoothstep(-0.45 * aa_px, 0.65 * aa_px, clasp_d)) * 0.88;
            let sc = resolve_socket_tint(select(vec3<f32>(0.18, 0.20, 0.24), vec3<f32>(0.32, 0.36, 0.42), vol_3d));
            return vec4<f32>(sc * sa, sa);
        }
        let p = off / 6.6;
        let ax = abs(p.x);
        let ay = abs(p.y);
        let d_star = pow(max(ax, 1e-4), 0.72) + pow(max(ay, 1e-4), 0.72) - 1.0;
        let aa = 1.0 - smoothstep(-0.14 * aa_px, 0.14 * aa_px, d_star);
        if (aa <= 0.001) {
            discard;
        }
        let r_c = length(p);
        let lit = clamp(in.rgb + vec3<f32>(0.30), vec3<f32>(0.0), vec3<f32>(1.0));
        var col = mix(in.rgb * 0.44, lit, clamp(inten, 0.0, 1.0));
        if (vol_3d) {
            // Diamond bevel facets: crisp light/dark alternating quadrants + bright prism center
            let q_sign = select(-1.0, 1.0, (p.x * p.y) >= 0.0);
            let facet = 0.82 + 0.22 * q_sign * select(-1.0, 1.0, ax > ay);
            let core_gl = exp(-r_c * r_c * 4.5);
            let ridge = exp(-min(ax, ay) * 9.0) * 0.24;
            col = clamp(col * facet + vec3<f32>(1.0, 0.99, 0.96) * ((core_gl * 0.62 + ridge) * clamp(inten, 0.25, 1.1)), vec3<f32>(0.0), vec3<f32>(1.0));
        }
        let alpha = aa * mix(0.68, 1.0, clamp(inten, 0.0, 1.0));
        return vec4<f32>(col * alpha, alpha);
    } else if (style == 4u) {
        // Elongated glass Icicle / Candle tube
        let cap_d = max(abs(off.x) - 1.9, abs(off.y + 6.4) - 1.3);
        if (cap_d < 0.7 * aa_px) {
            let sa = (1.0 - smoothstep(-0.5 * aa_px, 0.7 * aa_px, cap_d)) * 0.90;
            let sc = resolve_socket_tint(select(vec3<f32>(0.15, 0.17, 0.20), vec3<f32>(0.24, 0.28, 0.34), vol_3d));
            return vec4<f32>(sc * sa, sa);
        }
        let ty = clamp((off.y + 5.2) / 13.8, 0.0, 1.0);
        let half_w = mix(2.7, 0.35, pow(ty, 1.25));
        let dx_i = abs(off.x) - half_w;
        let dy_i = max(-5.2 - off.y, off.y - 8.6);
        let d_ic = max(dx_i, dy_i);
        let aa = 1.0 - smoothstep(-0.65 * aa_px, 0.65 * aa_px, d_ic);
        if (aa <= 0.001) {
            discard;
        }
        let lit = clamp(in.rgb + vec3<f32>(0.28), vec3<f32>(0.0), vec3<f32>(1.0));
        var col = mix(in.rgb * 0.42, lit, clamp(inten, 0.0, 1.0));
        if (vol_3d) {
            let cl_t = off.x / max(half_w * 0.55, 0.25);
            let core_line = exp(-(cl_t * cl_t)) * (1.0 - ty * 0.38);
            let gs_t = (off.x + half_w * 0.42) / max(half_w * 0.28, 0.2);
            let glass_spec = exp(-(gs_t * gs_t)) * 0.50;
            let rim = smoothstep(0.55, 1.0, abs(off.x) / max(half_w, 0.25));
            col = mix(col, in.rgb * 0.60, rim * 0.38);
            col = clamp(col + vec3<f32>(1.0, 0.99, 0.98) * ((core_line * 0.42 + glass_spec * 0.55) * clamp(inten, 0.25, 1.1)), vec3<f32>(0.0), vec3<f32>(1.0));
        }
        let alpha = aa * mix(0.64, 1.0, clamp(inten, 0.0, 1.0));
        return vec4<f32>(col * alpha, alpha);
    } else if (style == 5u) {
        // SMD-5050 LED chip mounted squarely on LED strip
        let ax = abs(off.x);
        let ay = abs(off.y);
        let pkg_d = max(ax - 2.9, ay - 2.6);
        let pkg_aa = 1.0 - smoothstep(-0.55 * aa_px, 0.55 * aa_px, pkg_d);
        if (pkg_aa <= 0.001) {
            discard;
        }
        let die_d = max(ax - 1.75, ay - 1.65);
        let die_mask = 1.0 - smoothstep(-0.45 * aa_px, 0.45 * aa_px, die_d);
        let lit = clamp(in.rgb + vec3<f32>(0.38), vec3<f32>(0.0), vec3<f32>(1.0));
        let hot = mix(lit, vec3<f32>(1.0, 0.99, 0.96), clamp(inten * 0.65, 0.0, 0.72));
        var col = mix(in.rgb * 0.40, hot, clamp(inten, 0.0, 1.0));
        if (vol_3d) {
            let pad_m = step(2.15, ax) * step(ay, 1.95);
            let housing = mix(vec3<f32>(0.84, 0.87, 0.90), vec3<f32>(0.68, 0.72, 0.78), pad_m);
            let h_lit = clamp(housing * (0.45 + 0.55 * clamp(inten, 0.0, 1.0)) + in.rgb * (0.35 * clamp(inten, 0.0, 1.0)), vec3<f32>(0.0), vec3<f32>(1.0));
            col = mix(h_lit, col, die_mask);
        }
        let alpha = pkg_aa * mix(0.75, 1.0, clamp(inten, 0.0, 1.0));
        return vec4<f32>(col * alpha, alpha);
    } else if (style == 6u) {
        // Soft diffused internal diode node embedded inside NeonTube
        let r_n = length(off) / 4.2;
        if (r_n >= 1.0) {
            discard;
        }
        let soft = exp(-(r_n * 1.55) * (r_n * 1.55)) * smoothstep(1.0, 0.45, r_n);
        let hot = exp(-(r_n * 3.0) * (r_n * 3.0));
        let col = clamp(
            in.rgb * (0.75 + 0.45 * soft) + vec3<f32>(1.0, 0.99, 0.96) * (hot * 0.58 * clamp(inten, 0.0, 1.1)),
            vec3<f32>(0.0),
            vec3<f32>(1.0)
        );
        let alpha = clamp(soft * mix(0.18, 0.78, clamp(inten, 0.0, 1.0)), 0.0, 0.88);
        if (alpha <= 0.002) {
            discard;
        }
        return vec4<f32>(col * alpha, alpha);
    } else {
        // Dewdrop micro LED + subtle micro collar
        let collar_d = max(abs(off.x) - 1.05, abs(off.y + 3.15) - 0.65);
        if (collar_d < 0.6 * aa_px) {
            let sa = (1.0 - smoothstep(-0.45 * aa_px, 0.6 * aa_px, collar_d)) * 0.82;
            let sc = resolve_socket_tint(vec3<f32>(0.24, 0.25, 0.28));
            return vec4<f32>(sc * sa, sa);
        }
        let d = length(off) - 2.8;
        let aa = 1.0 - smoothstep(-0.68 * aa_px, 0.68 * aa_px, d);
        if (aa <= 0.001) {
            discard;
        }
        let lit = clamp(in.rgb + vec3<f32>(0.36), vec3<f32>(0.0), vec3<f32>(1.0));
        var col = mix(in.rgb * 0.45, lit, clamp(inten, 0.0, 1.0));
        if (vol_3d) {
            let spec = exp(-dot(vec2<f32>((off.x + 0.85) * 1.15, (off.y + 0.85) * 1.15), vec2<f32>((off.x + 0.85) * 1.15, (off.y + 0.85) * 1.15))) * 0.65;
            col = clamp(col + vec3<f32>(spec), vec3<f32>(0.0), vec3<f32>(1.0));
        }
        let alpha = aa * mix(0.62, 1.0, clamp(inten, 0.0, 1.0));
        return vec4<f32>(col * alpha, alpha);
    }
}

@vertex
fn vs_glow(
    @builtin(vertex_index) vid: u32,
    inst: BulbInst,
) -> BulbQuadOut {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, -1.0), vec2<f32>(-1.0, 1.0),
        vec2<f32>(1.0, -1.0), vec2<f32>(1.0, 1.0), vec2<f32>(-1.0, 1.0)
    );
    let c = corners[vid];
    let base_rad = 112.0 * max(u.u5.w, 0.2);
    let flare_style = u32(u.u18.w + 0.5);
    let flare_str = max(u.u17.y, 0.0);
    let flare_scale = clamp(u.u17.z, 0.35, 2.5);
    let flare_rad = select(0.0, 148.0 * max(u.u5.w, 0.25) * flare_scale, flare_style != 0u && flare_str > 0.01);
    let radius = max(base_rad, flare_rad);

    let sway_off = eval_garland_sway(inst.pos_int.xy, inst.rgb_pad.w);
    let base_px = inst.pos_int.xy + sway_off;
    let px = base_px + c * radius;
    let ndc = vec2<f32>(
        (px.x / u.u0.x) * 2.0 - 1.0,
        1.0 - (px.y / u.u0.y) * 2.0
    );
    let c_boost = eval_garland_cursor_boost(base_px);
    // Deterministic per-bulb phase seed for organic independent flare shimmer
    let bulb_seed = hash21(inst.pos_int.xy * 0.037 + vec2<f32>(inst.rgb_pad.r * 13.7, inst.rgb_pad.g * 7.3));
    var out: BulbQuadOut;
    out.pos = vec4<f32>(ndc, 0.0, 1.0);
    out.local = c;
    out.rgb = inst.rgb_pad.xyz;
    out.intensity = clamp(inst.pos_int.z + c_boost, 0.0, 1.35);
    out.style_f = bulb_seed;
    out.extra = vec2<f32>(radius / max(base_rad, 1.0), radius / max(flare_rad, 1.0));
    return out;
}

fn eval_flare_ray(p: vec2<f32>, sharp_y: f32, decay_x: f32) -> f32 {
    let ax = abs(p.x);
    let ay = abs(p.y);
    return exp(-ay * sharp_y) * exp(-ax * decay_x);
}

fn eval_flare_chroma(base_tint: vec3<f32>, fl_r: f32, phase: f32, chroma: f32) -> vec3<f32> {
    if (chroma <= 0.01) {
        return base_tint;
    }
    let spec_c = 0.58 + 0.42 * cos(fl_r * 13.5 + phase + vec3<f32>(0.0, 2.094, 4.188));
    let mix_k = clamp(chroma * 0.46, 0.0, 0.86);
    return mix(base_tint, spec_c, mix_k);
}

fn eval_lens_ghosts(fl_p: vec2<f32>, base_rgb: vec3<f32>, chroma: f32, ghosts: f32) -> vec4<f32> {
    if (ghosts <= 0.01) {
        return vec4<f32>(0.0);
    }
    let disp = chroma * 0.014;
    let c1 = vec2<f32>(0.27, 0.21);
    let c2 = vec2<f32>(-0.37, -0.28);
    let c3 = vec2<f32>(0.54, 0.34);

    let d1r = length(fl_p - c1 * (1.0 + disp));
    let d1g = length(fl_p - c1);
    let d1b = length(fl_p - c1 * (1.0 - disp));
    let orb1 = vec3<f32>(
        exp(-d1r * d1r * 145.0),
        exp(-d1g * d1g * 145.0),
        exp(-d1b * d1b * 145.0)
    ) * 0.48;

    let d2 = length(fl_p - c2);
    let ring2_d = (d2 - 0.075) * 34.0;
    let orb2 = (exp(-d2 * d2 * 95.0) * 0.24 + exp(-(ring2_d * ring2_d)) * 0.22)
        * mix(base_rgb, vec3<f32>(0.52, 0.86, 1.0), 0.45);

    let d3 = length(fl_p - c3);
    let orb3 = exp(-d3 * d3 * 220.0) * 0.32 * mix(base_rgb, vec3<f32>(1.0, 0.78, 0.92), 0.48);

    let g_rgb = (orb1 * mix(base_rgb, vec3<f32>(1.0, 0.95, 0.85), 0.45) + orb2 + orb3) * ghosts;
    let g_e = max(g_rgb.r, max(g_rgb.g, g_rgb.b));
    return vec4<f32>(g_rgb, g_e);
}

@fragment
fn fs_glow(in: BulbQuadOut) -> @location(0) vec4<f32> {
    let inten = in.intensity;
    if (inten <= 0.02) {
        discard;
    }
    let r_quad = length(in.local);
    if (r_quad >= 1.0) {
        discard;
    }

    // 1. Soft radial ambient + corona + hot bulb core (independent of lens_flare_scale)
    let r = r_quad * in.extra.x;
    var energy = 0.0;
    var core_e = 0.0;
    if (r < 1.0) {
        let edge_fade = smoothstep(1.0, 0.52, r);
        let ambient = exp(-r * r * 4.2) * edge_fade * 0.52;
        let corona = exp(-r * r * 36.0) * 0.88;
        let core = exp(-r * r * 165.0) * 0.85;
        energy = (ambient + corona) * inten;
        core_e = core * inten * 0.65;
    }

    // 2. Configurable multi-parameter optical lens flares (Star4, Star6, Star8, Anamorphic, HaloRing, CineCombo)
    var flare_rgb = vec3<f32>(0.0);
    var flare_e = 0.0;
    let flare_style = u32(u.u18.w + 0.5);
    let flare_str = max(u.u17.y, 0.0);
    let flare_thresh = clamp(u.u25.x, 0.0, 0.85);
    let flare_gate = smoothstep(flare_thresh * 0.82, min(flare_thresh + 0.30, 1.15), inten);
    if (flare_style != 0u && flare_str > 0.01 && flare_gate > 0.004) {
        let flare_sharp = clamp(u.u24.x, 0.15, 1.50);
        let flare_chroma = clamp(u.u24.y, 0.0, 1.50);
        let flare_ghosts = clamp(u.u24.z, 0.0, 1.50);
        let flare_shimmer = clamp(u.u24.w, 0.0, 1.0);
        let bulb_seed = in.style_f;

        // Sharpness controls ray needle width & reach smoothly from dreamy soft streaks to razor spikes
        let sharp_t = clamp((flare_sharp - 0.15) / 1.35, 0.0, 1.0);
        let sharp_k = mix(0.42, 2.05, sharp_t);
        let decay_k = mix(1.22, 0.82, sharp_t);

        let shim_t = u.u0.z;
        let shim_wave = 0.58 * sin(shim_t * 4.4 + bulb_seed * 41.3)
            + 0.42 * cos(shim_t * 7.9 - bulb_seed * 27.1);
        let shimmer_mul = clamp(1.0 + flare_shimmer * shim_wave * 0.36, 0.45, 1.48);
        let rot_wobble = flare_shimmer * 0.055 * sin(shim_t * 1.85 + bulb_seed * 19.7);

        let fl_p = rot2d(in.local * in.extra.y, u.u17.w + rot_wobble);
        let fl_r = length(fl_p);
        if (fl_r < 1.0) {
            let fl_win = smoothstep(1.0, 0.56, fl_r);
            let fl_tint = mix(in.rgb, vec3<f32>(1.0, 0.98, 0.95), 0.34);
            let amp = fl_win * flare_str * flare_gate * inten * shimmer_mul;
            let core_white = exp(-fl_r * 6.5) * 0.56;

            if (flare_style == 1u) {
                // Star4: crisp 4-point diffraction cross + subtle diagonal secondary + chroma/ghosts
                let main_r = eval_flare_ray(fl_p, 52.0 * sharp_k, 2.75 * decay_k)
                    + eval_flare_ray(fl_p.yx, 52.0 * sharp_k, 2.75 * decay_k);
                let dp = rot2d(fl_p, 0.785398);
                let diag_r = (eval_flare_ray(dp, 64.0 * sharp_k, 5.1 * decay_k)
                    + eval_flare_ray(dp.yx, 64.0 * sharp_k, 5.1 * decay_k)) * 0.26;
                let s = (main_r + diag_r) * amp * 0.74;
                let c_tint = eval_flare_chroma(fl_tint, fl_r, bulb_seed * 6.28, flare_chroma);
                flare_rgb = mix(c_tint, vec3<f32>(1.0), core_white) * s;
                flare_e = s;
            } else if (flare_style == 2u) {
                // Star6: 6-blade hexagonal aperture star with spectral dispersion
                let p0 = fl_p;
                let p1 = rot2d(fl_p, 1.0471975);
                let p2 = rot2d(fl_p, 2.0943951);
                let r0 = eval_flare_ray(p0, 56.0 * sharp_k, 2.95 * decay_k);
                let r1 = eval_flare_ray(p1, 56.0 * sharp_k, 2.95 * decay_k);
                let r2 = eval_flare_ray(p2, 56.0 * sharp_k, 2.95 * decay_k);
                let star6 = (r0 + r1 + r2) * amp * 0.68;
                let c_tint = eval_flare_chroma(fl_tint, fl_r, bulb_seed * 4.5, max(flare_chroma, 0.35));
                flare_rgb = mix(c_tint, vec3<f32>(1.0), core_white * 0.85) * star6;
                flare_e = star6;
            } else if (flare_style == 3u) {
                // Anamorphic: wide horizontal cinema lens streak + soft wash + RGB chromatic edge split
                let ax = abs(fl_p.x);
                let ay = abs(fl_p.y);
                let sharp_streak = exp(-ay * (44.0 * sharp_k)) * exp(-ax * (1.42 * decay_k));
                let soft_wash = exp(-ay * (13.5 * mix(0.65, 1.35, sharp_t))) * exp(-ax * (2.05 * decay_k)) * 0.40;
                let vert_tick = exp(-ax * (62.0 * sharp_k)) * exp(-ay * (8.5 * decay_k)) * 0.30;
                let anam_tint = mix(in.rgb, vec3<f32>(0.48, 0.80, 1.0), 0.32);
                let s = (sharp_streak + soft_wash + vert_tick) * amp * 0.80;
                var a_col = mix(anam_tint, vec3<f32>(1.0, 0.99, 0.97), sharp_streak * 0.56);
                if (flare_chroma > 0.02) {
                    let edge_c = eval_flare_chroma(a_col, ax * 1.15, 0.8, flare_chroma * 0.90);
                    a_col = mix(a_col, edge_c, smoothstep(0.12, 0.72, ax));
                }
                flare_rgb = a_col * s;
                flare_e = s;
            } else if (flare_style == 4u) {
                // HaloRing: chromatic optical iris ring + inner cross + extra lens coating reflections
                let ch_sep = 0.016 + flare_chroma * 0.032;
                let ring_w = mix(13.0, 26.0, sharp_t);
                let dr = (fl_r - (0.42 + ch_sep)) * ring_w;
                let dg = (fl_r - 0.42) * ring_w;
                let db = (fl_r - (0.42 - ch_sep)) * ring_w;
                let ring_r = exp(-(dr * dr));
                let ring_g = exp(-(dg * dg));
                let ring_b = exp(-(db * db));
                let ring_rgb = vec3<f32>(ring_r, ring_g, ring_b) * mix(in.rgb, vec3<f32>(1.0), 0.42) * 0.48;
                let outer_d = (fl_r - 0.68) * (ring_w * 0.85);
                let outer_ring = exp(-(outer_d * outer_d)) * 0.16 * eval_flare_chroma(fl_tint, fl_r, 1.5, max(flare_chroma, 0.4));
                let inner_x = (eval_flare_ray(fl_p, 56.0 * sharp_k, 4.8 * decay_k)
                    + eval_flare_ray(fl_p.yx, 56.0 * sharp_k, 4.8 * decay_k)) * 0.44;
                flare_rgb = (ring_rgb + outer_ring + fl_tint * inner_x) * amp;
                flare_e = (max(ring_r, max(ring_g, ring_b)) * 0.46 + inner_x) * amp;
            } else if (flare_style == 5u) {
                // Star8: crystalline 8-point snowflake diffraction star (4 long + 4 medium diagonal + diamond core)
                let p45 = rot2d(fl_p, 0.785398);
                let primary4 = eval_flare_ray(fl_p, 62.0 * sharp_k, 2.75 * decay_k)
                    + eval_flare_ray(fl_p.yx, 62.0 * sharp_k, 2.75 * decay_k);
                let secondary4 = (eval_flare_ray(p45, 66.0 * sharp_k, 3.65 * decay_k)
                    + eval_flare_ray(p45.yx, 66.0 * sharp_k, 3.65 * decay_k)) * 0.68;
                let inner_corona = exp(-fl_r * fl_r * 38.0) * 0.22;
                let s = (primary4 + secondary4 + inner_corona) * amp * 0.46;
                let c_tint = eval_flare_chroma(fl_tint, fl_r, bulb_seed * 5.0 + 0.6, flare_chroma);
                flare_rgb = mix(c_tint, vec3<f32>(1.0, 0.99, 0.98), core_white) * s;
                flare_e = s;
            } else if (flare_style == 6u) {
                // CineCombo: horizontal anamorphic streak + 6-point aperture star + delicate chromatic ring
                let ax = abs(fl_p.x);
                let ay = abs(fl_p.y);
                let streak = exp(-ay * (54.0 * sharp_k)) * exp(-ax * (1.70 * decay_k)) * 0.78
                    + exp(-ay * 16.0) * exp(-ax * 2.55) * 0.20;
                let p1 = rot2d(fl_p, 1.0471975);
                let p2 = rot2d(fl_p, 2.0943951);
                let star = (eval_flare_ray(p1, 64.0 * sharp_k, 3.45 * decay_k)
                    + eval_flare_ray(p2, 64.0 * sharp_k, 3.45 * decay_k)
                    + eval_flare_ray(fl_p.yx, 68.0 * sharp_k, 5.6 * decay_k) * 0.48) * 0.56;
                let ch_sep = 0.015 + flare_chroma * 0.028;
                let ring_w = mix(15.0, 24.0, sharp_t);
                let cr = (fl_r - (0.46 + ch_sep)) * ring_w;
                let cg = (fl_r - 0.46) * ring_w;
                let cb = (fl_r - (0.46 - ch_sep)) * ring_w;
                let ring_r = exp(-(cr * cr));
                let ring_g = exp(-(cg * cg));
                let ring_b = exp(-(cb * cb));
                let ring_rgb = vec3<f32>(ring_r, ring_g, ring_b) * 0.26;
                let anam_tint = mix(in.rgb, vec3<f32>(0.54, 0.82, 1.0), 0.26);
                let star_tint = eval_flare_chroma(fl_tint, fl_r, bulb_seed * 6.0, flare_chroma);
                flare_rgb = (anam_tint * streak + mix(star_tint, vec3<f32>(1.0), core_white) * star + ring_rgb * fl_tint) * amp * 0.46;
                flare_e = (streak + star + max(ring_r, max(ring_g, ring_b)) * 0.26) * amp * 0.46;
            }

            // Secondary optical lens ghost reflections (shared across all flare styles!)
            let g_boost = select(flare_ghosts, max(flare_ghosts, 0.45), flare_style == 4u || flare_style == 6u);
            if (g_boost > 0.01) {
                let ghosts_v = eval_lens_ghosts(fl_p, in.rgb, flare_chroma, g_boost);
                flare_rgb += ghosts_v.rgb * amp * 0.75;
                flare_e += ghosts_v.w * amp * 0.65;
            }
        }
    }

    let col = in.rgb * energy + vec3<f32>(1.0, 0.98, 0.92) * core_e + flare_rgb;
    let a = max(energy + core_e + flare_e, 0.0);
    if (a <= 0.0005) {
        discard;
    }
    return vec4<f32>(col, a);
}

// ==================== SNOW & BOKEH INSTANCED SHADER ====================

struct SnowInst {
    @location(0) pos_vel: vec4<f32>,   // x, y, vx, vy
    @location(1) geom: vec4<f32>,      // base_size, z, angle, alpha_var
    @location(2) tint: vec4<f32>,      // r, g, b, reserved
    @location(3) flake_meta: vec4<u32>,// shape_id, layer, light_cached (1=from compute), 0
    @location(4) light_col: vec4<f32>,
    @location(5) light_dir: vec4<f32>,
};

struct SnowOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) local_px: vec2<f32>,
    @location(1) vel: vec2<f32>,
    @location(2) geom: vec4<f32>,      // vis_size, z, angle, alpha_var
    @location(3) tint: vec4<f32>,
    @location(4) @interpolate(flat) flake_meta: vec4<u32>,
    @location(5) light_col: vec4<f32>, // rgb = local scattered light, a = light energy
    @location(6) light_dir: vec4<f32>, // xy = dir toward light, z = directional strength, w = half_w discard bound
    @location(7) fx: vec4<f32>,        // tilt, roll_ang, seed01, glint_flash
};

@group(1) @binding(0) var snow_glow_tex: texture_2d<f32>;
@group(1) @binding(1) var snow_glow_samp: sampler;

struct SnowOptics {
    coc_px: f32,
    eff_r: f32,
    bokeh_t: f32,
    dof_energy: f32,
    layer_alpha: f32,
};

fn eval_snow_optics(core_r: f32, z: f32, shape_id: u32, db: f32, focus_plane: u32) -> SnowOptics {
    // Continuous depth-driven optics matching classic layer midpoints (0.41, 0.71, 1.01, 1.43)
    // so snowflakes glide smoothly through DoF focus and bokeh along Z-corridors.
    let layer_depth = clamp((z - 0.38) * 1.24, -0.25, 1.75);
    let far_a = mix(0.32, 0.94, smoothstep(0.20, 0.98, z));
    let base_alpha = mix(far_a, 0.72, smoothstep(1.14, 1.56, z));

    var focus_depth = 0.78;
    if (focus_plane == 0u) {
        focus_depth = 1.14;
    } else if (focus_plane == 2u) {
        focus_depth = 0.06;
    }

    let is_bokeh_mode = shape_id == 1u;
    let coc_dist = abs(layer_depth - focus_depth);
    let near_w = smoothstep(1.06, 1.34, z);
    let fg_boost = mix(1.45, 2.35, select(near_w, 0.0, focus_plane == 0u));
    let mode_boost = select(1.0, 1.28, is_bokeh_mode);
    let raw_coc = db * coc_dist * fg_boost * mode_boost;
    var coc_px = min(raw_coc, core_r * 2.6 + 14.5);
    if (is_bokeh_mode && coc_dist > 0.12) {
        coc_px = max(coc_px, core_r * 0.48);
    }

    let eff_r = core_r + coc_px * 0.72;
    let area_ratio = core_r / max(eff_r, 0.5);
    let dof_energy = clamp(pow(max(area_ratio, 0.05), 1.32), 0.18, 1.0);

    var bokeh_t = smoothstep(0.85, 3.4, coc_px);
    if (is_bokeh_mode) {
        bokeh_t = select(max(bokeh_t, 0.88), max(bokeh_t, 0.35), coc_dist < 0.12);
    }

    var out: SnowOptics;
    out.coc_px = coc_px;
    out.eff_r = eff_r;
    out.bokeh_t = bokeh_t;
    out.dof_energy = dof_energy;
    out.layer_alpha = base_alpha;
    return out;
}

fn eval_snow_blur_px(size: f32, z: f32, speed: f32) -> f32 {
    let mb_style = u32(u.u20.z + 0.5);
    let mb = max(u.u3.z, 0.0);
    if (mb_style == 1u) {
        return min(size * 9.0 + 18.0, speed * 0.044 * mb * (0.60 + 0.50 * min(1.4, z)));
    }
    return min(size * 5.0 + 6.0, speed * 0.024 * mb * (0.55 + 0.45 * min(1.4, z)));
}

fn bokeh_aperture_rn(q: vec2<f32>, bokeh_shape: u32) -> f32 {
    let r = length(q);
    if (bokeh_shape == 0u || r < 1e-5) {
        return r;
    }
    let sides = select(8.0, 6.0, bokeh_shape == 1u);
    let a = atan2(q.y, q.x) + 0.261799; // 15 deg cinema iris blade orientation
    let sector = 6.2831853 / sides;
    let local_a = abs(((a + 3.14159265) % sector) - sector * 0.5);
    let poly = r * cos(local_a) / cos(sector * 0.5);
    return mix(poly, r, 0.18);
}

fn eval_bokeh_disc(
    rel_p: vec2<f32>,
    eff_r: f32,
    edge_soft: f32,
    bokeh_shape: u32,
    ring_str: f32,
    cats_eye_on: bool,
    screen_ndc: vec2<f32>,
) -> vec3<f32> {
    // Returns (mask, rim_factor, effective_rn)
    let q = rel_p / max(eff_r, 0.8);
    var rn = bokeh_aperture_rn(q, bokeh_shape);
    if (cats_eye_on) {
        let scr_r = length(screen_ndc);
        if (scr_r > 0.36) {
            let rad_dir = screen_ndc / scr_r;
            let shift = min((scr_r - 0.36) * 0.48, 0.46);
            let clip_r = length(q + rad_dir * shift) / 1.06;
            rn = max(rn, clip_r);
        }
    }
    let aa_w = max(edge_soft * 0.34, 0.065);
    let outer = 1.0 - smoothstep(0.92 - aa_w, 1.02 + aa_w, rn);
    let creamy = exp(-(rn * rn) * 1.95) * (1.0 - smoothstep(0.68, 1.12, rn));
    let rim = smoothstep(0.62, 0.90, rn) * (1.0 - smoothstep(0.91, 1.02 + aa_w, rn));
    let onion = 1.0 + 0.045 * sin(rn * 22.0) * (1.0 - smoothstep(0.0, 0.92, rn) * 0.35);
    let soap = (mix(0.56, 0.70, smoothstep(0.0, 0.72, rn)) * onion + rim * 0.46) * outer;
    let mask = mix(creamy, soap, clamp(ring_str, 0.0, 1.0));
    return vec3<f32>(clamp(mask, 0.0, 1.0), rim * outer, rn);
}

fn eval_natural_flake(
    rel_p: vec2<f32>,
    r: f32,
    angle: f32,
    tilt: f32,
    seed01: f32,
    edge_soft: f32,
    vol_3d: bool,
) -> vec4<f32> {
    // Returns (mask, shape_rn, puff_nx, puff_ny) in screen-space normal coords
    let ca_n = cos(angle);
    let sa_n = sin(angle);
    let lp_r = vec2<f32>(
        ca_n * rel_p.x + sa_n * rel_p.y,
        (-sa_n * rel_p.x + ca_n * rel_p.y) / max(tilt, 0.74),
    );
    let q = lp_r / max(r, 0.8);
    let q_len = length(q);

    if (!vol_3d) {
        let lp_safe = select(q, vec2<f32>(1e-4, 0.0), q_len < 1e-4);
        let ang_n = atan2(lp_safe.y, lp_safe.x);
        let lobes = 5.0 + floor(seed01 * 2.0);
        let lump = 0.88 + 0.11 * cos(ang_n * lobes + seed01 * 19.3) + 0.05 * sin(ang_n * (lobes - 2.0) - seed01 * 7.1);
        let shape_rn = q_len / lump;
        let body = 1.0 - smoothstep(0.08, 0.98 + edge_soft * 0.45, shape_rn);
        let center_core = exp(-(shape_rn * shape_rn) * 3.8) * 0.42;
        let mask = clamp(body * 0.84 + center_core, 0.0, 1.0);
        let n_sc = select(vec2<f32>(0.0), rel_p / max(length(rel_p), 0.001), length(rel_p) > 0.15);
        return vec4<f32>(mask, shape_rn, n_sc.x, n_sc.y);
    }

    // Multi-grain cottony 3D snow clump (4 soft Gaussian sub-puffs + analytic normal gradient)
    let a1 = seed01 * 6.2831853;
    let a2 = a1 + 2.18 + seed01 * 0.35;
    let a3 = a1 + 4.32 - seed01 * 0.28;
    let o1 = vec2<f32>(cos(a1), sin(a1)) * (0.34 + 0.08 * seed01);
    let o2 = vec2<f32>(cos(a2), sin(a2)) * (0.36 - 0.06 * seed01);
    let o3 = vec2<f32>(cos(a3), sin(a3)) * (0.30 + 0.10 * fract(seed01 * 7.3));

    let v0 = q;
    let v1 = q - o1;
    let v2 = q - o2;
    let v3 = q - o3;

    let k0 = 2.55;
    let k1 = 5.40;
    let k2 = 6.80;
    let k3 = 9.00;

    let p0 = exp(-dot(v0, v0) * k0);
    let p1 = exp(-dot(v1, v1) * k1) * 0.78;
    let p2 = exp(-dot(v2, v2) * k2) * 0.72;
    let p3 = exp(-dot(v3, v3) * k3) * 0.58;

    let lp_safe = select(q, vec2<f32>(1e-4, 0.0), q_len < 1e-4);
    let ang_n = atan2(lp_safe.y, lp_safe.x);
    let micro_fuzz = 1.0 + 0.085 * cos(ang_n * 5.0 + seed01 * 23.1) + 0.055 * sin(ang_n * 8.0 - seed01 * 11.7);
    let density = (p0 + p1 + p2 + p3) * micro_fuzz;

    // Analytic outward puff normal in rotated local coords, then rotated back to screen coords
    let grad_l = v0 * (p0 * k0) + v1 * (p1 * k1) + v2 * (p2 * k2) + v3 * (p3 * k3);
    let gl_len = length(grad_l);
    let n_l = select(vec2<f32>(0.0), grad_l / gl_len, gl_len > 1e-4);
    let n_screen = vec2<f32>(ca_n * n_l.x - sa_n * n_l.y, sa_n * n_l.x + ca_n * n_l.y);

    // Monotonic silhouette-conforming normalized distance: ~0 at core, ~1 at lobe edge, grows linearly outside
    let shape_rn = q_len / (0.66 + 0.52 * min(density, 1.40));
    let lo_cut = max(0.12, 0.28 - edge_soft * 0.08);
    let hi_cut = 0.94 + edge_soft * 0.22;
    let body = smoothstep(lo_cut, hi_cut, density);
    let center_core = smoothstep(0.68, 1.55, density) * 0.26;
    let mask = clamp(body * 0.86 + center_core, 0.0, 1.0);
    return vec4<f32>(mask, shape_rn, n_screen.x, n_screen.y);
}

@vertex
fn vs_snow(
    @builtin(vertex_index) vid: u32,
    inst: SnowInst,
) -> SnowOut {
    if (inst.geom.x <= 0.05) {
        var dead: SnowOut;
        dead.pos = vec4<f32>(2.0, 2.0, 0.0, 1.0);
        return dead;
    }
    var corners = array<vec2<f32>, 4>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(1.0, -1.0),
        vec2<f32>(-1.0, 1.0),
        vec2<f32>(1.0, 1.0)
    );
    let c = corners[vid & 3u];
    let size = inst.geom.x * u.u3.x;
    let z = inst.geom.y;
    let db = max(0.0, u.u3.y);
    let speed = length(inst.pos_vel.zw);
    let blur_px = eval_snow_blur_px(size, z, speed);

    var dir = vec2<f32>(0.0, 1.0);
    if (speed > 0.5) {
        dir = inst.pos_vel.zw / speed;
    }
    let perp_dir = vec2<f32>(-dir.y, dir.x);

    var gc = inst.light_col;
    var ldir = inst.light_dir.xy;
    var dir_str = inst.light_dir.z;

    if (inst.flake_meta.z == 0u) {
        let res = max(u.u0.xy, vec2<f32>(1.0));
        let c_uv = clamp(inst.pos_vel.xy / res, vec2<f32>(0.0), vec2<f32>(1.0));
        let step_px = clamp(max(18.0, size * 2.2), 14.0, 48.0);
        let duv = vec2<f32>(step_px / res.x, step_px / res.y);
        gc = textureSampleLevel(snow_glow_tex, snow_glow_samp, c_uv, 0.0);
        let gr = textureSampleLevel(snow_glow_tex, snow_glow_samp, clamp(c_uv + vec2<f32>(duv.x, 0.0), vec2<f32>(0.0), vec2<f32>(1.0)), 0.0);
        let gl = textureSampleLevel(snow_glow_tex, snow_glow_samp, clamp(c_uv - vec2<f32>(duv.x, 0.0), vec2<f32>(0.0), vec2<f32>(1.0)), 0.0);
        let gd = textureSampleLevel(snow_glow_tex, snow_glow_samp, clamp(c_uv + vec2<f32>(0.0, duv.y), vec2<f32>(0.0), vec2<f32>(1.0)), 0.0);
        let gu = textureSampleLevel(snow_glow_tex, snow_glow_samp, clamp(c_uv - vec2<f32>(0.0, duv.y), vec2<f32>(0.0), vec2<f32>(1.0)), 0.0);
        let grad = vec2<f32>(gr.a - gl.a, gd.a - gu.a);
        let grad_len = length(grad);
        ldir = select(vec2<f32>(0.0, -1.0), grad / max(grad_len, 0.0001), grad_len > 0.004);
        dir_str = clamp((grad_len / max(gc.a + 0.08, 0.10)) * 1.45, 0.0, 1.0);
    }

    let raw_tilt = inst.light_dir.w;
    let tilt = select(clamp(raw_tilt, 0.36, 1.0), 1.0, raw_tilt <= 0.01);
    let seed_bits = (inst.flake_meta.w >> 8u) ^ inst.flake_meta.w;
    let seed01 = f32(seed_bits & 0xFFFFu) / 65536.0;
    let roll_ang = u.u0.z * 2.1 + inst.geom.z * 1.4 + seed01 * 6.2831853;
    let glint_wave = max(sin(u.u0.z * (4.2 + seed01 * 5.8) + inst.geom.z * 2.0 + seed01 * 43.0), 0.0);
    let gw2 = glint_wave * glint_wave;
    let gw4 = gw2 * gw2;
    let gw8 = gw4 * gw4;
    let base_flash = gw8 * gw8 * gw2;
    let audio_sp = clamp(u.u21.w, 0.0, 1.5);
    let hihat_flash = gw8 * audio_sp * 0.85;
    let glint_flash = clamp(base_flash * (1.0 + audio_sp * 0.65) + hihat_flash, 0.0, 1.35);

    // Tight oriented bounding box (OBB) aligned with motion vector + true optical CoC expansion
    let core_r = max(size, 1.0) * 0.62;
    let shape_id = inst.flake_meta.x;
    let focus_plane = u32(u.u20.y + 0.5);
    let opt = eval_snow_optics(core_r, z, shape_id, db, focus_plane);

    let edge_pad = max(1.4, opt.coc_px * 0.34) + 1.6;
    let body_r_bound = opt.eff_r * 1.22 + edge_pad;
    let has_fuzz = (gc.a * max(u.u5.z, 0.0) > 0.003) || (inst.tint.w > 0.5);
    let fuzz_r_bound = max(opt.eff_r * 1.46, 2.0) * 1.68;
    let twinkle_bound = select(
        0.0,
        max(core_r * 2.25, 4.4),
        (u.u21.x > 0.02) && (glint_flash > 0.06) && (opt.bokeh_t < 0.45)
    );
    let half_w = max(select(body_r_bound, max(body_r_bound, fuzz_r_bound), has_fuzz), twinkle_bound);
    let half_l = half_w + blur_px * 0.56;

    let offset = perp_dir * (c.x * half_w) + dir * (c.y * half_l);
    let px = inst.pos_vel.xy + offset;
    let ndc = vec2<f32>(
        (px.x / u.u0.x) * 2.0 - 1.0,
        1.0 - (px.y / u.u0.y) * 2.0
    );

    var out: SnowOut;
    out.pos = vec4<f32>(ndc, 0.0, 1.0);
    out.local_px = offset;
    out.vel = inst.pos_vel.zw;
    out.geom = vec4<f32>(size, z, inst.geom.z, inst.geom.w);
    out.tint = inst.tint;
    out.flake_meta = inst.flake_meta;
    out.light_col = gc;
    out.light_dir = vec4<f32>(ldir, dir_str, half_w);
    out.fx = vec4<f32>(tilt, roll_ang, seed01, glint_flash);
    return out;
}

fn eval_crystal_mask(
    p_in: vec2<f32>,
    r: f32,
    shape_id: u32,
    angle: f32,
    feather: f32,
    seed01: f32,
    tilt: f32,
) -> f32 {
    let ca = cos(angle);
    let sa = sin(angle);
    let p0 = vec2<f32>(ca * p_in.x + sa * p_in.y, -sa * p_in.x + ca * p_in.y);
    let p = vec2<f32>(p0.x, p0.y / max(tilt, 0.38));
    let f_eff = feather / sqrt(max(tilt, 0.42));

    if (shape_id == 3u) {
        // Faceted ice diamond crystal with crisp inner bevel
        let elong = 0.62 + 0.18 * seed01;
        let d_out = (abs(p.x) / (r * elong) + abs(p.y) / r - 1.0) * r * 0.58;
        let d_in = (abs(p.x) / (r * elong * 0.56) + abs(p.y) / (r * 0.56) - 1.0) * r * 0.42;
        let outer = 1.0 - smoothstep(-f_eff, f_eff, d_out);
        let bezel = 1.0 - smoothstep(-f_eff * 1.1, f_eff * 1.1, d_in);
        return clamp(outer * (0.76 + 0.24 * bezel), 0.0, 1.0);
    } else if (shape_id == 4u) {
        // Seeded 5-, 6-, or 8-pointed frost star
        let dist = length(p);
        let safe_p = select(p, vec2<f32>(1e-4, 0.0), dist < 1e-4);
        let a = atan2(safe_p.y, safe_p.x) + 1.5707963;
        let rays = select(select(8.0, 6.0, seed01 < 0.72), 5.0, seed01 < 0.35);
        let sector = abs(cos(a * (rays * 0.5)));
        let alt = select(1.0, 0.88 + 0.12 * cos(a * 4.0), rays > 7.5);
        let star_r = r * alt * (0.30 + 0.70 * pow(max(sector, 1e-4), 2.75));
        let core_facet = 1.0 - smoothstep(r * 0.14, r * 0.44, dist);
        let edge_m = 1.0 - smoothstep(-f_eff, f_eff, dist - star_r);
        return clamp(edge_m * (0.88 + 0.12 * core_facet), 0.0, 1.0);
    } else {
        // 3 distinct 6-fold branched winter crystal structures by per-flake seed
        let dist = length(p);
        let safe_p = select(p, vec2<f32>(1e-4, 0.0), dist < 1e-4);
        let ang = atan2(safe_p.y, safe_p.x);
        let step_a = 1.04719755; // PI / 3
        let fold = abs(((ang + 3.14159265) % step_a) - step_a * 0.5);
        let q = vec2<f32>(cos(fold) * dist, sin(fold) * dist);
        let variant = u32(floor(seed01 * 3.0)) % 3u;

        let stroke = max(0.68, r * (0.095 + 0.025 * seed01));
        let d_stem = length(vec2<f32>(max(q.x - r, 0.0), q.y)) - stroke;
        let bdir = vec2<f32>(0.82, 0.57);
        var d = d_stem;

        if (variant == 0u) {
            // Double-tiered stellar dendrite
            let bp1 = q - vec2<f32>(r * 0.36, 0.0);
            let p1 = clamp(dot(bp1, bdir), 0.0, r * 0.28);
            let d_b1 = length(bp1 - bdir * p1) - stroke * 0.80;

            let bp2 = q - vec2<f32>(r * 0.64, 0.0);
            let p2 = clamp(dot(bp2, bdir), 0.0, r * 0.28);
            let d_b2 = length(bp2 - bdir * p2) - stroke * 0.72;
            d = min(d_stem, min(d_b1, d_b2));
        } else if (variant == 1u) {
            // Sectored hexagonal plate with delicate tips
            let d_hex = max(q.x * 0.8660254 + q.y * 0.5, q.y) - r * 0.42;
            let d_rim = max(d_hex, -d_hex - stroke * 1.45);
            let bp = q - vec2<f32>(r * 0.42, 0.0);
            let proj = clamp(dot(bp, bdir), 0.0, r * 0.34);
            let d_branch = length(bp - bdir * proj) - stroke * 0.82;
            d = min(d_stem, min(d_rim, d_branch));
        } else {
            // Fernlike primary branch + forked tip
            let bp1 = q - vec2<f32>(r * 0.48, 0.0);
            let p1 = clamp(dot(bp1, bdir), 0.0, r * 0.40);
            let d_b1 = length(bp1 - bdir * p1) - stroke * 0.85;

            let bp2 = q - vec2<f32>(r * 0.78, 0.0);
            let p2 = clamp(dot(bp2, bdir), 0.0, r * 0.18);
            let d_b2 = length(bp2 - bdir * p2) - stroke * 0.72;
            d = min(d_stem, min(d_b1, d_b2));
        }
        return 1.0 - smoothstep(-f_eff, f_eff, d);
    }
}

@fragment
fn fs_snow(in: SnowOut) -> @location(0) vec4<f32> {
    let size = max(in.geom.x, 1.0);
    let z = in.geom.y;
    let angle = in.geom.z;
    let alpha_var = in.geom.w;
    let shape_id = in.flake_meta.x;
    let db = max(0.0, u.u3.y);
    let tilt = max(in.fx.x, 0.36);
    let seed01 = in.fx.z;
    let glint_flash = in.fx.w;
    let mix_seed = f32((in.flake_meta.w >> 16u) & 0xFFFFu) / 65536.0;

    // Core visual radius matches calibrated 0.55..0.65 * size scale
    let core_r = size * 0.62;

    // Precompute local light intensity, hue, and unlit darkness attenuation
    let l_rgb = max(in.light_col.rgb, vec3<f32>(0.0));
    let l_e = max(in.light_col.a, 0.0);
    let l_norm = 1.0 - exp(-l_e * 1.55);
    let l_tint = select(vec3<f32>(1.0, 0.96, 0.88), l_rgb / max(l_e, 0.001), l_e > 0.002);
    let react = max(u.u5.z, 0.0);

    let shadow_on = (u.u9_u.w & 8u) != 0u;
    let darkness = clamp(1.0 - l_norm * 1.18, 0.0, 1.0);
    let darken_k = select(0.0, clamp(u.u11.z, 0.0, 0.95), shadow_on);
    let fade_k = select(0.0, clamp(u.u11.w, 0.0, 1.0), shadow_on);
    let shadow_alpha_mul = clamp(1.0 - fade_k * darkness, 0.0, 1.0);

    // Optical DoF & bokeh parameters
    let bokeh_shape = u32(u.u20.x + 0.5);
    let focus_plane = u32(u.u20.y + 0.5);
    let mb_style = u32(u.u20.z + 0.5);
    let ring_str = clamp(u.u19.z, 0.0, 1.0);
    let chroma_k = clamp(u.u19.w, 0.0, 1.0);
    let ice_core_k = clamp(u.u20.w, 0.0, 1.0);
    let twinkle_k = clamp(u.u21.x, 0.0, 1.0);

    let cats_eye_on = (u.u9_u.w & 2048u) != 0u;
    let vol_3d = (u.u9_u.w & 4096u) != 0u;
    let natural_mix_on = (u.u9_u.w & 8192u) != 0u;
    let air_persp_on = (u.u9_u.w & 16384u) != 0u;

    let is_bokeh_mode = shape_id == 1u;
    let opt = eval_snow_optics(core_r, z, shape_id, db, focus_plane);
    let layer_alpha = opt.layer_alpha;
    let bokeh_t = opt.bokeh_t;

    // Motion blur velocity frame & closest projection onto motion segment
    let speed = length(in.vel);
    let blur_px = eval_snow_blur_px(size, z, speed);
    var dir = vec2<f32>(0.0, 1.0);
    if (speed > 0.5) {
        dir = in.vel / speed;
    }
    let perp_dir = vec2<f32>(-dir.y, dir.x);
    let along = dot(in.local_px, dir);
    let perp = dot(in.local_px, perp_dir);
    let half_blur = blur_px * 0.5;
    let seg_clamped = clamp(along, -half_blur, half_blur);
    let rel_p = in.local_px - dir * seg_clamped;
    let d_cap = length(rel_p);
    if (d_cap > in.light_dir.w) {
        discard;
    }

    // Smooth camera-shutter envelope along elongated motion streaks (never slices across slow/large bokeh discs)
    var shutter_env = 1.0;
    var rel_p_shaped = rel_p;
    let half_span = half_blur + opt.eff_r * 0.88;
    let blur_w = smoothstep(opt.eff_r * 0.35, opt.eff_r * 1.45, blur_px);
    if (blur_w > 0.005 && speed > 1.0) {
        let t_along = clamp(along / max(half_span, 1.0), -1.0, 1.0);
        if (mb_style == 1u) {
            // Blizzard / cinema streaks: sleek wind-whipped dash with subtle trailing taper
            let head_roll = max(t_along, 0.0);
            let comet = smoothstep(-1.10, 0.45, t_along) * (1.0 - 0.24 * head_roll * head_roll);
            shutter_env = mix(1.0, 0.26 + 0.74 * comet, blur_w);
            rel_p_shaped = rel_p + perp_dir * (perp * 0.22 * blur_w);
        } else {
            // Natural photographic shutter: soft feathered head and tail
            let bell = max(1.0 - t_along * t_along, 0.0);
            shutter_env = mix(1.0, 0.44 + 0.56 * bell, blur_w);
        }
    }

    // Natural Living Mix: fluffy clumps (64%), crisp fine ice dust (20%), miniature 6-fold crystals (16%)
    var eff_shape = shape_id;
    var is_ice_dust = false;
    if (shape_id == 0u && natural_mix_on) {
        if (mix_seed >= 0.84 && core_r >= 2.1) {
            eff_shape = 2u;
        } else if (mix_seed >= 0.64) {
            is_ice_dust = true;
        }
    }

    let edge_soft = clamp(0.18 + opt.coc_px / max(opt.eff_r * 1.6, 1.0), 0.10, 0.92);
    let visible_dia = max(2.4, opt.eff_r * 1.9);
    let stretch = 1.0 + blur_px / visible_dia;
    var energy_scale = opt.dof_energy / pow(max(stretch, 1.0), select(0.54, 0.46, mb_style == 1u));

    let rad_len = length(rel_p);
    var puff_n = select(vec2<f32>(0.0), rel_p / max(rad_len, 0.001), rad_len > 0.15);
    var shape_rn = d_cap / max(opt.eff_r, 0.8);
    var sharp_mask = 0.0;
    var rim_mask = 0.0;
    var fuzz_mask = 0.0;

    // 1. Evaluate sharp / in-focus snow silhouette (expands & softens smoothly into CoC so no double-ring forms)
    let sharp_fade = smoothstep(0.0, 0.78, bokeh_t);
    let r_sharp_blend = mix(core_r, opt.eff_r * 0.94, sharp_fade);
    let sharp_soft = clamp(edge_soft + sharp_fade * 0.65, 0.10, 1.0);
    if (!is_bokeh_mode && sharp_fade < 0.99) {
        if (eff_shape == 0u) {
            if (is_ice_dust) {
                // Fine sparkling ice-dust grain
                let dust_r = mix(max(core_r * 0.68, 1.05), opt.eff_r * 0.92, sharp_fade);
                let rn_d = length(rel_p_shaped) / dust_r;
                shape_rn = rn_d;
                let crisp = 1.0 - smoothstep(0.12, 0.96 + sharp_soft * 0.38, rn_d);
                let hot_c = exp(-(rn_d * rn_d) * mix(5.2, 1.9, sharp_fade)) * mix(0.55, 0.18, sharp_fade);
                sharp_mask = clamp((crisp * 0.82 + hot_c) * shutter_env, 0.0, 1.0);
            } else {
                let nat = eval_natural_flake(rel_p_shaped, max(r_sharp_blend, 1.0), angle, tilt, seed01, sharp_soft, vol_3d);
                sharp_mask = nat.x * shutter_env;
                shape_rn = nat.y;
                puff_n = nat.zw;
            }
        } else if (core_r < 2.2 && opt.coc_px < 1.5) {
            // Sub-2.2px LOD: analytic soft flake
            let rn_lod = length(rel_p_shaped) / max(r_sharp_blend * 0.96, 0.8);
            shape_rn = rn_lod;
            sharp_mask = (1.0 - smoothstep(0.18, 1.04, rn_lod)) * 0.88 * shutter_env;
        } else {
            // Crystalline snow shape with 3D tilt & hash-dithered 6..8-tap shutter integration (no ghosting!)
            let feather = max(0.68, opt.coc_px * 0.62);
            let r_shape = mix(select(core_r, core_r * 0.92, shape_id == 0u), opt.eff_r * 0.94, sharp_fade * 0.72);
            if (blur_px >= 1.0 && speed > 1.0) {
                let taps_i = select(6, 8, blur_px >= size * 1.4);
                let taps_f = f32(taps_i);
                let jitter = hash21(in.pos.xy + vec2<f32>(seed01 * 73.1, 19.7)) - 0.5;
                var sum = 0.0;
                var w_sum = 0.0;
                for (var k = 0; k < taps_i; k++) {
                    let frac = ((f32(k) + 0.5 + jitter) / taps_f) - 0.5;
                    var w = 0.32 + 0.68 * max(1.0 - 4.0 * frac * frac, 0.0);
                    if (mb_style == 1u) {
                        let fh = max(frac * 2.0, 0.0);
                        w = smoothstep(-0.56, 0.28, frac) * (1.0 - 0.32 * fh * fh);
                    }
                    let sample_p = in.local_px - dir * (blur_px * frac);
                    sum += eval_crystal_mask(sample_p, r_shape, eff_shape, angle, feather, seed01, tilt) * w;
                    w_sum += w;
                }
                sharp_mask = clamp(sum / max(w_sum, 0.001), 0.0, 1.0);
                // Re-calibrate crystal blur energy slightly stronger so delicate branches remain crisp in motion
                energy_scale = opt.dof_energy / pow(max(1.0 + blur_px / max(size * 1.6, 2.2), 1.0), 0.42);
            } else {
                sharp_mask = eval_crystal_mask(in.local_px, r_shape, eff_shape, angle, feather, seed01, tilt);
            }
            shape_rn = length(rel_p_shaped) / max(r_shape, 0.9);
        }
    }

    // 2. Evaluate optical bokeh aperture disc (lens ring emerges cleanly once genuinely defocused)
    var bokeh_mask = 0.0;
    var bokeh_rim = 0.0;
    var bokeh_rn = shape_rn;
    var chroma_rgb = vec3<f32>(0.0);
    if (is_bokeh_mode || bokeh_t > 0.01) {
        let screen_ndc = (in.pos.xy / max(u.u0.xy, vec2<f32>(1.0))) * 2.0 - 1.0;
        let eff_ring = ring_str * select(smoothstep(0.32, 0.88, bokeh_t), 1.0, is_bokeh_mode);
        let bokeh_soft = mix(0.68, edge_soft, smoothstep(0.18, 0.82, bokeh_t));
        let b_res = eval_bokeh_disc(
            rel_p_shaped,
            opt.eff_r,
            bokeh_soft,
            bokeh_shape,
            eff_ring,
            cats_eye_on,
            screen_ndc,
        );
        bokeh_mask = b_res.x * shutter_env;
        bokeh_rim = b_res.y * shutter_env;
        bokeh_rn = b_res.z;

        // Subtle optical chromatic dispersion fringe on bokeh edge (stronger near light sources)
        if (chroma_k > 0.01 && bokeh_t > 0.25) {
            let aa_c = max(bokeh_soft * 0.34, 0.07);
            let outer_band = smoothstep(0.76, 0.96, bokeh_rn) * (1.0 - smoothstep(0.96, 1.09 + aa_c, bokeh_rn));
            let inner_band = smoothstep(0.58, 0.80, bokeh_rn) * (1.0 - smoothstep(0.82, 0.95, bokeh_rn));
            let c_str = chroma_k * smoothstep(0.25, 0.88, bokeh_t) * (0.20 + 0.52 * l_norm * clamp(react, 0.25, 1.4)) * shutter_env;
            let warm_edge = mix(vec3<f32>(1.0, 0.45, 0.72), l_tint, 0.45);
            let cool_edge = vec3<f32>(0.34, 0.86, 1.0);
            chroma_rgb = (warm_edge * outer_band + cool_edge * inner_band * 0.72) * c_str;
        }
    }

    let mask = select(mix(sharp_mask, bokeh_mask, sharp_fade), bokeh_mask, is_bokeh_mode);
    shape_rn = select(mix(shape_rn, bokeh_rn, sharp_fade), bokeh_rn, is_bokeh_mode);

    // Directional lighting normal (combines 3D puff gradient with radial edge normal)
    let raw_facing = dot(puff_n, in.light_dir.xy);
    let sky_facing = dot(puff_n, vec2<f32>(-0.25, -0.96));

    // Rim & soft Mie halo strictly aligned to current flake/bokeh silhouette
    if (l_norm * react > 0.01) {
        let facing = clamp(raw_facing, 0.0, 1.0);
        let dir_weight = mix(0.45, pow(max(facing, 1e-4), 1.25) * 1.35 + 0.08, in.light_dir.z);
        if (is_bokeh_mode || bokeh_t > 0.55) {
            let rim_ring = max(
                bokeh_rim * (0.65 + 0.55 * ring_str),
                smoothstep(0.35, 0.82, shape_rn) * (1.0 - smoothstep(0.88, 1.16 + edge_soft * 0.22, shape_rn)) * 0.55
            );
            rim_mask = rim_ring * dir_weight;
            let rn_halo = bokeh_rn / (1.28 + opt.coc_px * 0.04);
            fuzz_mask = exp(-(rn_halo * rn_halo) * 1.65) * (1.0 - smoothstep(1.0, 1.72, rn_halo)) * shutter_env;
        } else if (eff_shape == 0u || core_r < 2.2) {
            let rim_ring = smoothstep(0.28, 0.76, shape_rn) * (1.0 - smoothstep(0.88, 1.18 + edge_soft * 0.22, shape_rn));
            rim_mask = rim_ring * dir_weight * shutter_env;
            let rn_halo = shape_rn / (1.22 + opt.coc_px * 0.04);
            fuzz_mask = exp(-(rn_halo * rn_halo) * 2.35) * (1.0 - smoothstep(0.85, 1.48, rn_halo)) * shutter_env;
        } else {
            let back_rim = smoothstep(0.05, 0.60, mask) * (1.0 - smoothstep(0.55, 0.98, mask));
            let dir_c = facing * 1.25 + 0.08;
            if ((blur_px >= 1.0 && speed > 1.0) || core_r < 4.2 || bokeh_t > 0.20) {
                rim_mask = back_rim * mix(0.55, dir_c, in.light_dir.z);
            } else {
                let eps = clamp(size * 0.14, 0.9, 2.2);
                let feather = max(0.68, opt.coc_px * 0.52);
                let r_shape = select(core_r, core_r * 0.92, shape_id == 0u);
                let mask_step = eval_crystal_mask(in.local_px + in.light_dir.xy * eps, r_shape, eff_shape, angle, feather, seed01, tilt);
                rim_mask = mix(back_rim * 0.55, clamp(sharp_mask - mask_step, 0.0, 1.0) * 1.45, in.light_dir.z);
            }
            let glow_feather = max(max(0.68, opt.coc_px * 0.52) * 2.5, core_r * 0.42);
            let r_shape = select(core_r, core_r * 0.92, shape_id == 0u);
            let halo_sdf = eval_crystal_mask(in.local_px, r_shape * 1.12, eff_shape, angle, glow_feather, seed01, tilt);
            let blur_halo = pow(max(clamp(mask, 0.0, 1.0), 1e-4), 0.58) * 0.65;
            fuzz_mask = mix(halo_sdf * 0.65, blur_halo, step(1.0, blur_px) * step(1.0, speed));
        }
    }

    let body_a = clamp(mask * layer_alpha * u.u3.w * alpha_var * energy_scale * shadow_alpha_mul, 0.0, 1.0);

    // Atmospheric depth perspective: smooth continuous cool winter mist tint as flakes recede in z
    var base_white = vec3<f32>(0.97, 0.99, 1.0);
    if (air_persp_on) {
        let mist_t = 1.0 - smoothstep(0.24, 0.96, z);
        base_white = mix(vec3<f32>(0.98, 0.99, 1.0), vec3<f32>(0.78, 0.87, 0.98), mist_t);
    }

    // Base shadow tint + 3D cotton/crystal directional shading
    var body_rgb = mix(base_white, vec3<f32>(0.22, 0.28, 0.38), darken_k * darkness);
    if (vol_3d && !is_bokeh_mode && bokeh_t < 0.75) {
        let sky_wrap = clamp(sky_facing * 0.5 + 0.5, 0.0, 1.0);
        let relief_k = (1.0 - bokeh_t) * select(0.14, 0.22, eff_shape == 0u && !is_ice_dust);
        body_rgb = clamp(body_rgb * mix(1.0 - relief_k, 1.0 + relief_k * 0.35, sky_wrap), vec3<f32>(0.0), vec3<f32>(1.0));
    }

    // Colored light response with Ice-Core preservation + translucent Subsurface Scatter (SSS)
    if (l_norm * react > 0.005) {
        let dir_wrap = clamp(raw_facing * 0.5 + 0.5, 0.0, 1.0);
        let dir_shade = mix(1.0, 0.58 + 0.42 * dir_wrap, clamp(in.light_dir.z * l_norm * min(react, 1.2), 0.0, 0.90));
        body_rgb *= dir_shade;

        let core_thick = clamp(1.0 - shape_rn * 0.92, 0.0, 1.0);
        let core_preserve = core_thick * core_thick * ice_core_k * (1.0 - bokeh_t * 0.75);
        let sss_target = clamp(body_rgb * 0.46 + l_rgb * 0.96, vec3<f32>(0.0), vec3<f32>(1.0));
        let ice_target = clamp(mix(body_rgb, vec3<f32>(1.0), 0.36 * l_norm) + l_tint * (0.28 * l_norm), vec3<f32>(0.0), vec3<f32>(1.0));
        let lit_target = mix(sss_target, ice_target, core_preserve);

        let glow_boost = min(l_norm * react, 1.45);
        let edge_sss = l_tint * (0.36 * glow_boost * (0.42 + 0.58 * dir_wrap) * (1.0 - core_preserve * 0.62));
        body_rgb = clamp(
            mix(body_rgb, lit_target, clamp(l_norm * 0.84 * react, 0.0, 1.0)) + edge_sss,
            vec3<f32>(0.0),
            vec3<f32>(1.0)
        );
    }

    // Directional rim highlight + Mie fluffy light halo + optical bokeh chromatic fringe
    let rim_energy = rim_mask * l_norm * react * 1.45;
    let rim_col = clamp(l_tint * 0.60 + vec3<f32>(0.46), vec3<f32>(0.0), vec3<f32>(1.0));
    let rim_a = clamp(rim_energy * layer_alpha * u.u3.w * alpha_var * energy_scale * 0.72, 0.0, 0.88);

    let fuzz_gain = select(0.24, 0.34, is_bokeh_mode || bokeh_t > 0.45);
    let fuzz_a = fuzz_mask * clamp(l_norm * react * fuzz_gain, 0.0, 0.42) * layer_alpha * u.u3.w * alpha_var * energy_scale;
    let fuzz_col = clamp(mix(vec3<f32>(0.96, 0.98, 1.0), l_tint, 0.78), vec3<f32>(0.0), vec3<f32>(1.0));

    let body_premul = body_rgb * body_a;
    let fuzz_premul = fuzz_col * (fuzz_a * (1.0 - body_a * 0.72));
    let rim_premul = rim_col * (rim_energy * (0.35 + 0.65 * max(body_a, 0.25)) * layer_alpha * u.u3.w * alpha_var * energy_scale);
    let chroma_a = clamp(max(chroma_rgb.r, max(chroma_rgb.g, chroma_rgb.b)) * layer_alpha * u.u3.w * alpha_var * energy_scale * shadow_alpha_mul, 0.0, 0.45);
    let chroma_premul = chroma_rgb * (layer_alpha * u.u3.w * alpha_var * energy_scale * shadow_alpha_mul * 0.85);

    // Crisp 4-point ice-facet diamond twinkle when a crystal rotates face-on toward light
    let is_glint_flake = (eff_shape >= 2u) || is_ice_dust || (seed01 > 0.84);
    var glint_premul = vec3<f32>(0.0);
    var glint_a = 0.0;
    if (twinkle_k > 0.01 && is_glint_flake && !is_bokeh_mode && bokeh_t < 0.42 && glint_flash > 0.04) {
        let tp = rot2d(rel_p, angle + 0.785398);
        let arm_len = max(core_r * 1.45, 2.4);
        let ray_x = exp(-abs(tp.y) * 2.35) * exp(-abs(tp.x) / arm_len);
        let ray_y = exp(-abs(tp.x) * 2.35) * exp(-abs(tp.y) / arm_len);
        let pin = exp(-dot(tp, tp) / max(core_r * core_r * 0.22, 0.9));
        let star_twinkle = clamp((ray_x + ray_y) * 0.70 + pin * 0.95, 0.0, 1.35);
        let glint_e = glint_flash * twinkle_k * (0.22 + l_norm * react * 1.05) * clamp(1.0 - bokeh_t * 2.3, 0.0, 1.0) * star_twinkle;
        glint_a = clamp(glint_e * layer_alpha * u.u3.w * alpha_var * shadow_alpha_mul, 0.0, 0.90);
        glint_premul = mix(vec3<f32>(1.0, 0.99, 1.0), l_tint, 0.26) * glint_a;
    }

    let sum_rgb = clamp(body_premul + fuzz_premul + rim_premul + chroma_premul + glint_premul, vec3<f32>(0.0), vec3<f32>(1.0));
    let total_a = clamp(max(max(body_a, rim_a * 0.85), max(glint_a, chroma_a)) + fuzz_a * (1.0 - body_a), 0.0, 1.0);
    let max_c = max(sum_rgb.r, max(sum_rgb.g, sum_rgb.b));
    let out_a = clamp(max(total_a, max_c), 0.0, 1.0);
    if (out_a <= 0.002) {
        discard;
    }

    return vec4<f32>(sum_rgb, out_a);
}

// ==================== SCENE + GLOW COMPOSITE ====================

@group(1) @binding(0) var comp_scene_tex: texture_2d<f32>;
@group(1) @binding(1) var comp_glow_tex: texture_2d<f32>;
@group(1) @binding(2) var comp_samp: sampler;
@group(1) @binding(3) var comp_desktop_tex: texture_2d<f32>;

fn apply_blend_mode(base: vec3<f32>, glow: vec3<f32>, mode: u32) -> vec3<f32> {
    let b = clamp(base, vec3<f32>(0.0), vec3<f32>(1.0));
    let s = clamp(glow, vec3<f32>(0.0), vec3<f32>(1.0));
    if (mode == 0u) {
        // Screen
        return 1.0 - (1.0 - b) * (1.0 - s);
    } else if (mode == 1u) {
        // Lighter / Add
        return min(b + s, vec3<f32>(1.0));
    } else if (mode == 2u) {
        // Soft Light
        let low = 2.0 * b * s + b * b * (1.0 - 2.0 * s);
        let high = sqrt(max(b, vec3<f32>(0.0001))) * (2.0 * s - 1.0) + 2.0 * b * (1.0 - s);
        return mix(low, high, step(vec3<f32>(0.5), s));
    } else if (mode == 3u) {
        // Color Dodge (slight scatter numerator keeps dark wallpapers subtly lit)
        return min((b + s * 0.14) / max(1.0 - s * 0.90, vec3<f32>(0.06)), vec3<f32>(1.0));
    } else if (mode == 5u) {
        // Overlay (preserves backdrop shadows & highlights with punchy contrast)
        let lo = 2.0 * b * s;
        let hi = vec3<f32>(1.0) - 2.0 * (vec3<f32>(1.0) - b) * (vec3<f32>(1.0) - s);
        return mix(lo, hi, step(vec3<f32>(0.5), b));
    } else if (mode == 6u) {
        // Hard Light (strong dramatic light/shadow sculpting driven by source)
        let lo = 2.0 * b * s;
        let hi = vec3<f32>(1.0) - 2.0 * (vec3<f32>(1.0) - b) * (vec3<f32>(1.0) - s);
        return mix(lo, hi, step(vec3<f32>(0.5), s));
    } else if (mode == 7u) {
        // Vivid Light (clamped color-burn / color-dodge for vibrant crystalline highlights)
        let burn = vec3<f32>(1.0) - min((vec3<f32>(1.0) - b) / max(2.0 * s, vec3<f32>(0.08)), vec3<f32>(1.0));
        let dodge = min(b / max(vec3<f32>(1.0) - 2.0 * (s - vec3<f32>(0.5)), vec3<f32>(0.08)), vec3<f32>(1.0));
        return clamp(mix(burn, dodge, step(vec3<f32>(0.5), s)), vec3<f32>(0.0), vec3<f32>(1.0));
    } else {
        // SourceOver
        return s;
    }
}

fn eval_lit_scene(sc: vec4<f32>, gl: vec4<f32>, blend_mode: u32) -> vec3<f32> {
    let glow_strength = max(u.u5.x, 0.0);
    let tint_str = u.u4.w;
    var base_rgb = sc.rgb / max(sc.a, 0.0001);
    if (tint_str > 0.005) {
        let tinted = apply_blend_mode(base_rgb, u.u4.rgb, blend_mode);
        base_rgb = mix(base_rgb, tinted, tint_str * 0.55);
    }
    if (gl.a > 0.002 && glow_strength > 0.002) {
        let gl_pure = clamp((gl.rgb / max(gl.a, 0.002)) * (0.35 + glow_strength * 0.65), vec3<f32>(0.0), vec3<f32>(1.0));
        let blended = apply_blend_mode(base_rgb, gl_pure, blend_mode);
        return mix(base_rgb, blended, clamp(gl.a * glow_strength * 0.72, 0.0, 0.92));
    }
    return base_rgb;
}

fn eval_backdrop_rgb(bg_raw: vec3<f32>, sc: vec4<f32>, gl: vec4<f32>) -> vec3<f32> {
    let blend_mode = u.u9_u.x;
    let glow_strength = max(u.u5.x, 0.0);
    let halo_opacity = max(u.u5.y, 0.0);
    let tint_str = u.u4.w;

    var col = clamp(bg_raw, vec3<f32>(0.0), vec3<f32>(1.0));
    let env_w = select(0.0, clamp(tint_str * 0.48, 0.0, 0.72), tint_str > 0.005);
    let halo_w = select(
        0.0,
        clamp(gl.a * halo_opacity * 1.45, 0.0, 0.94),
        halo_opacity > 0.004 && gl.a > 0.002
    );
    if (env_w > 0.002 || halo_w > 0.002) {
        let glow_gain = 0.35 + glow_strength * 0.65;
        let gl_pure = clamp((gl.rgb / max(gl.a, 0.002)) * glow_gain, vec3<f32>(0.0), vec3<f32>(1.0));
        let gl_lin = clamp(gl.rgb * glow_gain * (halo_opacity * 1.45), vec3<f32>(0.0), vec3<f32>(1.0));
        if (blend_mode == 1u) {
            col = clamp(col + u.u4.rgb * env_w + gl_lin, vec3<f32>(0.0), vec3<f32>(1.0));
        } else {
            let b1 = select(col, apply_blend_mode(col, u.u4.rgb, blend_mode), env_w > 0.002);
            let s1 = mix(col, b1, env_w);
            let b2 = select(s1, apply_blend_mode(s1, gl_pure, blend_mode), halo_w > 0.002);
            col = mix(s1, b2, halo_w);
        }
    }
    if (sc.a > 0.001) {
        col = mix(col, eval_lit_scene(sc, gl, blend_mode), sc.a);
    }
    return col;
}

@fragment
fn fs_composite(in: QuadOut) -> @location(0) vec4<f32> {
    let sc = textureSample(comp_scene_tex, comp_samp, in.uv);
    let gl = textureSample(comp_glow_tex, comp_samp, in.uv);

    let blend_mode = u.u9_u.x;
    let desktop_ready = (u.u9_u.w & 2u) != 0u;
    let glow_strength = max(u.u5.x, 0.0);
    let halo_opacity = max(u.u5.y, 0.0);
    let tint_str = u.u4.w;

    var out_rgb = vec3<f32>(0.0);
    var out_a = 0.0;

    // 1. Lit overlay scene elements (tree, snowdrifts, wires, bulbs, far snow)
    if (sc.a > 0.001) {
        let lit_rgb = eval_lit_scene(sc, gl, blend_mode);
        out_rgb = lit_rgb * sc.a;
        out_a = sc.a;
    }

    // 2. Ambient bulb halos + custom atmosphere tint over Windows desktop
    var bg_out_rgb = vec3<f32>(0.0);
    var bg_out_a = 0.0;
    let env_w = select(0.0, clamp(tint_str * 0.48, 0.0, 0.72), tint_str > 0.005);
    let halo_w = select(
        0.0,
        clamp(gl.a * halo_opacity * 1.45, 0.0, 0.94),
        halo_opacity > 0.004 && gl.a > 0.002
    );

    if (env_w > 0.002 || halo_w > 0.002) {
        let glow_gain = 0.35 + glow_strength * 0.65;
        let gl_pure = clamp((gl.rgb / max(gl.a, 0.002)) * glow_gain, vec3<f32>(0.0), vec3<f32>(1.0));
        let gl_lin = clamp(gl.rgb * glow_gain * (halo_opacity * 1.45), vec3<f32>(0.0), vec3<f32>(1.0));
        let frozen_bg = (u.u9_u.w & 512u) != 0u;
        // When backdrop is frozen for OBS/screenshot capture, avoid stamping stale frozen window pixels
        // under garland halos in Screen / ColorDodge modes — use live linear DWM compositing instead.
        let use_desktop_tex = desktop_ready && !(frozen_bg && (blend_mode == 0u || blend_mode == 3u));
        if (use_desktop_tex) {
            if (blend_mode == 1u) {
                // Pure DWM PreMultiplied additive light (RGB > Alpha, 0 desktop dimming/latency)
                bg_out_rgb = u.u4.rgb * env_w + gl_lin;
                bg_out_a = 0.0;
            } else {
                let bg = clamp(textureSample(comp_desktop_tex, comp_samp, in.uv).rgb, vec3<f32>(0.0), vec3<f32>(1.0));
                let b1 = select(bg, apply_blend_mode(bg, u.u4.rgb, blend_mode), env_w > 0.002);
                let stage1 = mix(bg, b1, env_w);
                let b2 = select(stage1, apply_blend_mode(stage1, gl_pure, blend_mode), halo_w > 0.002);
                bg_out_rgb = b1 * (env_w * (1.0 - halo_w)) + b2 * halo_w;
                bg_out_a = clamp(1.0 - (1.0 - env_w) * (1.0 - halo_w), 0.0, 0.96);
            }
        } else {
            // Live snapshot-free path (capture OFF, unavailable, or frozen snapshot in Screen/Dodge):
            // linear light energy without squaring gl.rgb * gl.a, or soft layered tint for SoftLight/SourceOver.
            let layered = blend_mode == 2u || blend_mode == 4u;
            let tint_k = select(1.0, 0.6, blend_mode == 0u);
            let tint_a = select(0.0, env_w, layered);
            let screen_a = max(gl_lin.r, max(gl_lin.g, gl_lin.b)) * 0.45;
            let halo_a = select(select(0.0, screen_a, blend_mode == 0u), halo_w, layered);
            let halo_rgb = select(gl_lin, gl_pure * halo_w, layered);
            bg_out_rgb = u.u4.rgb * (env_w * tint_k) * (1.0 - halo_a) + halo_rgb;
            bg_out_a = 1.0 - (1.0 - tint_a) * (1.0 - halo_a);
        }
    }

    let final_rgb = clamp(out_rgb + bg_out_rgb * (1.0 - out_a), vec3<f32>(0.0), vec3<f32>(1.0));
    let final_a = clamp(out_a + bg_out_a * (1.0 - out_a), 0.0, 1.0);
    return vec4<f32>(final_rgb, final_a);
}

// ==================== DUAL-KAWASE BACKDROP BLUR PASSES ====================

@fragment
fn fs_frost_blur_seed(in: QuadOut) -> @location(0) vec4<f32> {
    let dt_dims = max(vec2<f32>(textureDimensions(comp_desktop_tex)), vec2<f32>(1.0));
    let px = 0.65 / dt_dims;
    var bg = textureSampleLevel(comp_desktop_tex, comp_samp, in.uv + vec2<f32>(-px.x, -px.y), 0.0).rgb;
    bg += textureSampleLevel(comp_desktop_tex, comp_samp, in.uv + vec2<f32>(px.x, -px.y), 0.0).rgb;
    bg += textureSampleLevel(comp_desktop_tex, comp_samp, in.uv + vec2<f32>(-px.x, px.y), 0.0).rgb;
    bg += textureSampleLevel(comp_desktop_tex, comp_samp, in.uv + vec2<f32>(px.x, px.y), 0.0).rgb;
    bg *= 0.25;
    let sc = textureSampleLevel(comp_scene_tex, comp_samp, in.uv, 0.0);
    let gl = textureSampleLevel(comp_glow_tex, comp_samp, in.uv, 0.0);
    return vec4<f32>(eval_backdrop_rgb(bg, sc, gl), 1.0);
}

@group(1) @binding(0) var blur_src_tex: texture_2d<f32>;
@group(1) @binding(1) var blur_samp: sampler;

@fragment
fn fs_desktop_blit(in: QuadOut) -> @location(0) vec4<f32> {
    let rot = u32(u.u25.w + 0.5);
    let src_dims = max(vec2<f32>(textureDimensions(blur_src_tex)), vec2<f32>(1.0));
    let dst_dims = max(u.u10.zw, vec2<f32>(1.0));
    let swapped = rot == 1u || rot == 3u;
    let eff_dst = select(dst_dims, vec2<f32>(dst_dims.y, dst_dims.x), swapped);
    let scale = src_dims / eff_dst;

    var uv = in.uv;
    if (rot == 1u) {
        // DXGI_MODE_ROTATION_ROTATE90 (90 deg CW): portrait dst -> raw landscape scanout
        uv = vec2<f32>(in.uv.y, 1.0 - in.uv.x);
    } else if (rot == 2u) {
        // DXGI_MODE_ROTATION_ROTATE180
        uv = vec2<f32>(1.0 - in.uv.x, 1.0 - in.uv.y);
    } else if (rot == 3u) {
        // DXGI_MODE_ROTATION_ROTATE270 (90 deg CCW)
        uv = vec2<f32>(1.0 - in.uv.y, in.uv.x);
    }

    if (scale.x <= 1.05 && scale.y <= 1.05) {
        return textureSampleLevel(blur_src_tex, blur_samp, uv, 0.0);
    }
    let off = (0.45 * scale) / src_dims;
    var c = textureSampleLevel(blur_src_tex, blur_samp, clamp(uv + vec2<f32>(-off.x, -off.y), vec2<f32>(0.0), vec2<f32>(1.0)), 0.0);
    c += textureSampleLevel(blur_src_tex, blur_samp, clamp(uv + vec2<f32>(off.x, -off.y), vec2<f32>(0.0), vec2<f32>(1.0)), 0.0);
    c += textureSampleLevel(blur_src_tex, blur_samp, clamp(uv + vec2<f32>(-off.x, off.y), vec2<f32>(0.0), vec2<f32>(1.0)), 0.0);
    c += textureSampleLevel(blur_src_tex, blur_samp, clamp(uv + vec2<f32>(off.x, off.y), vec2<f32>(0.0), vec2<f32>(1.0)), 0.0);
    return c * 0.25;
}

@fragment
fn fs_kawase_down(in: QuadOut) -> @location(0) vec4<f32> {
    let texel = 1.0 / max(vec2<f32>(textureDimensions(blur_src_tex)), vec2<f32>(1.0));
    let half_px = texel * (0.55 + clamp(u.u10.x, 0.0, 1.5) * 0.90);
    var sum = textureSampleLevel(blur_src_tex, blur_samp, in.uv, 0.0).rgb * 4.0;
    sum += textureSampleLevel(blur_src_tex, blur_samp, in.uv - half_px, 0.0).rgb;
    sum += textureSampleLevel(blur_src_tex, blur_samp, in.uv + half_px, 0.0).rgb;
    sum += textureSampleLevel(blur_src_tex, blur_samp, in.uv + vec2<f32>(half_px.x, -half_px.y), 0.0).rgb;
    sum += textureSampleLevel(blur_src_tex, blur_samp, in.uv + vec2<f32>(-half_px.x, half_px.y), 0.0).rgb;
    return vec4<f32>(sum * 0.125, 1.0);
}

@fragment
fn fs_kawase_up(in: QuadOut) -> @location(0) vec4<f32> {
    let texel = 1.0 / max(vec2<f32>(textureDimensions(blur_src_tex)), vec2<f32>(1.0));
    let off = texel * (0.65 + clamp(u.u10.x, 0.0, 1.5) * 1.15);
    var sum = vec3<f32>(0.0);
    sum += textureSampleLevel(blur_src_tex, blur_samp, in.uv + vec2<f32>(-off.x * 2.0, 0.0), 0.0).rgb;
    sum += textureSampleLevel(blur_src_tex, blur_samp, in.uv + vec2<f32>(off.x * 2.0, 0.0), 0.0).rgb;
    sum += textureSampleLevel(blur_src_tex, blur_samp, in.uv + vec2<f32>(0.0, -off.y * 2.0), 0.0).rgb;
    sum += textureSampleLevel(blur_src_tex, blur_samp, in.uv + vec2<f32>(0.0, off.y * 2.0), 0.0).rgb;
    sum += textureSampleLevel(blur_src_tex, blur_samp, in.uv + vec2<f32>(-off.x, off.y), 0.0).rgb * 2.0;
    sum += textureSampleLevel(blur_src_tex, blur_samp, in.uv + vec2<f32>(off.x, off.y), 0.0).rgb * 2.0;
    sum += textureSampleLevel(blur_src_tex, blur_samp, in.uv + vec2<f32>(-off.x, -off.y), 0.0).rgb * 2.0;
    sum += textureSampleLevel(blur_src_tex, blur_samp, in.uv + vec2<f32>(off.x, -off.y), 0.0).rgb * 2.0;
    return vec4<f32>(sum / 12.0, 1.0);
}

// ==================== VOLUMETRIC SNOW LIGHT FIELD (GARLANDS + SCREEN) ====================

@group(1) @binding(0) var lf_glow_tex: texture_2d<f32>;
@group(1) @binding(1) var lf_desktop_tex: texture_2d<f32>;
@group(1) @binding(2) var lf_samp: sampler;

@fragment
fn fs_light_extract(in: QuadOut) -> @location(0) vec4<f32> {
    let gl = textureSampleLevel(lf_glow_tex, lf_samp, in.uv, 0.0);
    let glow_str = max(u.u5.x, 0.0);
    var out_rgb = max(gl.rgb, vec3<f32>(0.0)) * (0.45 + glow_str * 1.05);

    if ((u.u9_u.w & 1u) != 0u && u.u4.w > 0.01) {
        out_rgb += u.u4.rgb * (u.u4.w * 0.14);
    }

    // Optional soft cursor flashlight injected directly into the LightField
    if ((u.u9_u.w & 256u) != 0u && u.u7.x > -5000.0) {
        let cur_r = max(u.u18.y, 40.0);
        let cur_str = max(u.u18.z, 0.0);
        let d_cur = length(in.uv * u.u0.xy - u.u7.xy) / cur_r;
        if (d_cur < 1.0) {
            let cur_fall = exp(-d_cur * d_cur * 3.0) * smoothstep(1.0, 0.58, d_cur);
            out_rgb += clamp(u.u4.rgb, vec3<f32>(0.25), vec3<f32>(1.0)) * (cur_fall * cur_str * 1.45);
        }
    }

    let desktop_ready = (u.u9_u.w & 2u) != 0u;
    let scr_enabled = (u.u9_u.w & 4u) != 0u;
    let scr_str = max(u.u11.x, 0.0);
    if (desktop_ready && scr_enabled && scr_str > 0.005) {
        let dt_dims = max(vec2<f32>(textureDimensions(lf_desktop_tex)), vec2<f32>(1.0));
        let off = 1.15 / dt_dims;
        var bg = textureSampleLevel(lf_desktop_tex, lf_samp, in.uv + vec2<f32>(-off.x, -off.y), 0.0).rgb;
        bg += textureSampleLevel(lf_desktop_tex, lf_samp, in.uv + vec2<f32>(off.x, -off.y), 0.0).rgb;
        bg += textureSampleLevel(lf_desktop_tex, lf_samp, in.uv + vec2<f32>(-off.x, off.y), 0.0).rgb;
        bg += textureSampleLevel(lf_desktop_tex, lf_samp, in.uv + vec2<f32>(off.x, off.y), 0.0).rgb;
        bg = clamp(bg * 0.25, vec3<f32>(0.0), vec3<f32>(1.0));

        let luma = dot(bg, vec3<f32>(0.2126, 0.7152, 0.0722));
        let peak = max(bg.r, max(bg.g, bg.b));
        let energy = mix(luma, peak, 0.45);
        let thr = clamp(u.u11.y, 0.05, 0.96);
        let w = smoothstep(max(0.0, thr - 0.14), min(1.06, thr + 0.28), energy);
        let boost = (0.90 + 1.65 * max(energy - thr * 0.60, 0.0)) * scr_str * 1.85;
        out_rgb += bg * (w * boost);
    }

    let out_e = max(dot(out_rgb, vec3<f32>(0.28, 0.58, 0.14)), max(out_rgb.r, max(out_rgb.g, out_rgb.b)));
    return vec4<f32>(out_rgb, out_e);
}

@fragment
fn fs_light_down(in: QuadOut) -> @location(0) vec4<f32> {
    let texel = 1.0 / max(vec2<f32>(textureDimensions(blur_src_tex)), vec2<f32>(1.0));
    let off = texel * 1.35;
    var sum = textureSampleLevel(blur_src_tex, blur_samp, in.uv, 0.0) * 0.25;
    sum += textureSampleLevel(blur_src_tex, blur_samp, in.uv + vec2<f32>(-off.x, -off.y), 0.0) * 0.1875;
    sum += textureSampleLevel(blur_src_tex, blur_samp, in.uv + vec2<f32>(off.x, -off.y), 0.0) * 0.1875;
    sum += textureSampleLevel(blur_src_tex, blur_samp, in.uv + vec2<f32>(-off.x, off.y), 0.0) * 0.1875;
    sum += textureSampleLevel(blur_src_tex, blur_samp, in.uv + vec2<f32>(off.x, off.y), 0.0) * 0.1875;
    return sum;
}

@group(1) @binding(0) var lf_qtr_tex: texture_2d<f32>;
@group(1) @binding(1) var lf_eighth_tex: texture_2d<f32>;
@group(1) @binding(2) var lf_sixteenth_tex: texture_2d<f32>;
@group(1) @binding(3) var lf_prev_tex: texture_2d<f32>;
@group(1) @binding(4) var lf_comb_samp: sampler;

@fragment
fn fs_light_combine(in: QuadOut) -> @location(0) vec4<f32> {
    let qtr = textureSampleLevel(lf_qtr_tex, lf_comb_samp, in.uv, 0.0);

    let e_px = 1.6 / max(vec2<f32>(textureDimensions(lf_eighth_tex)), vec2<f32>(1.0));
    var eig = textureSampleLevel(lf_eighth_tex, lf_comb_samp, in.uv, 0.0) * 0.40;
    eig += textureSampleLevel(lf_eighth_tex, lf_comb_samp, in.uv + vec2<f32>(-e_px.x, 0.0), 0.0) * 0.15;
    eig += textureSampleLevel(lf_eighth_tex, lf_comb_samp, in.uv + vec2<f32>(e_px.x, 0.0), 0.0) * 0.15;
    eig += textureSampleLevel(lf_eighth_tex, lf_comb_samp, in.uv + vec2<f32>(0.0, -e_px.y), 0.0) * 0.15;
    eig += textureSampleLevel(lf_eighth_tex, lf_comb_samp, in.uv + vec2<f32>(0.0, e_px.y), 0.0) * 0.15;

    let s_px = 2.4 / max(vec2<f32>(textureDimensions(lf_sixteenth_tex)), vec2<f32>(1.0));
    var six = textureSampleLevel(lf_sixteenth_tex, lf_comb_samp, in.uv, 0.0) * 0.36;
    six += textureSampleLevel(lf_sixteenth_tex, lf_comb_samp, in.uv + vec2<f32>(-s_px.x, -s_px.y), 0.0) * 0.16;
    six += textureSampleLevel(lf_sixteenth_tex, lf_comb_samp, in.uv + vec2<f32>(s_px.x, -s_px.y), 0.0) * 0.16;
    six += textureSampleLevel(lf_sixteenth_tex, lf_comb_samp, in.uv + vec2<f32>(-s_px.x, s_px.y), 0.0) * 0.16;
    six += textureSampleLevel(lf_sixteenth_tex, lf_comb_samp, in.uv + vec2<f32>(s_px.x, s_px.y), 0.0) * 0.16;

    let cur = qtr * 0.65 + eig * 0.58 + six * 0.58;
    if ((u.u9_u.w & 16u) != 0u) {
        return cur;
    }
    let prev = textureSampleLevel(lf_prev_tex, lf_comb_samp, in.uv, 0.0);
    let blend = clamp(u.u0.w * 11.0, 0.14, 1.0);
    return mix(prev, cur, blend);
}

// ==================== FROST & CONDENSATION CURSOR WIPE SIMULATION ====================

@group(1) @binding(0) var prev_mask_tex: texture_2d<f32>;
@group(1) @binding(1) var mask_samp: sampler;

fn dist_point_seg(p: vec2<f32>, a: vec2<f32>, b: vec2<f32>) -> f32 {
    let ab = b - a;
    let denom = dot(ab, ab);
    if (denom < 0.0001) {
        return length(p - a);
    }
    let t = clamp(dot(p - a, ab) / denom, 0.0, 1.0);
    return length(p - (a + ab * t));
}

@fragment
fn fs_frost_sim(in: QuadOut) -> @location(0) vec4<f32> {
    if (u.u9_u.z == 1u) {
        // Freeze everything again
        return vec4<f32>(1.0, 0.0, 0.0, 1.0);
    }
    if (u.u9_u.z == 2u) {
        // Wipe everything clean
        return vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }

    let prev = textureSampleLevel(prev_mask_tex, mask_samp, in.uv, 0.0);
    var frost = prev.r;
    var wet = prev.g;
    var trail = prev.b;

    let px = in.uv * u.u0.xy;
    let dt = clamp(u.u0.w, 0.001, 0.05);

    // 1. Organic corner-first & neighbor-propagating crystallization front
    // Frost nucleates in the 4 corners first, creeps thinly along edges, and advances inward
    // from already-frozen neighbors along noisy crystal veins (never popping in uniformly).
    let regrow = u.u8.z;
    if (regrow > 0.0001 && frost < 1.0) {
        let res = max(u.u0.xy, vec2<f32>(1.0));
        let aspect = res.x / res.y;
        let edge_x = min(in.uv.x, 1.0 - in.uv.x) * aspect;
        let edge_y = min(in.uv.y, 1.0 - in.uv.y);
        let min_edge = min(edge_x, edge_y);
        let corner_d = length(min(in.uv, 1.0 - in.uv) * vec2<f32>(aspect, 1.0));

        let mask_dims = max(vec2<f32>(textureDimensions(prev_mask_tex)), vec2<f32>(1.0));
        let step_uv = vec2<f32>(3.2, 3.2) / mask_dims;
        let d_uv = step_uv * 0.75;
        let n0 = textureSampleLevel(prev_mask_tex, mask_samp, clamp(in.uv + vec2<f32>(step_uv.x, 0.0), vec2<f32>(0.0), vec2<f32>(1.0)), 0.0).r;
        let n1 = textureSampleLevel(prev_mask_tex, mask_samp, clamp(in.uv - vec2<f32>(step_uv.x, 0.0), vec2<f32>(0.0), vec2<f32>(1.0)), 0.0).r;
        let n2 = textureSampleLevel(prev_mask_tex, mask_samp, clamp(in.uv + vec2<f32>(0.0, step_uv.y), vec2<f32>(0.0), vec2<f32>(1.0)), 0.0).r;
        let n3 = textureSampleLevel(prev_mask_tex, mask_samp, clamp(in.uv - vec2<f32>(0.0, step_uv.y), vec2<f32>(0.0), vec2<f32>(1.0)), 0.0).r;
        let n4 = textureSampleLevel(prev_mask_tex, mask_samp, clamp(in.uv + vec2<f32>(d_uv.x, d_uv.y), vec2<f32>(0.0), vec2<f32>(1.0)), 0.0).r;
        let n5 = textureSampleLevel(prev_mask_tex, mask_samp, clamp(in.uv + vec2<f32>(-d_uv.x, d_uv.y), vec2<f32>(0.0), vec2<f32>(1.0)), 0.0).r;
        let n6 = textureSampleLevel(prev_mask_tex, mask_samp, clamp(in.uv + vec2<f32>(d_uv.x, -d_uv.y), vec2<f32>(0.0), vec2<f32>(1.0)), 0.0).r;
        let n7 = textureSampleLevel(prev_mask_tex, mask_samp, clamp(in.uv + vec2<f32>(-d_uv.x, -d_uv.y), vec2<f32>(0.0), vec2<f32>(1.0)), 0.0).r;

        let nbr_max = max(max(max(n0, n1), max(n2, n3)), max(max(n4, n5), max(n6, n7)));
        let nbr_avg = (n0 + n1 + n2 + n3 + n4 + n5 + n6 + n7) * 0.125;

        let corner_seed = 1.0 - smoothstep(0.0, 0.22, corner_d);
        let rim_seed = (1.0 - smoothstep(0.0, 0.048, min_edge)) * 0.58;
        let front_spread = smoothstep(0.05, 0.58, nbr_max) * (0.46 + 0.54 * nbr_avg);
        let self_thicken = smoothstep(0.03, 0.35, frost) * 0.42;

        // Irregular crystal vein modulation keeps the advancing freeze front ragged & dendritic
        let vein_n = ridged_frost(px * 0.017 + vec2<f32>(u.u0.z * 0.025, 0.0));
        let fine_n = vnoise(px * 0.052 + vec2<f32>(3.7, u.u0.z * 0.04));
        let crystal_mod = 0.36 + vein_n * 0.62 + fine_n * 0.38;

        let drive = max(max(corner_seed * 1.45, rim_seed), max(front_spread * 1.32, self_thicken));
        let suppress = 1.0 - clamp(trail * 0.85, 0.0, 0.85);
        frost = min(1.0, frost + dt * regrow * 1.65 * suppress * drive * crystal_mod);
    }

    // 2. Melt wetness & gravity-drip clean trail decay
    wet *= exp(-dt * 1.45);
    trail = max(0.0, trail - dt * (0.085 + regrow * 0.65));

    // 3. Cursor capsule wipe with organic thawing contour
    if (u.u8.y > 0.5) {
        let radius = max(18.0, u.u8.x);
        let d_raw = dist_point_seg(px, u.u7.zw, u.u7.xy);
        if (d_raw < radius * 1.45) {
            let jitter = (vnoise(px * 0.065) - 0.5) * radius * 0.28;
            let d = max(0.0, d_raw + jitter);
            let wipe = 1.0 - smoothstep(radius * 0.28, radius, d);
            let old_frost = frost;
            frost = frost * (1.0 - wipe * 0.94);
            let melted = max(0.0, old_frost - frost);
            let melt_rim = smoothstep(radius * 0.45, radius * 0.88, d)
                * (1.0 - smoothstep(radius * 0.88, radius * 1.15, d))
                * smoothstep(0.05, 0.45, old_frost);
            wet = clamp(wet + melted * 0.85 + melt_rim * 0.35, 0.0, 1.0);
            trail = max(trail, melted * 0.45);
        }
    }

    // 4. Gravity-sliding condensation droplets carve clean transparent glass ribbons
    if (u.u12.w > 0.5 && u.u13_u.x > 0u) {
        let n_drops = min(u.u13_u.x, 32u);
        for (var di = 0u; di < n_drops; di++) {
            let dr = u.drops[di];
            let dp = u.drop_prev[di];
            let rad = max(dr.z, 2.0);
            let pad = rad * 1.35 + 3.0;
            let min_p = min(dp.xy, dr.xy) - vec2<f32>(pad);
            let max_p = max(dp.xy, dr.xy) + vec2<f32>(pad);
            if (px.x >= min_p.x && px.x <= max_p.x && px.y >= min_p.y && px.y <= max_p.y) {
                let d_drop = dist_point_seg(px, dp.xy, dr.xy);
                if (d_drop < rad * 1.18) {
                    let carve = (1.0 - smoothstep(rad * 0.25, rad * 0.95, d_drop)) * clamp(dr.w, 0.0, 1.0);
                    frost = frost * (1.0 - carve * 0.90);
                    trail = max(trail, carve * 0.96);
                    let edge_wet = smoothstep(rad * 0.42, rad * 0.85, d_drop) * (1.0 - smoothstep(rad * 0.85, rad * 1.16, d_drop)) * clamp(dr.w, 0.0, 1.0);
                    wet = clamp(wet + edge_wet * 0.72, 0.0, 1.0);
                }
            }
        }
    }

    return vec4<f32>(frost, wet, trail, 1.0);
}

// ==================== FROST CRYSTALS, SCREEN BLUR & REFRACTION SHADER ====================

@group(1) @binding(0) var frost_mask_tex: texture_2d<f32>;
@group(1) @binding(1) var frost_glow_tex: texture_2d<f32>;
@group(1) @binding(2) var frost_samp: sampler;
@group(1) @binding(3) var frost_desktop_tex: texture_2d<f32>;
@group(1) @binding(4) var frost_blur_tex: texture_2d<f32>;
@group(1) @binding(5) var frost_scene_tex: texture_2d<f32>;
// Static noise baked by fs_frost_bake_crystals / fs_frost_bake_fields (FrostNoise in gpu.rs).
// crystals, fine_needles, d(ice height)/dx, d(ice height)/dy
@group(1) @binding(6) var frost_crystal_noise_tex: texture_2d<f32>;
// frost border warp, condensation border warp, vapor density, bead clusters
@group(1) @binding(7) var frost_field_noise_tex: texture_2d<f32>;

struct DropSample {
    cov: f32,
    spec: f32,
    dark: f32,
    caustic: f32,
    refr_px: vec2<f32>,
};

fn sample_droplet_layer(
    p_px: vec2<f32>,
    cell_px: f32,
    seed: vec2<f32>,
    spawn_thresh: f32,
    r_min: f32,
    r_max: f32,
    teardrop: f32,
    size_scale: f32,
    light_dir: vec3<f32>,
) -> DropSample {
    var out: DropSample;
    out.cov = 0.0;
    out.spec = 0.0;
    out.dark = 0.0;
    out.caustic = 0.0;
    out.refr_px = vec2<f32>(0.0);

    if (size_scale <= 0.05) {
        return out;
    }

    let g_uv = p_px / cell_px;
    let base_id = floor(g_uv);
    let in_cell = fract(g_uv);
    let l2 = normalize(light_dir.xy + vec2<f32>(1e-4, -1e-4));

    for (var oy = -1; oy <= 1; oy++) {
        for (var ox = -1; ox <= 1; ox++) {
            let cid = base_id + vec2<f32>(f32(ox), f32(oy));
            let r0 = hash22(cid + seed);
            if (r0.x <= spawn_thresh) {
                continue;
            }
            let r1 = hash22(cid + seed * 1.73 + vec2<f32>(19.3, 41.7));
            let c_cell = vec2<f32>(f32(ox), f32(oy)) + vec2<f32>(0.14, 0.14) + r1 * 0.72;
            let p_from_c = (in_cell - c_cell) * cell_px;

            let rad = min(mix(r_min, r_max, r0.y) * size_scale, cell_px * 0.45);
            if (rad < 0.75) {
                continue;
            }

            let ny = p_from_c.y / rad;
            let taper = 1.0 - max(-ny, 0.0) * (0.22 * teardrop);
            let y_stretch = select(1.0 + 0.20 * teardrop, 1.0 - 0.06 * teardrop, p_from_c.y > 0.0);
            let wob = 1.0 + (r1.x - 0.5) * 0.14 * clamp(p_from_c.x / rad, -1.0, 1.0);
            let q = vec2<f32>(
                p_from_c.x / max(rad * taper * wob, 0.45),
                p_from_c.y / max(rad * y_stretch, 0.45)
            );
            let dist_n = length(q);
            if (dist_n < 1.0) {
                let h = sqrt(max(0.0, 1.0 - dist_n * dist_n));
                let edge_cov = 1.0 - smoothstep(0.74, 1.0, dist_n);
                let n_vec = normalize(vec3<f32>(q.x * 0.88, q.y * 0.88, max(h, 0.08)));
                let ndotl = max(dot(n_vec, light_dir), 0.0);
                let spec_hi = (pow(max(ndotl, 1e-4), 22.0) * 0.86 + pow(max(ndotl, 1e-4), 5.0) * 0.18) * edge_cov;
                let fresnel_rim = smoothstep(0.56, 0.94, dist_n) * 0.24 * edge_cov;
                let side_proj = dot(q, l2);
                let top_dark = smoothstep(0.34, 0.96, dist_n) * clamp(side_proj, 0.0, 1.0) * 0.28 * edge_cov;
                let bot_caust = smoothstep(0.26, 0.90, dist_n) * (0.26 + 0.74 * clamp(-side_proj, 0.0, 1.0)) * 0.38 * edge_cov;
                let refr = -p_from_c * (0.95 * h * edge_cov);

                out.cov = max(out.cov, edge_cov);
                out.spec = max(out.spec, max(spec_hi, fresnel_rim));
                out.dark = max(out.dark, top_dark);
                out.caustic = max(out.caustic, bot_caust);
                out.refr_px += refr;
            }
        }
    }
    return out;
}

// Voronoi crystal domain search: (d1, edge_dist = d2 - d1, cell_angle_rad, cell_hash)
fn voronoi_crystal(p: vec2<f32>) -> vec4<f32> {
    let i = floor(p);
    let f = fract(p);
    var d1 = 8.0;
    var d2 = 8.0;
    var best_h = vec2<f32>(0.5, 0.5);
    for (var oy = -1; oy <= 1; oy++) {
        for (var ox = -1; ox <= 1; ox++) {
            let g = vec2<f32>(f32(ox), f32(oy));
            let h = hash22(i + g);
            let r = g + vec2<f32>(0.12, 0.12) + h * 0.76 - f;
            let d = length(r);
            if (d < d1) {
                d2 = d1;
                d1 = d;
                best_h = h;
            } else if (d < d2) {
                d2 = d;
            }
        }
    }
    return vec4<f32>(d1, max(d2 - d1, 0.0), best_h.x * 6.2831853, best_h.y);
}

// Voronoi crystal rosette search: returns (star_rosette, fine_crystal, facet_edge, plate_tone)
fn voronoi_star_rosette(p: vec2<f32>, detail: f32) -> vec4<f32> {
    let i = floor(p);
    let f = fract(p);
    var d1 = 8.0;
    var d2 = 8.0;
    var best_r = vec2<f32>(0.0, 0.0);
    var best_h = vec2<f32>(0.5, 0.5);
    for (var oy = -1; oy <= 1; oy++) {
        for (var ox = -1; ox <= 1; ox++) {
            let g = vec2<f32>(f32(ox), f32(oy));
            let h = hash22(i + g);
            let r = g + vec2<f32>(0.14, 0.14) + h * 0.72 - f;
            let d = length(r);
            if (d < d1) {
                d2 = d1;
                d1 = d;
                best_r = r;
                best_h = h;
            } else if (d < d2) {
                d2 = d;
            }
        }
    }
    let edge_d = max(d2 - d1, 0.0);
    let ang = atan2(best_r.y, best_r.x) + best_h.x * 6.2831853;
    // 6-fold radiating primary crystal needles + 12-fold dendritic side barbs sprouting from nucleus
    let arms6 = 0.5 + 0.5 * cos(ang * 6.0);
    let sharp6 = arms6 * arms6 * arms6;
    let arms12 = 0.5 + 0.5 * cos(ang * 12.0 + d1 * 10.5);
    let sharp12 = arms12 * arms12 * arms12;
    let radial_decay = exp(-d1 * 2.15) * (0.65 + 0.35 * best_h.y);
    let chev = exp(-abs(fract(d1 * 6.2 - abs(sin(ang * 3.0)) * 0.45) - 0.5) * 6.5);
    let star_v = clamp((sharp6 * 0.88 + sharp12 * 0.42 * chev) * radial_decay + exp(-d1 * 7.5) * 0.48, 0.0, 1.0);
    let fine_v = clamp((sharp12 * 0.72 + chev * 0.52 * sharp6) * radial_decay * (0.55 + detail * 0.55), 0.0, 1.0);
    let seam = exp(-edge_d * 10.5);
    let plate_tone = mix(0.24, 0.82, best_h.y) * smoothstep(0.0, 0.16, edge_d);
    return vec4<f32>(star_v, fine_v, seam, plate_tone);
}

// Sweeping curved feather-plume frost ferns (inspired by macro window frost photos: curved swept barbs + jagged feathered silhouette)
fn voronoi_fern_field(
    p_px: vec2<f32>,
    edge_angle: f32,
    cell_px: f32,
    detail: f32,
    spawn_thresh: f32,
    seed_off: vec2<f32>,
) -> vec2<f32> {
    let g = p_px / max(cell_px, 16.0);
    let base_i = floor(g);
    let frac_f = fract(g);
    var best_macro = 0.0;
    var best_fine = 0.0;

    for (var oy = -1; oy <= 1; oy++) {
        for (var ox = -1; ox <= 1; ox++) {
            let off = vec2<f32>(f32(ox), f32(oy));
            let cid = base_i + off;
            let h0 = hash22(cid + seed_off);
            if (h0.x < spawn_thresh) {
                continue;
            }
            let h1 = hash22(cid + seed_off * 1.7 + vec2<f32>(37.1, 71.9));
            let center = off + vec2<f32>(0.14, 0.14) + h0 * 0.72;
            let local_r = frac_f - center;
            let d2 = dot(local_r, local_r);
            if (d2 > 1.55) {
                continue;
            }
            // Organic sweeping angle radiating inward from cold frame edges
            let ang = edge_angle + (h1.x - 0.5) * 1.95;
            let q = rot2d(local_r, -ang);

            // Curved overarching fern rachis (sweeps gently into an S/C arc like real glass ferns)
            let arc_k = (h1.y - 0.5) * 0.58;
            let curve = arc_k * q.x * q.x + 0.065 * sin(q.x * 4.4 + h0.y * 6.28);
            let v_rel = q.y + curve;
            let v_dist = abs(v_rel);
            let side_s = select(-1.0, 1.0, v_rel >= 0.0);

            // Asymmetric plume: fuller toward base (q.x < 0), tapering cleanly to pointed feathery tip (q.x > 0)
            let u_norm = clamp((q.x + 0.85) / 1.75, 0.0, 1.0);
            let tip_taper = sin(u_norm * 3.14159265) * mix(1.12, 0.42, u_norm);
            // Jagged individual feather-tip lengths along outer margin (eliminates artificial smooth oval silhouette!)
            let tip_jag = (vnoise(vec2<f32>(q.x * 9.5 + h0.x * 23.0, side_s * 2.5 + h1.y * 19.0)) - 0.5) * 0.24;
            let max_w = max(0.08, tip_taper * (0.58 + 0.22 * h0.y) + tip_jag * tip_taper);
            let edge_env = (1.0 - smoothstep(max_w * 0.52, max_w, v_dist))
                * smoothstep(-0.96, -0.58, q.x)
                * (1.0 - smoothstep(0.55, 0.96, q.x));
            if (edge_env <= 0.004) {
                continue;
            }

            // Bold raised crystalline spine
            let spine = exp(-v_dist * (21.0 / max(tip_taper, 0.22))) * smoothstep(-0.92, -0.45, q.x) * (1.0 - smoothstep(0.62, 0.95, q.x));

            // Curved swept side-barbs: needles sweep forward and curl outward as v_dist grows!
            let curl_bend = v_dist * v_dist * (8.5 + 4.5 * h1.y);
            let chev1 = q.x * 6.2 - v_dist * 7.8 - curl_bend + h0.y * 5.0;
            let b1 = abs(fract(chev1) - 0.5);
            let needle_body = exp(-b1 * 5.8) * smoothstep(max_w, 0.015, v_dist);

            // Secondary feathery micro-pinnae branching off the primary needles
            let chev2 = q.x * 14.5 - v_dist * 17.5 - curl_bend * 1.45 + h1.x * 7.0;
            let b2 = abs(fract(chev2) - 0.5);
            let micro_barbs = exp(-b2 * 7.0) * smoothstep(max_w * 0.92, 0.01, v_dist) * (0.45 + detail * 0.55);

            // Subtle hollow glass grooves between needles give dramatic 3D embossed relief
            let tone = 0.72 + 0.28 * h0.y;
            let m_v = clamp((max(spine * 0.98, needle_body * 0.90) + micro_barbs * 0.24) * edge_env * tone, 0.0, 1.0);
            let f_v = clamp((micro_barbs * 0.76 + needle_body * 0.56 + spine * 0.45) * edge_env * tone, 0.0, 1.0);
            best_macro = max(best_macro, m_v);
            best_fine = max(best_fine, f_v);
        }
    }
    return vec2<f32>(best_macro, best_fine);
}

// Sculpted slashing crystalline ice-blade fans & glassy clear negative-space pockets (Photo 1 style!)
fn voronoi_ice_blades(p_px: vec2<f32>, edge_angle: f32, cell_px: f32, detail: f32, seed_off: vec2<f32>) -> vec2<f32> {
    let g = p_px / max(cell_px, 18.0);
    let base_i = floor(g);
    let frac_f = fract(g);
    var best_h = 0.0;
    var best_f = 0.0;

    for (var oy = -1; oy <= 1; oy++) {
        for (var ox = -1; ox <= 1; ox++) {
            let off = vec2<f32>(f32(ox), f32(oy));
            let cid = base_i + off;
            let h0 = hash22(cid + seed_off);
            if (h0.x < 0.24) {
                continue;
            }
            let h1 = hash22(cid + seed_off * 2.1 + vec2<f32>(19.7, 53.3));
            let center = off + vec2<f32>(0.15, 0.15) + h0 * 0.70;
            let local_r = frac_f - center;
            let d2 = dot(local_r, local_r);
            if (d2 > 1.65) {
                continue;
            }
            // Intersecting crystal fracture directions (quantized loosely around 30/60 deg + edge angle)
            let q_step = floor(h1.x * 6.0) * 0.5235988;
            let ang = edge_angle * 0.55 + q_step + (h1.y - 0.5) * 0.45;
            let q = rot2d(local_r, -ang);

            // Sweeping fan of sharp crystalline blades radiating from one end of the sheaf
            let fan_origin = vec2<f32>(q.x + 0.65, q.y + 0.18 * (h0.y - 0.5) * q.x * q.x);
            let fan_r = length(fan_origin);
            let fan_a = atan2(fan_origin.y, max(fan_origin.x, 0.04));
            let fan_spread = 0.44 + 0.28 * h0.y;
            let in_fan = (1.0 - smoothstep(fan_spread * 0.58, fan_spread, abs(fan_a)))
                * smoothstep(0.06, 0.28, fan_r)
                * (1.0 - smoothstep(0.75, 1.38, fan_r));
            if (in_fan <= 0.004) {
                continue;
            }

            // Sharp parallel crystal blade grooves + stepped glossy facets
            let blade_freq = 14.0 + floor(h1.y * 10.0);
            let blade_ph = fan_a * blade_freq + h0.y * 6.28;
            let rib_d = abs(fract(blade_ph) - 0.5);
            // Jagged dagger blade lengths per individual flute
            let blade_id = floor(blade_ph);
            let blade_len = 0.68 + 0.62 * hash21(vec2<f32>(blade_id, h0.x * 91.0));
            let blade_tip = 1.0 - smoothstep(blade_len * 0.62, blade_len, fan_r);

            // Sharp triangular crystal ridge cross-section (gives razor-clean 3D glass bevels!)
            let tri_ridge = clamp(1.0 - rib_d * 2.0, 0.0, 1.0);
            let sharp_crest = exp(-rib_d * (9.5 + detail * 5.0));
            // Fine cross-striations along each crystal blade (as seen inside Photo 1's blades)
            let cross_str = 0.72 + 0.28 * exp(-abs(fract(fan_r * 16.0 - rib_d * 1.4) - 0.5) * 6.0);

            let h_val = clamp((tri_ridge * 0.72 + sharp_crest * 0.38) * cross_str * in_fan * blade_tip, 0.0, 1.0);
            let f_val = clamp((sharp_crest * 0.85 + tri_ridge * 0.30) * cross_str * in_fan * blade_tip, 0.0, 1.0);
            best_h = max(best_h, h_val);
            best_f = max(best_f, f_val);
        }
    }
    return vec2<f32>(best_h, best_f);
}

// Delicate razor-thin diagonal crystalline ice scratches / hairline needles (Antigravity corner-frost style)
fn frost_hairline_scratches(
    p_px: vec2<f32>,
    base_angle: f32,
    cell_px: f32,
    detail: f32,
    seed_off: vec2<f32>,
) -> f32 {
    let g = p_px / max(cell_px, 16.0);
    let base_i = floor(g);
    let frac_f = fract(g);
    var best = 0.0;

    for (var oy = -1; oy <= 1; oy++) {
        for (var ox = -1; ox <= 1; ox++) {
            let off = vec2<f32>(f32(ox), f32(oy));
            let cid = base_i + off;
            let h0 = hash22(cid + seed_off);
            if (h0.x < 0.28) {
                continue;
            }
            let h1 = hash22(cid + seed_off * 1.93 + vec2<f32>(29.4, 67.1));
            let center = off + vec2<f32>(0.12, 0.12) + h0 * 0.76;
            let local_r = frac_f - center;
            if (dot(local_r, local_r) > 1.85) {
                continue;
            }
            let ang = base_angle + (h1.x - 0.5) * 1.15;
            let q = rot2d(local_r, -ang);
            let bend = (h1.y - 0.5) * 0.18 * q.x * q.x;
            let half_len = 0.48 + h0.y * 0.68;
            let ax = abs(q.x);
            if (ax > half_len) {
                continue;
            }
            let len_fade = 1.0 - smoothstep(half_len * 0.35, half_len, ax);
            let dist_line_px = abs(q.y + bend) * cell_px;
            let half_w = mix(1.05, 1.95, h1.y) * (1.0 - (ax / max(half_len, 0.1)) * 0.45);
            let line_v = exp(-dist_line_px / max(half_w * (0.85 - detail * 0.20), 0.42));
            let brightness = (0.45 + 0.55 * h0.x) * (0.65 + 0.35 * detail);
            best = max(best, line_v * len_fade * brightness);
        }
    }
    return clamp(best, 0.0, 1.0);
}

fn eval_frost_pattern(p_px: vec2<f32>, uv: vec2<f32>, detail: f32, scale_k: f32, pattern: u32) -> vec2<f32> {
    let sc = clamp(scale_k, 0.50, 2.0);
    if (pattern == 4u) {
        // CornerDust (Antigravity-inspired): silky corner frost veil + ultra-fine powdery micro-specks
        // + delicate crisscrossing diagonal hairline ice scratches feathering cleanly into clear center.
        let p_s = p_px / sc;
        let corner_vec = vec2<f32>(
            select(1.0, -1.0, uv.x > 0.5),
            select(1.0, -1.0, uv.y > 0.5)
        );
        let corner_ang = atan2(corner_vec.y, corner_vec.x);

        let warp = (vec2<f32>(fbm4(p_s * 0.0075), fbm4(p_s * 0.0075 + vec2<f32>(7.3, 4.1))) - vec2<f32>(0.5)) * 22.0;
        let cloud_a = fbm4((p_s + warp) * 0.015);
        let cloud_b = fbm4((p_s - warp * 0.55) * 0.038 + vec2<f32>(19.2, 5.8));
        let powder_cloud = clamp(cloud_a * 0.62 + cloud_b * 0.48, 0.0, 1.0);

        // Ultra-fine frosty dust / snow-powder stipple (1.3..2.6 px micro-grains, zero coarse beads)
        let dust_cell = floor(p_s * 0.72);
        let dust_h = hash21(dust_cell);
        let dust_sub = length(fract(p_s * 0.72) - vec2<f32>(0.5));
        let micro_pin = smoothstep(0.74, 0.985, dust_h) * (1.0 - smoothstep(0.18, 0.48, dust_sub));

        let v_tiny = voronoi_crystal((p_s + warp * 0.14) / 3.4);
        let tiny_crystal = (1.0 - smoothstep(0.05, 0.28, v_tiny.x)) * smoothstep(0.56, 0.96, v_tiny.w);

        let velvet_grain = vnoise(p_s * 0.55) * (0.40 + 0.60 * powder_cloud);
        let soft_veil = smoothstep(0.24, 0.84, powder_cloud) * 0.72 + velvet_grain * 0.34;
        let powder_specks = clamp(max(micro_pin * 0.95, tiny_crystal * 0.82) * (0.42 + 0.58 * powder_cloud), 0.0, 1.0);

        // Crisscrossing razor-thin diagonal hairline ice scratches & fine corner rays
        let sc_long = frost_hairline_scratches(p_s + warp * 0.22, corner_ang, 118.0, detail, vec2<f32>(3.1, 8.7));
        let sc_mid = frost_hairline_scratches(p_s + warp * 0.14, corner_ang + 0.54, 66.0, detail, vec2<f32>(27.5, 11.3));
        let sc_fine = frost_hairline_scratches(p_s, corner_ang - 0.60, 36.0, detail, vec2<f32>(51.9, 43.2));
        let scratches = clamp(max(sc_long, max(sc_mid * 0.88, sc_fine * 0.74)), 0.0, 1.0);

        let rime_wisp = ridged_frost((p_s + warp * 0.48) * 0.022) * powder_cloud * 0.48;
        let macro_c = clamp(soft_veil * 0.68 + rime_wisp + scratches * 0.52 + powder_specks * 0.28, 0.0, 1.0);
        let fine_c = clamp(max(scratches * 0.98, powder_specks * (0.72 + 0.28 * detail)) * 0.88 + velvet_grain * 0.26, 0.0, 1.0);
        return vec2<f32>(macro_c, fine_c);
    }

    if (pattern == 3u) {
        // ClassicMarble: soft wispy organic ridged frost
        let q = p_px * ((0.018 + detail * 0.010) / sc);
        let dom = vec2<f32>(fbm4(q * 0.7), fbm4(q * 0.7 + vec2<f32>(5.2, 1.3)));
        let crystals = clamp(ridged_frost(q + dom * 2.1), 0.0, 1.0);
        let fine_needles = clamp(ridged_frost(p_px * (0.075 / sc) + dom * 3.0), 0.0, 1.0);
        return vec2<f32>(crystals, fine_needles);
    }

    let in_dir = vec2<f32>(0.5, 0.5) - uv;
    let edge_angle = atan2(in_dir.y, in_dir.x);

    if (pattern == 1u) {
        // IceNeedles (Photo 1): slashing crystalline ice-blade fans + clear smooth glass gaps + fine crystal facets
        let warp = (vec2<f32>(fbm4(p_px * (0.005 / sc)), fbm4(p_px * (0.005 / sc) + vec2<f32>(5.7, 2.3))) - vec2<f32>(0.5)) * (16.0 * sc);
        let b_hero = voronoi_ice_blades(p_px + warp, edge_angle, 148.0 * sc, detail, vec2<f32>(1.3, 4.7));
        let b_mid = voronoi_ice_blades(p_px + warp * 0.6 + vec2<f32>(63.0, 39.0), edge_angle + 0.85, 76.0 * sc, detail, vec2<f32>(29.1, 13.7));
        let b_fine = voronoi_ice_blades(p_px + warp * 0.3 + vec2<f32>(17.0, 81.0), edge_angle - 0.70, 38.0 * sc, detail, vec2<f32>(53.4, 7.9));

        let macro_c = clamp(max(b_hero.x, max(b_mid.x * 0.88, b_fine.x * 0.65)), 0.0, 1.0);
        let fine_c = clamp(max(b_hero.y, max(b_mid.y * 0.90, b_fine.y * 0.75)), 0.0, 1.0);
        return vec2<f32>(macro_c, fine_c);
    }

    if (pattern == 2u) {
        // HoarCrust (Photo 3): velvety micro-crystalline hoarfrost blanket with overlapping 6-pointed micro-stars & shadowed rime ridges
        let warp = (vec2<f32>(fbm4(p_px * (0.010 / sc)), fbm4(p_px * (0.010 / sc) + vec2<f32>(4.1, 8.9))) - vec2<f32>(0.5)) * (14.0 * sc);
        let r_mid = voronoi_star_rosette((p_px + warp) / (44.0 * sc), detail);
        let r_fine = voronoi_star_rosette((p_px + warp * 0.55) / (20.0 * sc) + vec2<f32>(13.7, 29.1), detail);
        let vf = voronoi_crystal((p_px + warp * 0.4) / (9.5 * sc) + vec2<f32>(19.4, 3.7));
        let grain = clamp((1.0 - smoothstep(0.05, 0.76, vf.x)) * (0.45 + vf.w * 0.55), 0.0, 1.0);
        let valley_mod = 0.55 + 0.50 * fbm4(p_px * (0.014 / sc));
        let rime = ridged_frost((p_px + warp * 0.35) * (0.11 / sc)) * (0.45 + detail * 0.55);

        let macro_c = clamp((max(r_mid.x * 0.88, r_fine.x * 0.92) * 0.78 + grain * 0.36 + r_mid.z * 0.22) * valley_mod, 0.0, 1.0);
        let fine_c = clamp(max(r_mid.y, r_fine.y) * 0.68 + grain * 0.48 + rime * 0.45, 0.0, 1.0);
        return vec2<f32>(macro_c, fine_c);
    }

    // 0u = FernCrystals (Photos 2 & 4): 3-tier sweeping feathery frost fern plumes with clear negative space
    let w_freq = 0.0052 / sc;
    let warp = (vec2<f32>(fbm4(p_px * w_freq), fbm4(p_px * w_freq + vec2<f32>(6.3, 2.7))) - vec2<f32>(0.5)) * (20.0 * sc);
    let f_hero = voronoi_fern_field(p_px + warp, edge_angle, 138.0 * sc, detail, 0.26, vec2<f32>(3.1, 7.7));
    let f_mid = voronoi_fern_field(p_px + warp * 0.62 + vec2<f32>(53.0, 31.0), edge_angle + 0.65, 72.0 * sc, detail, 0.22, vec2<f32>(19.3, 41.1));
    let f_fine = voronoi_fern_field(p_px + warp * 0.35 + vec2<f32>(19.0, 67.0), edge_angle - 0.58, 36.0 * sc, detail, 0.30, vec2<f32>(71.9, 13.3));
    let hoar_micro = ridged_frost(p_px * (0.095 / sc) + warp * 0.025) * (0.28 + detail * 0.45);

    let macro_c = clamp(max(f_hero.x, max(f_mid.x * 0.90, f_fine.x * 0.68)) + hoar_micro * 0.14, 0.0, 1.0);
    let fine_c = clamp(max(f_hero.y, max(f_mid.y * 0.92, f_fine.y * 0.78)) * 0.84 + hoar_micro * 0.38, 0.0, 1.0);
    return vec2<f32>(macro_c, fine_c);
}

// The ice and vapor patterns depend only on pixel position, crystal detail, scale and pattern,
// so they are baked once per change instead of recomputed every frame.
// The crystal bake evaluates the pattern three times (value + two neighbours for the
// gradient). Compiling all four pattern branches three times took FXC over 6 s at startup,
// so each pattern gets its own pipeline with this constant (see FROST_BAKE_PATTERNS in gpu.rs).
override FROST_BAKE_PATTERN: u32 = 0u;

@fragment
fn fs_frost_bake_crystals(in: QuadOut) -> @location(0) vec4<f32> {
    let res = max(u.u0.xy, vec2<f32>(1.0));
    let p_px = in.uv * res;
    let frost_detail = clamp(u.u6.z, 0.1, 1.5);
    let frost_pattern = FROST_BAKE_PATTERN;
    let frost_scale = clamp(u.u23.y, 0.50, 2.0);

    let c0 = eval_frost_pattern(p_px, in.uv, frost_detail, frost_scale, frost_pattern);
    let step_px = 1.6;
    let cx = eval_frost_pattern(p_px + vec2<f32>(step_px, 0.0), (p_px + vec2<f32>(step_px, 0.0)) / res, frost_detail, frost_scale, frost_pattern);
    let cy = eval_frost_pattern(p_px + vec2<f32>(0.0, step_px), (p_px + vec2<f32>(0.0, step_px)) / res, frost_detail, frost_scale, frost_pattern);

    let f_c = c0.x * 0.66 + c0.y * 0.44;
    let f_x = cx.x * 0.66 + cx.y * 0.44;
    let f_y = cy.x * 0.66 + cy.y * 0.44;
    return vec4<f32>(c0.x, c0.y, f_x - f_c, f_y - f_c);
}

@fragment
fn fs_frost_bake_fields(in: QuadOut) -> @location(0) vec4<f32> {
    let p_px = in.uv * u.u0.xy;
    return vec4<f32>(
        fbm4(p_px * 0.0055),
        fbm4(p_px * 0.0046 + vec2<f32>(3.7, 9.1)),
        fbm4(p_px * 0.009),
        fbm4(p_px * 0.0045 + vec2<f32>(3.1, 7.4)),
    );
}

@fragment
fn fs_frost_render(in: QuadOut) -> @location(0) vec4<f32> {
    let mode = u.u9_u.y;
    if (mode == 0u) {
        discard;
    }

    let frost_on = (mode == 1u) || (mode == 3u);
    let cond_on = (mode == 2u) || (mode == 3u);

    let mask_val = textureSampleLevel(frost_mask_tex, frost_samp, in.uv, 0.0);
    let mask_frost = mask_val.r;
    let mask_wet = mask_val.g;
    let mask_trail = mask_val.b;

    // Independent vignette envelopes for icy crystals (frost_width) vs humid steam (cond_width)
    let res = max(u.u0.xy, vec2<f32>(1.0));
    let inv_screen = 1.0 / res;
    let aspect = res.x / res.y;
    let edge_x = min(in.uv.x, 1.0 - in.uv.x) * aspect;
    let edge_y = min(in.uv.y, 1.0 - in.uv.y);
    let min_edge = min(edge_x, edge_y);
    let corner_dist = length(min(in.uv, 1.0 - in.uv) * vec2<f32>(aspect, 1.0));
    let p_px = in.uv * res;

    let noise_fields = textureSampleLevel(frost_field_noise_tex, frost_samp, in.uv, 0.0);

    let frost_pattern = u32(u.u23.x + 0.5);
    var frost_env = 0.0;
    if (frost_on) {
        let fw = max(0.005, u.u6.x);
        if (frost_pattern == 4u) {
            // Antigravity-style corner-anchored envelope: expressive feathery corner wedges
            // tapering to an ultra-delicate rim along straight edges, creeping inward on deep freeze.
            let warp_c = (noise_fields.r - 0.5) * fw * 0.70 + (noise_fields.b - 0.5) * fw * 0.26;
            let c_wedge = 1.0 - smoothstep(fw * 0.05, fw * 2.15 + warp_c, corner_dist);
            let e_rim = (1.0 - smoothstep(fw * 0.015, fw * 0.40 + warp_c * 0.42, min_edge)) * 0.46;
            let deep_k = smoothstep(0.26, 0.50, fw);
            let e_deep = (1.0 - smoothstep(fw * 0.08, fw * 1.12 + warp_c * 0.72, min_edge)) * deep_k;
            frost_env = clamp(max(c_wedge, max(e_rim, e_deep)), 0.0, 1.0);
        } else {
            let warp_f = (noise_fields.r - 0.5) * fw * 0.55;
            let f_border = 1.0 - smoothstep(fw * 0.12, fw * 1.15 + warp_f, min_edge);
            let f_corner = (1.0 - smoothstep(fw * 0.20, fw * 1.65 + warp_f, corner_dist)) * 0.85;
            frost_env = clamp(max(f_border, f_corner), 0.0, 1.0);
        }
    }

    var cond_env = 0.0;
    if (cond_on) {
        let cw = max(0.005, u.u14.x);
        let warp_c = (noise_fields.g - 0.5) * cw * 0.56;
        let c_border = 1.0 - smoothstep(cw * 0.08, cw * 1.15 + warp_c, min_edge);
        let c_corner = (1.0 - smoothstep(cw * 0.14, cw * 1.58 + warp_c, corner_dist)) * 0.88;
        cond_env = clamp(max(c_border, c_corner), 0.0, 1.0);
    }

    let active_env = max(frost_env, cond_env);
    let drips_active = cond_on && (u.u12.w > 0.5) && (u.u13_u.x > 0u);
    if ((active_env <= 0.005 || mask_frost <= 0.002) && mask_wet <= 0.02 && mask_trail <= 0.02) {
        if (!drips_active) {
            discard;
        }
        var near_drop = false;
        let n_d_chk = min(u.u13_u.x, 32u);
        for (var di = 0u; di < n_d_chk; di++) {
            let dr = u.drops[di];
            if (dr.w > 0.02 && abs(p_px.x - dr.x) < dr.z * 1.45 && abs(p_px.y - dr.y) < dr.z * 1.95) {
                near_drop = true;
                break;
            }
        }
        if (!near_drop) {
            discard;
        }
    }

    let frost_op = select(0.0, clamp(u.u6.y, 0.0, 1.0), frost_on);
    let frost_light_r = max(u.u6.w, 0.0);
    let frost_blur_s = select(0.0, max(u.u10.x, 0.0), frost_on);
    let frost_refr_s = select(0.0, max(u.u10.y, 0.0), frost_on);
    let prism_strength = select(0.0, max(u.u12.x, 0.0), frost_on);
    let frost_blend = u32(u.u25.z + 0.5);

    let cond_op = select(0.0, clamp(u.u14.y, 0.0, 1.0), cond_on);
    let cond_blur_s = select(0.0, max(u.u14.z, 0.0), cond_on);
    let cond_refr_s = select(0.0, max(u.u14.w, 0.0), cond_on);
    let cond_beads_s = select(0.0, clamp(u.u15.x, 0.0, 1.5), cond_on);
    let cond_light_r = max(u.u15.y, 0.0);
    let cond_style = u32(u.u23.z + 0.5);
    let cond_drop_scale = clamp(u.u23.w, 0.45, 1.80);
    let cond_glare_s = select(0.0, clamp(u.u25.y, 0.0, 1.50), cond_on);

    let desktop_ready = (u.u9_u.w & 2u) != 0u;
    let blur_any = frost_blur_s > 0.005 || cond_blur_s > 0.005;
    let refr_any = frost_refr_s > 0.005 || cond_refr_s > 0.005;
    let use_optical = desktop_ready && (blur_any || refr_any);

    // Local directional scene light (bulbs + screen highlights + optional cursor flashlight)
    let glow_sample = textureSampleLevel(frost_glow_tex, frost_samp, in.uv, 0.0);
    let duv_g = vec2<f32>(20.0, 20.0) * inv_screen;
    let gl_r_n = textureSampleLevel(frost_glow_tex, frost_samp, clamp(in.uv + vec2<f32>(duv_g.x, 0.0), vec2<f32>(0.0), vec2<f32>(1.0)), 0.0).a;
    let gl_l_n = textureSampleLevel(frost_glow_tex, frost_samp, clamp(in.uv - vec2<f32>(duv_g.x, 0.0), vec2<f32>(0.0), vec2<f32>(1.0)), 0.0).a;
    let gl_d_n = textureSampleLevel(frost_glow_tex, frost_samp, clamp(in.uv + vec2<f32>(0.0, duv_g.y), vec2<f32>(0.0), vec2<f32>(1.0)), 0.0).a;
    let gl_u_n = textureSampleLevel(frost_glow_tex, frost_samp, clamp(in.uv - vec2<f32>(0.0, duv_g.y), vec2<f32>(0.0), vec2<f32>(1.0)), 0.0).a;
    var light_vec2 = vec2<f32>(gl_r_n - gl_l_n, gl_d_n - gl_u_n) * 3.8;

    var desktop_luma = 0.25;
    var dt_rgb_local = vec3<f32>(0.25);
    if (desktop_ready) {
        dt_rgb_local = clamp(textureSampleLevel(frost_desktop_tex, frost_samp, in.uv, 0.0).rgb, vec3<f32>(0.0), vec3<f32>(1.0));
        desktop_luma = dot(dt_rgb_local, vec3<f32>(0.2126, 0.7152, 0.0722));
    }
    let cursor_light_on = (u.u9_u.w & 256u) != 0u;
    var cursor_glare_e = 0.0;
    if (cursor_light_on) {
        let to_cur = u.u7.xy - p_px;
        let cur_dist = length(to_cur);
        let cur_r = max(u.u18.y, 60.0);
        let cur_str = clamp(u.u18.z, 0.0, 1.5);
        if (cur_dist < cur_r * 1.65 && cur_str > 0.01) {
            let fall = exp(-(cur_dist / cur_r) * (cur_dist / cur_r) * 1.9);
            cursor_glare_e = fall * cur_str * 0.90;
            light_vec2 += (to_cur / max(cur_dist, 4.0)) * (fall * cur_str * 1.45);
        }
    }

    let sky_dir = vec3<f32>(-0.36, -0.62, 0.69);
    let dyn_len = length(light_vec2);
    let glass_light_dir = normalize(mix(sky_dir, normalize(vec3<f32>(light_vec2, 0.68)), clamp(dyn_len * 0.85, 0.0, 0.82)));
    let local_light_e = clamp(glow_sample.a * 1.35 + desktop_luma * 0.72 + cursor_glare_e + select(0.0, 0.25, (u.u9_u.w & 1u) != 0u), 0.15, 2.4);

    let glow_norm_rgb = select(vec3<f32>(0.92, 0.96, 1.0), clamp(glow_sample.rgb / max(glow_sample.a, 0.05), vec3<f32>(0.0), vec3<f32>(1.0)), glow_sample.a > 0.02);
    let glare_color_mix = clamp(
        mix(
            mix(vec3<f32>(0.94, 0.97, 1.0), dt_rgb_local, select(0.0, 0.55, desktop_ready)),
            glow_norm_rgb,
            clamp(glow_sample.a * 1.85, 0.0, 0.92)
        ) + vec3<f32>(1.0, 0.95, 0.84) * (cursor_glare_e * 0.35),
        vec3<f32>(0.15),
        vec3<f32>(1.0)
    );
    let glare_energy = clamp(glow_sample.a * 1.45 + max(desktop_luma - 0.35, 0.0) * 0.95 + cursor_glare_e * 1.15, 0.0, 2.0);

    var crystal_alpha = 0.0;
    var ice_ridge_val = 0.0;
    var ice_relief_spec = 0.0;
    var ice_relief_dark = 0.0;
    var ice_crevice_ao = 0.0;
    var vapor_alpha = 0.0;
    var vapor_blur_w = 0.0;
    var drop_cov = 0.0;
    var drop_spec_acc = 0.0;
    var drop_dark = 0.0;
    var drop_caustic = 0.0;
    var dyn_drop_cov = 0.0;
    var thaw_sheen = 0.0;
    var crystal_refr_px = vec2<f32>(0.0);
    var drop_refr_px = vec2<f32>(0.0);
    var ice_rgb = vec3<f32>(0.84, 0.93, 1.0);
    var vapor_rgb = vec3<f32>(0.88, 0.94, 1.0);
    var sparkle = 0.0;
    var prism_rgb = vec3<f32>(0.0);
    var wet_glare_rgb = vec3<f32>(0.0);

    // A. Realistic Crystallized Glass Frost + Dual-Side 3D Bevel Relief + Crystalline Refraction
    if (frost_on && frost_env > 0.003) {
        let crystal_noise = textureSampleLevel(frost_crystal_noise_tex, frost_samp, in.uv, 0.0);
        let crystals = clamp(crystal_noise.r, 0.0, 1.0);
        let fine_needles = clamp(crystal_noise.g, 0.0, 1.0);

        // Drive crystallization threshold by live mask growth so frost emerges tip-first along
        // crystals and scratches rather than popping in as a flat alpha veil.
        let mask_grow = smoothstep(0.0, 0.92, mask_frost);
        let live_env = frost_env * mask_grow;
        let growth_threshold = clamp(1.0 - live_env * 1.15, 0.02, 0.95);
        let edge_soft = select(select(0.18, 0.34, frost_pattern == 3u), 0.42, frost_pattern == 4u);
        let crystal_mask = smoothstep(growth_threshold, growth_threshold + edge_soft, crystals * 0.78 + fine_needles * 0.34);
        var ice_density = clamp(crystal_mask * (0.45 + live_env * 0.55) * (0.55 + fine_needles * 0.58), 0.0, 1.0);
        if (frost_pattern == 4u) {
            // Preserve crisp powdery specks and hairline scratches along the feathery outer tail
            let outer_dust = smoothstep(0.26, 0.88, fine_needles) * smoothstep(0.03, 0.46, live_env) * 0.58;
            ice_density = clamp(max(ice_density, outer_dust), 0.0, 1.0);
        }
        ice_ridge_val = clamp(fine_needles * 0.72 + crystals * 0.34, 0.0, 1.0);

        // Crisp icy blue-white base for frosted rime peaks
        let ridge_hi = smoothstep(0.42, 0.90, fine_needles);
        ice_rgb = mix(vec3<f32>(0.76, 0.89, 0.99), vec3<f32>(0.985, 0.995, 1.0), clamp(fine_needles * 0.74 + ridge_hi * 0.32, 0.0, 1.0));
        crystal_alpha = ice_density * 0.88 * frost_op;
        let sp_base = clamp(fine_needles * crystals, 0.0, 1.0);
        sparkle += (sp_base * sp_base * sp_base) * live_env * frost_op * 0.72;

        if (ice_density > 0.01 && mask_frost > 0.005 && frost_op > 0.005) {
            let grad_scale = select(1.0, 0.38, frost_pattern == 4u);
            let grad = crystal_noise.ba * grad_scale;
            let grad_len = length(grad);
            let refr_boost = select(1.0, 1.48, frost_blend == 1u);
            if (use_optical && frost_refr_s > 0.005) {
                crystal_refr_px = grad * (52.0 * refr_boost * frost_refr_s * ice_density * mask_frost * clamp(frost_op, 0.15, 1.0));
            }
            if (grad_len > 0.002) {
                // True 3D embossed glass bevel lighting: bright light-facing bevel + dark opposite internal-refraction edge
                let n_ice = normalize(vec3<f32>(-grad.x * 11.5, -grad.y * 11.5, 1.0));
                let slope_m = smoothstep(0.008, 0.14, grad_len);
                let ndotl_pos = max(dot(n_ice, glass_light_dir), 0.0);
                let opp_dir = normalize(vec3<f32>(-glass_light_dir.x, -glass_light_dir.y, 0.22));
                let ndotl_opp = max(dot(n_ice, opp_dir), 0.0);
                let spec_sharp = pow(max(ndotl_pos, 1e-4), 12.0);
                let spec_broad = pow(max(ndotl_pos, 1e-4), 3.0);
                ice_relief_spec = (spec_sharp * 0.95 + spec_broad * 0.32) * slope_m * ice_density * mask_frost * frost_op;
                ice_relief_dark = smoothstep(0.012, 0.16, grad_len) * clamp(0.28 + ndotl_opp * 0.92, 0.0, 1.0) * ice_density * mask_frost * frost_op;
                ice_crevice_ao = smoothstep(0.54, 0.06, crystals) * smoothstep(0.05, 0.34, ice_density) * mask_frost * frost_op;
                sparkle += spec_sharp * slope_m * (0.25 + glare_energy * 0.55) * frost_env * mask_frost * frost_op * 0.42;
            }
            if (prism_strength > 0.01 && grad_len > 0.004) {
                let facet_dir = grad / grad_len;
                let glint_phase = dot(facet_dir, vec2<f32>(0.72, -0.69)) * 9.0 + p_px.x * 0.075 - p_px.y * 0.065 + u.u0.z * 0.75;
                let glint_flash = pow(max(sin(glint_phase), 1e-4), 7.0);
                let rh = clamp(fine_needles * crystals * 1.22, 0.0, 1.0);
                let ridge_hot = pow(max(rh, 1e-4), 2.4);
                let facet_spark = ridge_hot * smoothstep(0.012, 0.13, grad_len) * (0.30 + glint_flash * 1.28);
                let hue_arg = dot(facet_dir, vec2<f32>(2.7, 4.3)) + p_px.x * 0.04 + p_px.y * 0.03 + glow_sample.r * 1.5;
                let irid = clamp(0.55 + 0.45 * cos(hue_arg + vec3<f32>(0.0, 2.094, 4.188)), vec3<f32>(0.15), vec3<f32>(1.0));
                let glint_rgb = mix(vec3<f32>(1.0, 0.99, 0.97), irid, 0.74);
                prism_rgb = glint_rgb * (facet_spark * prism_strength * local_light_e * frost_env * mask_frost * clamp(frost_op * 1.2, 0.15, 1.0) * 0.98);
            }
        }
    }

    // B. Procedural Condensation Styles (DewBeads, FineMist, HeavyStreams, ThawFilm) + Directional Droplets
    if (cond_on && cond_env > 0.003) {
        let vapor_n = noise_fields.b;
        let fog_grain = (vnoise(p_px * 0.42) - 0.5) * 0.05;
        let cond_cluster = noise_fields.a;

        // Per-style condensation tuning: mist density, blur multiplier, bead cell/radius/teardrop
        var mist_base = 0.24;
        var mist_var = 0.30;
        var blur_mul = 1.0;
        var cell_big = 52.0 * cond_drop_scale;
        var cell_fine = 16.0 * cond_drop_scale;
        var r_big_min = 3.0;
        var r_big_max = 8.8;
        var r_fine_min = 1.2;
        var r_fine_max = 3.0;
        var tear_big = 1.0;
        var tear_fine = 0.35;
        var spawn_shift_big = 0.0;
        var spawn_shift_fine = 0.0;
        var bead_vis_mul = 1.0;

        if (cond_style == 1u) {
            // FineMist: velvety satin micro-fog + dense tiny pinpoint dew
            mist_base = 0.34;
            mist_var = 0.32;
            blur_mul = 1.28;
            cell_big = 22.0 * cond_drop_scale;
            cell_fine = 10.5 * cond_drop_scale;
            r_big_min = 1.4;
            r_big_max = 3.2;
            r_fine_min = 0.85;
            r_fine_max = 1.85;
            tear_big = 0.18;
            tear_fine = 0.10;
            spawn_shift_big = -0.10;
            spawn_shift_fine = -0.14;
            bead_vis_mul = 0.82;
        } else if (cond_style == 2u) {
            // HeavyStreams: thinner fog between bold heavy sagging teardrop clusters
            mist_base = 0.17;
            mist_var = 0.24;
            blur_mul = 0.84;
            cell_big = 62.0 * cond_drop_scale;
            cell_fine = 20.0 * cond_drop_scale;
            r_big_min = 4.6;
            r_big_max = 12.2;
            r_fine_min = 1.6;
            r_fine_max = 4.0;
            tear_big = 1.55;
            tear_fine = 0.65;
            spawn_shift_big = -0.09;
            spawn_shift_fine = 0.04;
            bead_vis_mul = 1.18;
        } else if (cond_style == 3u) {
            // ThawFilm: glossy undulating wet water sheet + broad pooling glare + sparse wide flat beads
            mist_base = 0.14;
            mist_var = 0.20;
            blur_mul = 0.68;
            cell_big = 68.0 * cond_drop_scale;
            cell_fine = 26.0 * cond_drop_scale;
            r_big_min = 4.0;
            r_big_max = 10.5;
            r_fine_min = 1.5;
            r_fine_max = 3.4;
            tear_big = 0.85;
            tear_fine = 0.25;
            spawn_shift_big = 0.08;
            spawn_shift_fine = 0.12;
            bead_vis_mul = 0.74;

            // Undulating wet sheet puddles with specular normal ripples
            let p_sheet = p_px * 0.024;
            let sh_c = fbm4(p_sheet + vec2<f32>(0.0, -u.u0.z * 0.04));
            let sh_x = fbm4(p_sheet + vec2<f32>(0.08, -u.u0.z * 0.04));
            let sh_y = fbm4(p_sheet + vec2<f32>(0.0, 0.08 - u.u0.z * 0.04));
            let sheet_grad = vec2<f32>(sh_x - sh_c, sh_y - sh_c);
            let puddle_m = smoothstep(0.32, 0.72, sh_c + cond_env * 0.18) * cond_env * mask_frost;
            let n_sheet = normalize(vec3<f32>(-sheet_grad.x * 16.0, -sheet_grad.y * 16.0, 1.0));
            let sh_spec = pow(max(dot(n_sheet, glass_light_dir), 1e-4), 16.0);
            thaw_sheen = puddle_m * (0.22 + sh_spec * 1.15) * clamp(cond_op * 1.25, 0.15, 1.0);
            if (use_optical && cond_refr_s > 0.005) {
                drop_refr_px += sheet_grad * (220.0 * cond_refr_s * puddle_m * clamp(cond_op * 1.2, 0.2, 1.0));
            }
        }

        let mist_alpha = cond_env * clamp(mist_base + vapor_n * mist_var + fog_grain, 0.06, 0.70);

        var bead_cov = 0.0;
        var bead_spec = 0.0;
        var bead_dark = 0.0;
        var bead_caustic = 0.0;
        if (cond_beads_s > 0.04 && (cond_op > 0.005 || cond_refr_s > 0.005 || cond_glare_s > 0.01)) {
            let bead_env = smoothstep(0.16, 0.72, cond_env)
                * smoothstep(0.24, 0.68, cond_cluster + cond_env * 0.30);
            let spawn_t_big = clamp(0.84 - cond_beads_s * 0.22 + spawn_shift_big, 0.34, 0.96);
            let spawn_t_fine = clamp(0.84 - cond_beads_s * 0.22 + spawn_shift_fine, 0.34, 0.96);
            let bead_scale = clamp((0.45 + cond_beads_s * 0.50) * cond_drop_scale, 0.25, 1.65);

            let d_big = sample_droplet_layer(
                p_px,
                max(cell_big, 12.0),
                vec2<f32>(11.3, 47.9),
                spawn_t_big,
                r_big_min,
                r_big_max,
                tear_big,
                mix(0.62, 1.05, bead_env) * step(0.05, bead_env) * bead_scale,
                glass_light_dir,
            );
            let d_fine = sample_droplet_layer(
                p_px,
                max(cell_fine, 7.5),
                vec2<f32>(91.7, 13.1),
                spawn_t_fine,
                r_fine_min,
                r_fine_max,
                tear_fine,
                smoothstep(0.14, 0.58, cond_env) * bead_scale,
                glass_light_dir,
            );

            let bead_vis = clamp(cond_beads_s * bead_vis_mul * mix(0.28, 0.80, cond_op), 0.0, 1.0);
            bead_cov = clamp(max(d_big.cov, d_fine.cov) * cond_env * bead_vis, 0.0, 1.0);
            bead_spec = max(d_big.spec, d_fine.spec) * cond_env * bead_vis;
            bead_dark = max(d_big.dark, d_fine.dark * 0.70) * cond_env * bead_vis;
            bead_caustic = max(d_big.caustic, d_fine.caustic * 0.75) * cond_env * bead_vis;

            if (use_optical && cond_refr_s > 0.005) {
                let r_scale = cond_refr_s * cond_env * mask_frost * clamp(cond_beads_s * bead_vis_mul * mix(0.35, 1.15, cond_op), 0.0, 1.25);
                drop_refr_px += (d_big.refr_px + d_fine.refr_px * 0.85) * r_scale;
            }
        }

        drop_cov = bead_cov;
        drop_spec_acc = bead_spec;
        drop_dark = bead_dark;
        drop_caustic = bead_caustic;

        let trail_clear = smoothstep(0.04, 0.68, mask_trail);
        vapor_alpha = mist_alpha * cond_op * (1.0 - drop_cov * 0.42) * (1.0 - trail_clear * 0.88);
        vapor_blur_w = cond_env * (0.68 + vapor_n * 0.45) * blur_mul * (1.0 - trail_clear * 0.88);
        vapor_rgb = mix(vec3<f32>(0.84, 0.90, 0.98), vec3<f32>(0.94, 0.97, 1.0), vapor_n);
    }

    // C. Heavy Gravity-Sliding Condensation Teardrops + Directional Glare & Crisp Track Refraction
    if (drips_active) {
        let l2 = normalize(glass_light_dir.xy + vec2<f32>(1e-4, -1e-4));
        let n_drops = min(u.u13_u.x, 32u);
        for (var di = 0u; di < n_drops; di++) {
            let dr = u.drops[di];
            let dp = u.drop_prev[di];
            let rad = dr.z;
            let d_alpha = dr.w;
            if (rad < 1.5 || d_alpha <= 0.02) {
                continue;
            }
            if (abs(p_px.x - dr.x) < rad * 1.45 && abs(p_px.y - dr.y) < rad * 1.95) {
                let p_rel = p_px - dr.xy;
                let ny = p_rel.y / rad;
                let taper = 1.0 - max(-ny, 0.0) * 0.32;
                let y_stretch = select(1.0 + 0.28, 1.0 - 0.08, p_rel.y > 0.0);
                let tilt_x = clamp(dp.w * 0.0025, -0.22, 0.22) * max(-ny, 0.0);
                let qd = vec2<f32>(
                    (p_rel.x + tilt_x * rad) / max(rad * taper, 0.5),
                    p_rel.y / max(rad * y_stretch, 0.5)
                );
                let dist_n = length(qd);
                if (dist_n < 1.0) {
                    let h = sqrt(max(0.0, 1.0 - dist_n * dist_n));
                    let edge_cov = (1.0 - smoothstep(0.74, 1.0, dist_n)) * d_alpha;
                    let n_vec = normalize(vec3<f32>(qd.x * 0.90, qd.y * 0.90, max(h, 0.06)));
                    let ndotl = max(dot(n_vec, glass_light_dir), 0.0);
                    let spec_hi = (pow(max(ndotl, 1e-4), 28.0) * 1.05 + pow(max(ndotl, 1e-4), 7.0) * 0.22) * edge_cov;
                    let side_proj = dot(qd, l2);
                    let top_dark = smoothstep(0.28, 0.95, dist_n) * clamp(side_proj, 0.0, 1.0) * 0.42 * edge_cov;
                    let bot_caust = smoothstep(0.26, 0.90, dist_n) * clamp(-side_proj, 0.0, 1.0) * 0.50 * edge_cov;

                    dyn_drop_cov = max(dyn_drop_cov, edge_cov);
                    drop_cov = max(drop_cov, edge_cov);
                    drop_spec_acc = max(drop_spec_acc, spec_hi);
                    drop_dark = max(drop_dark, top_dark);
                    drop_caustic = max(drop_caustic, bot_caust);
                    if (use_optical && cond_refr_s > 0.005) {
                        drop_refr_px += -p_rel * (1.30 * h * edge_cov * max(cond_refr_s, 0.35));
                    }
                }
            }
        }
    }

    let eff_wet_op = max(frost_op, cond_op);
    var wet_refr_px = vec2<f32>(0.0);
    // Cursor-melt wetness only exists where frost/condensation was actually present;
    // droplet trail sheen only applies when sliding condensation drips are enabled.
    let wipe_wet = mask_wet * smoothstep(0.02, 0.20, active_env);
    let drip_wet = select(0.0, mask_trail * 0.45, drips_active);
    let combined_wet = clamp(max(wipe_wet, drip_wet), 0.0, 1.0);
    let thaw_rim = smoothstep(0.04, 0.34, mask_frost) * (1.0 - smoothstep(0.46, 0.88, mask_frost));
    if (combined_wet > 0.02) {
        sparkle += wipe_wet * thaw_rim * 0.06 * eff_wet_op * clamp(local_light_e * 0.6, 0.2, 1.0);
        let wet_refr_s = max(frost_refr_s, cond_refr_s);
        if (use_optical && wet_refr_s > 0.005) {
            // Smooth rotated multi-octave liquid film ripple (no grid-aligned single-octave worms)
            let rp = vec2<f32>(p_px.x * 0.80 - p_px.y * 0.60, p_px.x * 0.60 + p_px.y * 0.80) * 0.026;
            let wn_c = fbm4(rp);
            let wn_x = fbm4(rp + vec2<f32>(0.09, 0.0)) - wn_c;
            let wn_y = fbm4(rp + vec2<f32>(0.0, 0.09)) - wn_c;
            wet_refr_px = vec2<f32>(wn_x, wn_y) * (14.0 * wet_refr_s * combined_wet * clamp(eff_wet_op, 0.25, 1.0));
        }
    }

    // Independent garland + scene light response for Frost crystals vs Condensation mist
    let glow_tint = clamp(glow_sample.rgb, vec3<f32>(0.0), vec3<f32>(1.0));
    let custom_hint = u.u4.rgb * (0.28 + u.u4.w * 0.5);
    let light_mix = clamp(glow_tint * 0.95 + custom_hint * 0.45, vec3<f32>(0.0), vec3<f32>(1.0));
    let light_e_w = 0.35 + glow_sample.a * 0.85;

    var lit_ice = ice_rgb;
    if (frost_light_r > 0.01) {
        let blended_ice = apply_blend_mode(ice_rgb, light_mix, u.u9_u.x);
        lit_ice = mix(ice_rgb, blended_ice, clamp(frost_light_r * light_e_w, 0.0, 1.0));
    }

    var lit_vapor = vapor_rgb;
    if (cond_light_r > 0.01) {
        let blended_vapor = apply_blend_mode(vapor_rgb, light_mix, u.u9_u.x);
        lit_vapor = mix(vapor_rgb, blended_vapor, clamp(cond_light_r * light_e_w * 0.85, 0.0, 1.0));
    }

    let ice_cov = clamp(crystal_alpha * smoothstep(0.0, 0.38, mask_frost), 0.0, 1.0);
    let vapor_cov = clamp(vapor_alpha * mask_frost, 0.0, 1.0);
    let fog_presence = clamp(vapor_blur_w * mask_frost * clamp(cond_op * 1.45, 0.0, 1.0), 0.0, 1.0);
    let drop_vis = clamp(max(mask_frost * clamp(max(cond_op, cond_beads_s * 0.45), 0.0, 1.0), dyn_drop_cov), 0.0, 1.0);

    // D. Wet / Fogged Glass Glare: colored droplet pinpoints, wet-film speculars & steam Mie bloom
    if (cond_on && cond_glare_s > 0.01) {
        let bead_glint_e = (drop_spec_acc * drop_spec_acc * 1.15 + drop_caustic * 0.42) * drop_vis;
        let wet_edge_glint = (wipe_wet * thaw_rim * 0.22 + drip_wet * 0.14 + thaw_sheen * 0.85);
        let steam_bloom = (vapor_cov * 0.48 + fog_presence * 0.24) * glare_energy;
        let droplet_glint_col = mix(vec3<f32>(1.0, 0.99, 0.96), glare_color_mix, 0.56);
        let bloom_col = mix(glare_color_mix, vec3<f32>(1.0, 0.98, 0.95), 0.22);
        let raw_glare = (
            droplet_glint_col * (bead_glint_e * (0.45 + glare_energy * 0.88) + wet_edge_glint * (0.32 + glare_energy * 0.70))
            + bloom_col * (steam_bloom * 0.40)
        ) * cond_glare_s;
        // Soft filmic knee prevents bright garland overlap from clipping into flat white
        wet_glare_rgb = raw_glare / (vec3<f32>(1.0) + raw_glare * 0.65);
    }

    if (use_optical) {
        let drop_lens = clamp(max(drop_cov * mask_frost, dyn_drop_cov), 0.0, 1.0);
        let wet_cov = clamp(combined_wet * eff_wet_op + thaw_sheen * 0.45, 0.0, 1.0);

        var total_refr_px = crystal_refr_px + drop_refr_px + wet_refr_px;
        let refr_len = length(total_refr_px);
        if (refr_len > 44.0) {
            total_refr_px *= 44.0 / refr_len;
        }
        let uv_refr = clamp(in.uv + total_refr_px * inv_screen, vec2<f32>(0.0), vec2<f32>(1.0));

        // Prismatic chromatic dispersion along refracting ice crystal ridges scaled by light energy & slider
        let disp_scale = 0.20 + prism_strength * 0.34 * clamp(local_light_e * 0.65, 0.5, 1.6);
        let disp_uv = crystal_refr_px * (disp_scale * inv_screen);
        var bg_sharp = vec3<f32>(0.0);
        if (dot(disp_uv, disp_uv) > 1e-8) {
            bg_sharp.r = textureSampleLevel(frost_desktop_tex, frost_samp, clamp(uv_refr + disp_uv, vec2<f32>(0.0), vec2<f32>(1.0)), 0.0).r;
            bg_sharp.g = textureSampleLevel(frost_desktop_tex, frost_samp, uv_refr, 0.0).g;
            bg_sharp.b = textureSampleLevel(frost_desktop_tex, frost_samp, clamp(uv_refr - disp_uv, vec2<f32>(0.0), vec2<f32>(1.0)), 0.0).b;
        } else {
            bg_sharp = textureSampleLevel(frost_desktop_tex, frost_samp, uv_refr, 0.0).rgb;
        }
        let sc_r = textureSampleLevel(frost_scene_tex, frost_samp, uv_refr, 0.0);
        let gl_r = textureSampleLevel(frost_glow_tex, frost_samp, uv_refr, 0.0);
        let sharp_under = eval_backdrop_rgb(bg_sharp, sc_r, gl_r);

        var optical_bg = sharp_under;
        var local_blur = 0.0;
        if (blur_any) {
            let blur_uv = clamp(in.uv + total_refr_px * (0.72 * inv_screen), vec2<f32>(0.0), vec2<f32>(1.0));
            let blur_under = textureSampleLevel(frost_blur_tex, frost_samp, blur_uv, 0.0).rgb;
            let vapor_b = clamp(fog_presence * cond_blur_s, 0.0, 1.0);
            let ice_b = clamp(ice_cov * 0.58 * frost_blur_s, 0.0, 1.0);
            let trail_cut = smoothstep(0.06, 0.72, mask_trail) * 0.85;
            local_blur = clamp(max(vapor_b, ice_b) * (1.0 - max(drop_lens * 0.88, trail_cut)), 0.0, 1.0);
            optical_bg = mix(sharp_under, blur_under, local_blur);
        }

        // Layer 1: Humid steam haze film, Layer 2: Background-adaptive crystalline ice with 5 optical blend modes
        let vapor_film = clamp(vapor_cov * (0.20 + local_blur * 0.22) * (1.0 - drop_lens * 0.52), 0.0, 0.84);
        let ice_film = clamp(ice_cov * 0.84, 0.0, 0.92);
        var glass_rgb = mix(optical_bg, lit_vapor, vapor_film);

        let bg_luma_under = dot(optical_bg, vec3<f32>(0.2126, 0.7152, 0.0722));
        if (ice_cov > 0.002) {
            let bevel_tint = mix(vec3<f32>(0.90, 0.96, 1.0), glare_color_mix, 0.42);
            let bright_bg_k = smoothstep(0.14, 0.72, bg_luma_under);
            let dark_bg_k = 1.0 - bright_bg_k;

            if (frost_blend == 1u) {
                // ClearIceRelief (Photo 1): glossy transparent refracted ice with bold dark/silver 3D bevels
                let dark_bevel = clamp(ice_relief_dark * mix(0.28, 0.62, bright_bg_k) + ice_crevice_ao * 0.22, 0.0, 0.72);
                glass_rgb = glass_rgb * (1.0 - dark_bevel);
                // Delicate translucent frost sheen only on the finest micro-crests
                let subtle_frost = clamp(ice_cov * ice_ridge_val * mix(0.32, 0.16, bright_bg_k), 0.0, 0.38);
                glass_rgb = mix(glass_rgb, lit_ice, subtle_frost);
                // High-contrast liquid-silver 3D bevel speculars (pops on dark AND bright backdrops!)
                glass_rgb += bevel_tint * (ice_relief_spec * (0.95 + glare_energy * 0.65) + ice_ridge_val * ice_cov * dark_bg_k * 0.22);
            } else if (frost_blend == 2u) {
                // OverlayContrast: crisp Overlay optical integration driven by crystal relief height
                let relief_src = clamp(
                    lit_ice * clamp(0.30 + ice_ridge_val * 0.72 + ice_relief_spec * 0.55 - ice_relief_dark * 0.45, 0.08, 1.0),
                    vec3<f32>(0.0),
                    vec3<f32>(1.0)
                );
                let ov_col = apply_blend_mode(glass_rgb, relief_src, 5u);
                glass_rgb = mix(glass_rgb, ov_col, clamp(ice_cov * 0.92, 0.0, 0.94));
                glass_rgb = glass_rgb * (1.0 - ice_relief_dark * mix(0.18, 0.42, bright_bg_k));
                glass_rgb += bevel_tint * (ice_relief_spec * (0.65 + glare_energy * 0.48));
            } else if (frost_blend == 3u) {
                // ScreenLuminous: airy glowing frost veil + delicate 3D bevel contour
                let scr_col = apply_blend_mode(glass_rgb, lit_ice, 0u);
                glass_rgb = mix(glass_rgb, scr_col, clamp(ice_film * 0.88, 0.0, 0.90));
                glass_rgb = glass_rgb * (1.0 - ice_relief_dark * bright_bg_k * 0.26);
                glass_rgb += bevel_tint * (ice_relief_spec * (0.52 + glare_energy * 0.42));
            } else if (frost_blend == 4u) {
                // ClassicFrosted (Photo 2): thick snowy white rime frost with soft self-shadowed depth
                let rime_shadow = 1.0 - (ice_crevice_ao * 0.28 + ice_relief_dark * 0.24);
                glass_rgb = mix(glass_rgb, lit_ice * rime_shadow, ice_film);
                glass_rgb += bevel_tint * (ice_relief_spec * 0.42);
            } else {
                // 0u = AdaptiveGlass (DEFAULT, Photos 1-4): real dielectric frost adapting to backdrop color & brightness!
                // 1) Transmit tinted/blurred backdrop through ice crystal body (keeps warm gold/cool night hues!)
                let frost_body_col = mix(
                    clamp(optical_bg * vec3<f32>(0.90, 0.96, 1.04) + lit_ice * 0.24, vec3<f32>(0.0), vec3<f32>(1.0)),
                    lit_ice,
                    clamp(0.24 + ice_ridge_val * 0.56, 0.0, 0.84)
                );
                // Over bright backgrounds, keep rime opacity slightly lighter so crisp dark refraction edges show through!
                let body_mix = clamp(ice_cov * mix(0.68, 0.48, bright_bg_k) * (0.48 + ice_ridge_val * 0.65), 0.0, 0.86);
                glass_rgb = mix(glass_rgb, frost_body_col, body_mix);
                // 2) Carve real dark internal-refraction bevel lines (stronger on bright windows like Photo 4!)
                let bevel_shade = clamp(
                    ice_relief_dark * mix(0.22, 0.52, bright_bg_k) + ice_crevice_ao * mix(0.16, 0.30, bright_bg_k),
                    0.0,
                    0.62
                );
                glass_rgb *= (1.0 - bevel_shade);
                // 3) Luminous 3D silver-glass specular ridge highlights (gleam crisply over dark AND light areas!)
                glass_rgb += bevel_tint * (ice_relief_spec * (0.78 + glare_energy * 0.58) + ice_ridge_val * ice_cov * dark_bg_k * 0.16);
            }
        }

        // Water bead meniscus depth: dark upper internal reflection only over bright areas, crisp silver caustic on dark
        let dark_scale = mix(0.12, 0.85, smoothstep(0.10, 0.58, bg_luma_under));
        let drop_tint_base = mix(lit_vapor, lit_ice, smoothstep(0.05, 0.45, ice_cov));
        glass_rgb *= (1.0 - drop_dark * drop_vis * dark_scale);
        glass_rgb += (drop_tint_base * 0.55 + vec3<f32>(0.45)) * (drop_caustic * 0.46 * drop_vis);

        let hi = sparkle + drop_spec_acc * 0.80 * drop_vis + thaw_sheen * 0.14;
        glass_rgb = clamp(glass_rgb + vec3<f32>(1.0, 0.99, 0.98) * hi + prism_rgb + wet_glare_rgb, vec3<f32>(0.0), vec3<f32>(1.0));

        // Drive refraction alpha presence from solid ice/droplets only; smooth wet_cov handles wet film without carving noise-gradient contours into alpha.
        let solid_refr_px = crystal_refr_px + drop_refr_px;
        let refr_presence = select(0.0, clamp(length(solid_refr_px) * 0.22, 0.0, 1.0), refr_any);
        let blur_presence = max(
            fog_presence * step(0.005, cond_blur_s) * 0.85,
            ice_cov * step(0.005, frost_blur_s) * 0.65
        );
        let drop_presence = drop_lens * max(step(0.005, cond_refr_s) * 0.75, dyn_drop_cov);
        let glare_presence = length(wet_glare_rgb) * 0.45;
        let relief_presence = clamp(ice_relief_spec * 0.85 + ice_relief_dark * 0.65, 0.0, 1.0);
        let optical_weight = clamp(
            max(max(ice_cov, vapor_cov), max(blur_presence, max(drop_presence, max(wet_cov * 0.65, max(refr_presence, max(length(prism_rgb) * 0.5, max(glare_presence, relief_presence))))))),
            0.0,
            1.0
        );
        let out_a = smoothstep(0.004, 0.24, optical_weight);
        if (out_a <= 0.002) {
            discard;
        }
        return vec4<f32>(glass_rgb * out_a, out_a);
    }

    // Fallback (when DXGI capture toggle is OFF or live stream capture): 3D relief frost + steam + crisp droplets + glare
    var wet_sheen = thaw_sheen * 0.45;
    if (combined_wet > 0.02) {
        wet_sheen += (wipe_wet * thaw_rim * 0.14 + drip_wet * 0.06) * eff_wet_op;
    }
    let fb_ice_cov = select(ice_cov, ice_cov * (0.28 + ice_ridge_val * 0.52) + ice_relief_spec * 0.55, frost_blend == 1u);
    let drop_outline = (drop_dark * 0.45 + drop_caustic * 0.35 + drop_spec_acc * 0.60) * drop_vis;
    let total_fb_a = clamp(vapor_cov + fb_ice_cov * (1.0 - vapor_cov * 0.4) + wet_sheen + drop_outline * 0.45 + length(prism_rgb) * 0.25 + length(wet_glare_rgb) * 0.35, 0.0, 0.94);
    if (total_fb_a <= 0.003) {
        discard;
    }
    let fb_ice_shaded = clamp(
        lit_ice * (1.0 - ice_relief_dark * 0.36 - ice_crevice_ao * 0.22) + vec3<f32>(1.0, 0.99, 0.98) * (ice_relief_spec * 0.65),
        vec3<f32>(0.0),
        vec3<f32>(1.0)
    );
    let layer_sum = max(vapor_cov + fb_ice_cov, 0.0001);
    var fb_rgb = (lit_vapor * vapor_cov + fb_ice_shaded * fb_ice_cov) / layer_sum;
    if (vapor_cov + fb_ice_cov <= 0.001) {
        fb_rgb = select(fb_ice_shaded, lit_vapor, cond_on && !frost_on);
    }
    fb_rgb = fb_rgb * (1.0 - drop_dark * drop_vis * 0.65);
    fb_rgb = clamp(
        fb_rgb + vec3<f32>(1.0, 0.99, 0.98) * (sparkle + (drop_spec_acc * 0.80 + drop_caustic * 0.38) * drop_vis) + prism_rgb + wet_glare_rgb,
        vec3<f32>(0.0),
        vec3<f32>(1.0)
    );
    return vec4<f32>(fb_rgb * total_fb_a, total_fb_a);
}

// ==================== INTERACTIVE PREVIEW STAGE & MAGNIFIER LOUPE ====================

fn sd_rounded_box(p: vec2<f32>, b: vec2<f32>, r: f32) -> f32 {
    let q = abs(p) - b + vec2<f32>(r);
    return min(max(q.x, q.y), 0.0) + length(max(q, vec2<f32>(0.0))) - r;
}

@fragment
fn fs_preview_bg(in: QuadOut) -> @location(0) vec4<f32> {
    let res = max(u.u0.xy, vec2<f32>(1.0));
    let px = in.uv * res;
    let mode = u.u13_u.z;

    if (mode == 3u) {
        // Checkerboard transparency test
        let cell = floor(px / 12.0);
        let odd = ((cell.x + cell.y) - 2.0 * floor((cell.x + cell.y) * 0.5)) > 0.5;
        let col = select(vec3<f32>(0.105, 0.125, 0.155), vec3<f32>(0.145, 0.172, 0.212), odd);
        return vec4<f32>(col, 1.0);
    }

    if (mode == 2u) {
        // Daylight crisp winter wallpaper to inspect snow opacity, dark wires & glow blend
        let t_y = clamp(in.uv.y, 0.0, 1.0);
        var sky = mix(vec3<f32>(0.68, 0.77, 0.86), vec3<f32>(0.85, 0.90, 0.94), pow(t_y, 0.85));
        let sun_glow = exp(-length(in.uv - vec2<f32>(0.76, 0.22)) * 3.2) * 0.09;
        sky += vec3<f32>(1.0, 0.95, 0.86) * sun_glow;
        let sill_t = smoothstep(res.y - 14.0, res.y, px.y);
        let col = mix(sky, vec3<f32>(0.60, 0.68, 0.76), sill_t * 0.55);
        return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
    }

    // Night (1u) & Scene with Mock Window (0u)
    let t_y = clamp(in.uv.y, 0.0, 1.0);
    var col = mix(vec3<f32>(0.032, 0.050, 0.088), vec3<f32>(0.074, 0.112, 0.175), pow(t_y, 1.15));
    let horizon_glow = exp(-abs(in.uv.y - 0.86) * 7.0) * 0.035;
    col += vec3<f32>(0.18, 0.34, 0.52) * horizon_glow;

    // Delicate faint sky stars above horizon
    if (in.uv.y < 0.72) {
        let star_cell = floor(px * 0.18);
        let sv = hash21(star_cell);
        if (sv > 0.9965) {
            let local_f = fract(px * 0.18) - vec2<f32>(0.5);
            let sd = length(local_f);
            let twinkle = 0.55 + 0.45 * sin(u.u0.z * 2.2 + sv * 120.0);
            col += vec3<f32>(0.75, 0.84, 0.98) * smoothstep(0.45, 0.05, sd) * twinkle * 0.38 * (1.0 - in.uv.y);
        }
    }

    // Subtle bottom window sill base strip
    let sill = smoothstep(res.y - 12.0, res.y - 9.0, px.y);
    col = mix(col, vec3<f32>(0.048, 0.068, 0.102), sill * 0.85);
    if (abs(px.y - (res.y - 11.0)) < 0.75) {
        col += vec3<f32>(0.05, 0.07, 0.10);
    }

    if (mode == 0u) {
        // Architectural mock desktop window aligned cleanly with ledges[0]: x=14%..60%, y=43%..87%
        let wx0 = floor(res.x * 0.14);
        let wx1 = floor(res.x * 0.60);
        let wy0 = floor(res.y * 0.43);
        let wy1 = floor(res.y * 0.87);
        let wc = vec2<f32>((wx0 + wx1) * 0.5, (wy0 + wy1) * 0.5);
        let wh = vec2<f32>(max((wx1 - wx0) * 0.5, 10.0), max((wy1 - wy0) * 0.5, 10.0));
        let d_win = sd_rounded_box(px - wc, wh, 7.0);

        // Ambient shadow around mock window
        let win_shadow = exp(-max(d_win, 0.0) * 0.085) * 0.48;
        col *= (1.0 - win_shadow * step(0.0, d_win));

        if (d_win <= 1.2) {
            let win_mask = 1.0 - smoothstep(-0.8, 0.9, d_win);
            let local_p = px - vec2<f32>(wx0, wy0);
            let ww = wx1 - wx0;
            let wh_tot = wy1 - wy0;
            let title_h = 24.0;
            let sidebar_w = ww * 0.25;

            var win_rgb = vec3<f32>(0.095, 0.118, 0.158);
            if (local_p.y < title_h) {
                win_rgb = vec3<f32>(0.125, 0.155, 0.205);
                // Traffic / caption control dots
                for (var bi = 0; bi < 3; bi++) {
                    let dot_p = vec2<f32>(14.0 + f32(bi) * 14.0, title_h * 0.5);
                    let dd = length(local_p - dot_p);
                    if (dd < 4.5) {
                        var dc = vec3<f32>(0.38, 0.45, 0.56);
                        if (bi == 0) { dc = vec3<f32>(0.85, 0.36, 0.36); }
                        else if (bi == 1) { dc = vec3<f32>(0.88, 0.68, 0.30); }
                        else { dc = vec3<f32>(0.34, 0.74, 0.48); }
                        win_rgb = mix(win_rgb, dc, 1.0 - smoothstep(2.8, 4.0, dd));
                    }
                }
            } else if (local_p.x < sidebar_w) {
                win_rgb = vec3<f32>(0.072, 0.090, 0.122);
            } else {
                // Illuminated warm bright content area (feeds LightField Screen Light!)
                let card_x0 = sidebar_w + 14.0;
                let card_x1 = ww - 14.0;
                let card_y0 = title_h + 14.0;
                let card_y1 = wh_tot - 14.0;
                let card_c = vec2<f32>((card_x0 + card_x1) * 0.5, (card_y0 + card_y1) * 0.5);
                let card_h = vec2<f32>(max((card_x1 - card_x0) * 0.5, 4.0), max((card_y1 - card_y0) * 0.5, 4.0));
                let d_card = sd_rounded_box(local_p - card_c, card_h, 6.0);
                if (d_card < 1.0) {
                    let cy_t = clamp((local_p.y - card_y0) / max(card_y1 - card_y0, 1.0), 0.0, 1.0);
                    let warm_card = mix(vec3<f32>(0.94, 0.90, 0.80), vec3<f32>(0.82, 0.86, 0.92), cy_t);
                    win_rgb = mix(win_rgb, warm_card, 1.0 - smoothstep(-0.7, 0.7, d_card));
                }
            }

            // Crisp top bezel rim (where window snow ledge rests!) & divider lines
            let rim = 1.0 - smoothstep(0.0, 1.8, abs(d_win));
            win_rgb = mix(win_rgb, vec3<f32>(0.26, 0.34, 0.45), rim * 0.75);
            if (abs(local_p.y - title_h) < 0.75) {
                win_rgb = vec3<f32>(0.055, 0.070, 0.095);
            }
            if (local_p.y >= title_h && abs(local_p.x - sidebar_w) < 0.75) {
                win_rgb = vec3<f32>(0.055, 0.070, 0.095);
            }

            col = mix(col, win_rgb, win_mask);
        }
    }

    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}

@fragment
fn fs_preview_blit(in: QuadOut) -> @location(0) vec4<f32> {
    let rgb = textureSampleLevel(blur_src_tex, blur_samp, in.uv, 0.0).rgb;
    return vec4<f32>(rgb, 1.0);
}

@fragment
fn fs_preview_present(in: QuadOut) -> @location(0) vec4<f32> {
    let res = max(u.u0.xy, vec2<f32>(1.0));
    var rgb = textureSampleLevel(blur_src_tex, blur_samp, in.uv, 0.0).rgb;

    if (u.u13_u.w != 0u && u.u7.x >= 0.0 && u.u7.y >= 0.0 && u.u7.x <= res.x && u.u7.y <= res.y) {
        let px = in.uv * res;
        let center = u.u7.xy;
        let delta = px - center;
        let dist = length(delta);
        let lens_r = clamp(min(res.x, res.y) * 0.23, 66.0, 112.0);
        let zoom = 2.5;

        if (dist <= lens_r + 14.0) {
            // Soft outer lens drop shadow
            let sh = exp(-max(dist - lens_r, 0.0) * 0.22) * 0.48;
            rgb *= (1.0 - sh * step(lens_r, dist));

            if (dist < lens_r) {
                let sample_px = clamp(center + delta / zoom, vec2<f32>(0.5), res - vec2<f32>(0.5));
                var zrgb = textureSampleLevel(blur_src_tex, blur_samp, sample_px / res, 0.0).rgb;
                // Subtle glass edge reflection inside top-left rim
                let rim_t = smoothstep(lens_r - 12.0, lens_r - 1.0, dist);
                let top_left_arc = clamp((-delta.x - delta.y) / max(lens_r * 1.4, 1.0), 0.0, 1.0);
                zrgb = clamp(zrgb + vec3<f32>(0.18, 0.25, 0.34) * (rim_t * top_left_arc * 0.55), vec3<f32>(0.0), vec3<f32>(1.0));
                rgb = mix(rgb, zrgb, 1.0 - smoothstep(lens_r - 1.2, lens_r, dist));
            }

            // Crisp optical lens bezel ring
            let ring = 1.0 - smoothstep(0.0, 1.8, abs(dist - lens_r));
            rgb = mix(rgb, vec3<f32>(0.42, 0.72, 0.92), ring * 0.92);
        }
    }

    return vec4<f32>(rgb, 1.0);
}
