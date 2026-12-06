use crate::audio_react::AudioLevels;
use crate::settings::{
    AudioReactMode, FrostMode, IdleFreezeScenario, LensFlareStyle, Settings, APP_CURRENT_TAG,
    APP_GITHUB_REPO, APP_RELEASES_URL, APP_VERSION,
};
use serde_json::Value;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use windows::core::PCWSTR;
use windows::Win32::Foundation::SYSTEMTIME;
use windows::Win32::Networking::WinHttp::{
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryDataAvailable,
    WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetOption,
    WINHTTP_ACCESS_TYPE_DEFAULT_PROXY, WINHTTP_FLAG_SECURE, WINHTTP_OPTION_RECEIVE_TIMEOUT,
    WINHTTP_OPTION_RESOLVE_TIMEOUT, WINHTTP_OPTION_SEND_TIMEOUT,
};
use windows::Win32::System::SystemInformation::GetLocalTime;

#[derive(Debug, Clone, Copy)]
pub struct DiurnalMood {
    pub phase_label: &'static str,
    pub hour: u16,
    pub minute: u16,
    pub glow_mult: f32,
    pub halo_mult: f32,
    pub snow_alpha_mult: f32,
    pub frost_mult: f32,
    pub warmth: f32, // -0.2 cool morning .. +0.35 cozy night/evening
}

pub fn compute_diurnal_mood_at(hour: u16, minute: u16) -> DiurnalMood {
    let t = (hour as f32 + minute as f32 / 60.0).rem_euclid(24.0);

    struct Anchor {
        h: f32,
        glow: f32,
        halo: f32,
        snow_alpha: f32,
        frost: f32,
        warmth: f32,
    }
    const ANCHORS: &[Anchor] = &[
        Anchor { h: 0.0,  glow: 1.24, halo: 1.32, snow_alpha: 1.06, frost: 1.18, warmth: 0.10 },
        Anchor { h: 5.0,  glow: 1.05, halo: 1.10, snow_alpha: 1.00, frost: 1.24, warmth: -0.05 },
        Anchor { h: 8.5,  glow: 0.78, halo: 0.72, snow_alpha: 0.88, frost: 1.08, warmth: -0.16 },
        Anchor { h: 13.0, glow: 0.56, halo: 0.52, snow_alpha: 0.80, frost: 0.82, warmth: -0.08 },
        Anchor { h: 17.5, glow: 0.96, halo: 1.00, snow_alpha: 0.94, frost: 0.96, warmth: 0.24 },
        Anchor { h: 20.5, glow: 1.30, halo: 1.36, snow_alpha: 1.05, frost: 1.10, warmth: 0.30 },
        Anchor { h: 24.0, glow: 1.24, halo: 1.32, snow_alpha: 1.06, frost: 1.18, warmth: 0.10 },
    ];

    let mut seg = 0usize;
    for i in 0..ANCHORS.len() - 1 {
        if t >= ANCHORS[i].h && t <= ANCHORS[i + 1].h {
            seg = i;
            break;
        }
    }
    let a = &ANCHORS[seg];
    let b = &ANCHORS[seg + 1];
    let span = (b.h - a.h).max(0.001);
    let raw_u = ((t - a.h) / span).clamp(0.0, 1.0);
    // Smooth cosine blend for imperceptible continuous hourly transitions
    let u = 0.5 - 0.5 * (raw_u * std::f32::consts::PI).cos();

    let lerp = |x: f32, y: f32| x + (y - x) * u;
    let phase_label = if (5.5..10.5).contains(&t) {
        "Утро"
    } else if (10.5..17.0).contains(&t) {
        "День"
    } else if (17.0..22.0).contains(&t) {
        "Вечер"
    } else {
        "Ночь"
    };

    DiurnalMood {
        phase_label,
        hour,
        minute,
        glow_mult: lerp(a.glow, b.glow),
        halo_mult: lerp(a.halo, b.halo),
        snow_alpha_mult: lerp(a.snow_alpha, b.snow_alpha),
        frost_mult: lerp(a.frost, b.frost),
        warmth: lerp(a.warmth, b.warmth),
    }
}

pub fn current_diurnal_mood() -> DiurnalMood {
    let st: SYSTEMTIME = unsafe { GetLocalTime() };
    compute_diurnal_mood_at(st.wHour, st.wMinute)
}

#[derive(Debug, Clone)]
pub struct WeatherSnapshot {
    pub city: String,
    pub temp_c: f32,
    pub wind_ms: f32,
    pub snowfall_cm: f32,
    pub precip_mm: f32,
    pub weather_code: i64,
    pub description_ru: String,
    pub updated_hm: String,
    pub ok: bool,
    pub error_msg: String,
}

impl Default for WeatherSnapshot {
    fn default() -> Self {
        Self {
            city: String::new(),
            temp_c: 0.0,
            wind_ms: 0.0,
            snowfall_cm: 0.0,
            precip_mm: 0.0,
            weather_code: 0,
            description_ru: "Ожидание запроса".to_string(),
            updated_hm: "--:--".to_string(),
            ok: false,
            error_msg: String::new(),
        }
    }
}

struct WeatherCmdState {
    enabled: bool,
    city: String,
    force_refresh: bool,
    fetching: bool,
    snapshot: WeatherSnapshot,
}

pub struct WeatherWorker {
    state: Arc<(Mutex<WeatherCmdState>, Condvar)>,
    stop: Arc<AtomicBool>,
}

impl WeatherWorker {
    pub fn new(initial_enabled: bool, initial_city: String) -> Self {
        let state = Arc::new((
            Mutex::new(WeatherCmdState {
                enabled: initial_enabled,
                city: initial_city,
                force_refresh: initial_enabled,
                fetching: false,
                snapshot: WeatherSnapshot::default(),
            }),
            Condvar::new(),
        ));
        let stop = Arc::new(AtomicBool::new(false));
        let st_clone = Arc::clone(&state);
        let stop_clone = Arc::clone(&stop);
        // Detached on purpose: joining on exit could wait up to a minute on a dead network
        // while the hidden process still holds the hotkeys and the single-instance lock.
        let _ = thread::Builder::new()
            .name("weather-sync".to_string())
            .spawn(move || weather_worker_loop(st_clone, stop_clone));
        Self { state, stop }
    }

    pub fn update_config(&self, enabled: bool, city: &str) {
        if let Ok(mut g) = self.state.0.lock() {
            let city_changed = g.city.trim() != city.trim();
            let newly_enabled = enabled && !g.enabled;
            g.enabled = enabled;
            if city_changed {
                g.city = city.trim().to_string();
            }
            if newly_enabled || (enabled && city_changed) {
                g.force_refresh = true;
                self.state.1.notify_all();
            }
        }
    }

    pub fn request_refresh(&self) {
        if let Ok(mut g) = self.state.0.lock() {
            g.force_refresh = true;
            self.state.1.notify_all();
        }
    }

    pub fn snapshot(&self) -> (WeatherSnapshot, bool) {
        if let Ok(g) = self.state.0.lock() {
            (g.snapshot.clone(), g.fetching)
        } else {
            (WeatherSnapshot::default(), false)
        }
    }
}

impl Drop for WeatherWorker {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Ok(mut g) = self.state.0.lock() {
            g.enabled = false;
            self.state.1.notify_all();
        }
    }
}

fn weather_worker_loop(state: Arc<(Mutex<WeatherCmdState>, Condvar)>, stop: Arc<AtomicBool>) {
    let mut last_fetch: Option<Instant> = None;

    while !stop.load(Ordering::Relaxed) {
        let city_opt = match state.0.lock() {
            Ok(mut g) => {
                while !g.enabled && !stop.load(Ordering::Relaxed) {
                    g = match state.1.wait(g) {
                        Ok(guard) => guard,
                        Err(e) => e.into_inner(),
                    };
                }
                if stop.load(Ordering::Relaxed) {
                    None
                } else {
                    let due = g.force_refresh
                        || last_fetch.is_none_or(|t| t.elapsed() >= Duration::from_secs(900));
                    if due {
                        g.force_refresh = false;
                        g.fetching = true;
                        Some(g.city.clone())
                    } else {
                        let _ = state.1.wait_timeout(g, Duration::from_secs(5));
                        None
                    }
                }
            }
            Err(_) => None,
        };

        if stop.load(Ordering::Relaxed) {
            break;
        }

        if let Some(city_query) = city_opt {
            let res = fetch_weather_snapshot(&city_query);
            last_fetch = Some(Instant::now());
            if let Ok(mut g) = state.0.lock() {
                g.fetching = false;
                match res {
                    Ok(snap) => {
                        g.snapshot = snap;
                    }
                    Err(err) => {
                        g.snapshot.ok = false;
                        g.snapshot.error_msg = err;
                    }
                }
            }
        }
    }
}

fn percent_encode(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() * 2);
    for b in raw.as_bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*b as char);
            }
            b' ' => out.push_str("%20"),
            _ => {
                out.push_str(&format!("%{:02X}", b));
            }
        }
    }
    out
}

fn wmo_code_ru(code: i64) -> &'static str {
    match code {
        0 => "Ясно",
        1 | 2 => "Малооблачно",
        3 => "Пасмурно",
        45 | 48 => "Туман / изморозь",
        51 | 53 | 55 | 56 | 57 => "Морось",
        61 | 63 | 65 | 66 | 67 | 80..=82 => "Дождь",
        71 | 73 | 75 | 77 | 85 | 86 => "Снегопад",
        95 | 96 | 99 => "Гроза",
        _ => "Переменно",
    }
}

fn fetch_weather_snapshot(city_query: &str) -> Result<WeatherSnapshot, String> {
    let trimmed = city_query.trim();
    let (resolved_city, lat, lon) = if trimmed.is_empty() {
        let ip_raw = winhttp_get("ipwho.is", "/")?;
        let v: Value =
            serde_json::from_str(&ip_raw).map_err(|_| "Ошибка ответа геолокации".to_string())?;
        if !v.get("success").and_then(Value::as_bool).unwrap_or(false) {
            return Err("Не удалось определить город по IP".to_string());
        }
        let city = v
            .get("city")
            .and_then(Value::as_str)
            .unwrap_or("Ваш регион")
            .to_string();
        let lat = v
            .get("latitude")
            .and_then(Value::as_f64)
            .ok_or_else(|| "Нет широты IP".to_string())?;
        let lon = v
            .get("longitude")
            .and_then(Value::as_f64)
            .ok_or_else(|| "Нет долготы IP".to_string())?;
        (city, lat, lon)
    } else {
        let path = format!(
            "/v1/search?name={}&count=1&language=ru&format=json",
            percent_encode(trimmed)
        );
        let geo_raw = winhttp_get("geocoding-api.open-meteo.com", &path)?;
        let v: Value =
            serde_json::from_str(&geo_raw).map_err(|_| "Ошибка геокодирования".to_string())?;
        let first = v
            .get("results")
            .and_then(Value::as_array)
            .and_then(|arr| arr.first())
            .ok_or_else(|| format!("Город «{trimmed}» не найден"))?;
        let name = first
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or(trimmed)
            .to_string();
        let lat = first
            .get("latitude")
            .and_then(Value::as_f64)
            .ok_or_else(|| "Нет координат".to_string())?;
        let lon = first
            .get("longitude")
            .and_then(Value::as_f64)
            .ok_or_else(|| "Нет координат".to_string())?;
        (name, lat, lon)
    };

    let forecast_path = format!(
        "/v1/forecast?latitude={lat:.4}&longitude={lon:.4}&current=temperature_2m,precipitation,snowfall,wind_speed_10m,weather_code&wind_speed_unit=ms"
    );
    let raw = winhttp_get("api.open-meteo.com", &forecast_path)?;
    let v: Value =
        serde_json::from_str(&raw).map_err(|_| "Ошибка чтения погоды".to_string())?;
    let cur = v
        .get("current")
        .ok_or_else(|| "Нет данных Open-Meteo".to_string())?;

    let temp_c = cur.get("temperature_2m").and_then(Value::as_f64).unwrap_or(0.0) as f32;
    let wind_ms = cur.get("wind_speed_10m").and_then(Value::as_f64).unwrap_or(0.0) as f32;
    let snowfall_cm = cur.get("snowfall").and_then(Value::as_f64).unwrap_or(0.0) as f32;
    let precip_mm = cur.get("precipitation").and_then(Value::as_f64).unwrap_or(0.0) as f32;
    let weather_code = cur.get("weather_code").and_then(Value::as_i64).unwrap_or(0);

    let st: SYSTEMTIME = unsafe { GetLocalTime() };
    let updated_hm = format!("{:02}:{:02}", st.wHour, st.wMinute);

    Ok(WeatherSnapshot {
        city: resolved_city,
        temp_c,
        wind_ms,
        snowfall_cm,
        precip_mm,
        weather_code,
        description_ru: wmo_code_ru(weather_code).to_string(),
        updated_hm,
        ok: true,
        error_msg: String::new(),
    })
}

struct WinHttpGuard(*mut c_void);
impl Drop for WinHttpGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                let _ = WinHttpCloseHandle(self.0);
            }
        }
    }
}

fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn winhttp_get(host: &str, path_and_query: &str) -> Result<String, String> {
    let ua_w = to_wide_null("AmbientDesk/0.5");
    let host_w = to_wide_null(host);
    let path_w = to_wide_null(path_and_query);
    let get_w = to_wide_null("GET");

    unsafe {
        let session = WinHttpOpen(
            PCWSTR(ua_w.as_ptr()),
            WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        );
        if session.is_null() {
            return Err("WinHTTP: нет сессии".to_string());
        }
        let _s_guard = WinHttpGuard(session);

        let timeout_ms: u32 = 7000;
        let timeout_bytes = timeout_ms.to_ne_bytes();
        let _ = WinHttpSetOption(
            Some(session),
            WINHTTP_OPTION_RESOLVE_TIMEOUT,
            Some(&timeout_bytes),
        );
        let _ = WinHttpSetOption(
            Some(session),
            WINHTTP_OPTION_SEND_TIMEOUT,
            Some(&timeout_bytes),
        );
        let _ = WinHttpSetOption(
            Some(session),
            WINHTTP_OPTION_RECEIVE_TIMEOUT,
            Some(&timeout_bytes),
        );

        const HTTPS_PORT: u16 = 443;
        let conn = WinHttpConnect(session, PCWSTR(host_w.as_ptr()), HTTPS_PORT, 0);
        if conn.is_null() {
            return Err("WinHTTP: ошибка подключения".to_string());
        }
        let _c_guard = WinHttpGuard(conn);

        let req = WinHttpOpenRequest(
            conn,
            PCWSTR(get_w.as_ptr()),
            PCWSTR(path_w.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        );
        if req.is_null() {
            return Err("WinHTTP: ошибка запроса".to_string());
        }
        let _r_guard = WinHttpGuard(req);

        WinHttpSendRequest(req, None, None, 0, 0, 0)
            .map_err(|_| "Сеть недоступна".to_string())?;

        WinHttpReceiveResponse(req, std::ptr::null_mut())
            .map_err(|_| "Таймаут ответа сервера".to_string())?;

        let mut body = Vec::with_capacity(4096);
        loop {
            let mut avail: u32 = 0;
            if WinHttpQueryDataAvailable(req, &mut avail).is_err() || avail == 0 {
                break;
            }
            let chunk_cap = (avail as usize).min(65536);
            let mut buf = vec![0u8; chunk_cap];
            let mut read = 0u32;
            if WinHttpReadData(req, buf.as_mut_ptr().cast(), chunk_cap as u32, &mut read).is_err()
                || read == 0
            {
                break;
            }
            body.extend_from_slice(&buf[..read as usize]);
            if body.len() > 512 * 1024 {
                break;
            }
        }

        String::from_utf8(body).map_err(|_| "Некорректная кодировка UTF-8".to_string())
    }
}

/// Advances the normalized `0..=1` idle-freeze progress based on system inactivity,
/// fullscreen auto-pause state, and optional manual scenario preview mode.
pub fn step_idle_freeze_progress(
    progress: f32,
    idle_sec: f32,
    dt: f32,
    settings: &Settings,
    test_mode: bool,
    paused_by_fullscreen: bool,
) -> f32 {
    let dt = dt.clamp(0.0, 0.25);
    if paused_by_fullscreen || (!settings.idle_freeze_enabled && !test_mode) {
        return (progress - dt / 2.0).clamp(0.0, 1.0);
    }
    if test_mode {
        // Accelerated 8-second showcase ramp so the user can preview the whole scenario immediately.
        return (progress + dt / 8.0).clamp(0.0, 1.0);
    }
    let delay = settings.idle_freeze_delay_sec.clamp(10, 900) as f32;
    let duration = settings.idle_freeze_duration_sec.clamp(10, 180) as f32;
    if idle_sec >= delay {
        (progress + dt / duration).clamp(0.0, 1.0)
    } else if settings.idle_freeze_thaw_on_input {
        (progress - dt / 3.2).clamp(0.0, 1.0)
    } else {
        // Slow natural thaw so the user can enjoy and wipe the frozen desktop with the cursor.
        (progress - dt / 28.0).clamp(0.0, 1.0)
    }
}

/// Applies progressive idle-freeze modulation onto `eff` without altering saved settings.
/// When the user normally keeps frost OFF, crystals emerge seamlessly from the 4 corners (`width 0.005 -> target`).
pub fn apply_idle_freeze_modulation(eff: &mut Settings, base: &Settings, progress: f32) {
    let p = progress.clamp(0.0, 1.0);
    if p <= 0.0005 {
        return;
    }
    let t = p * p * (3.0 - 2.0 * p);
    let lerp = |a: f32, b: f32, k: f32| a + (b - a) * k;

    let base_had_frost = base.frost_mode.has_frost();
    let base_had_cond = base.frost_mode.has_condensation();

    let start_fw = if base_had_frost { eff.frost_width } else { 0.005 };
    let start_fo = if base_had_frost { eff.frost_opacity } else { 0.0 };
    let start_fb = if base_had_frost { eff.frost_blur } else { 0.12 };
    let start_fr = if base_had_frost { eff.frost_refract } else { 0.25 };

    let start_cw = if base_had_cond { eff.cond_width } else { 0.005 };
    let start_co = if base_had_cond { eff.cond_opacity } else { 0.0 };
    let start_cb = if base_had_cond { eff.cond_blur } else { 0.15 };
    let start_beads = if base_had_cond { eff.cond_beads } else { 0.20 };

    match base.idle_freeze_scenario {
        IdleFreezeScenario::CornerFrost => {
            eff.frost_mode = FrostMode::from_parts(true, base_had_cond);
            eff.frost_width = lerp(start_fw, start_fw.max(0.44), t).clamp(0.005, 0.50);
            eff.frost_opacity = lerp(start_fo, start_fo.max(0.90), t).clamp(0.0, 1.0);
            eff.frost_blur = lerp(start_fb, start_fb.max(0.72), t).clamp(0.0, 1.5);
            eff.frost_refract = lerp(start_fr, start_fr.max(0.86), t).clamp(0.0, 1.5);
            eff.frost_regrow_speed = eff.frost_regrow_speed.max(lerp(eff.frost_regrow_speed, 0.34, t));
        }
        IdleFreezeScenario::DeepGlaze => {
            eff.frost_mode = FrostMode::Both;
            eff.frost_width = lerp(start_fw, start_fw.max(0.50), t).clamp(0.005, 0.50);
            eff.frost_opacity = lerp(start_fo, start_fo.max(0.95), t).clamp(0.0, 1.0);
            eff.frost_blur = lerp(start_fb, start_fb.max(0.95), t).clamp(0.0, 1.5);
            eff.frost_refract = lerp(start_fr, start_fr.max(1.05), t).clamp(0.0, 1.5);
            eff.frost_prism_strength =
                lerp(eff.frost_prism_strength, eff.frost_prism_strength.max(1.0), t).clamp(0.0, 1.5);
            eff.frost_regrow_speed = eff.frost_regrow_speed.max(lerp(eff.frost_regrow_speed, 0.40, t));

            eff.cond_width = lerp(start_cw, start_cw.max(0.62), t).clamp(0.005, 0.75);
            eff.cond_opacity = lerp(start_co, start_co.max(0.76), t).clamp(0.0, 1.0);
            eff.cond_blur = lerp(start_cb, start_cb.max(1.10), t).clamp(0.0, 1.5);
            eff.cond_beads = lerp(start_beads, start_beads.max(1.15), t).clamp(0.0, 1.5);
            if t > 0.25 {
                eff.frost_drips_enabled = true;
                eff.frost_drips_amount =
                    lerp(eff.frost_drips_amount, eff.frost_drips_amount.max(1.05), t).clamp(0.0, 1.5);
            }
        }
        IdleFreezeScenario::BlizzardFreeze => {
            eff.frost_mode = FrostMode::from_parts(true, base_had_cond);
            eff.frost_width = lerp(start_fw, start_fw.max(0.48), t).clamp(0.005, 0.50);
            eff.frost_opacity = lerp(start_fo, start_fo.max(0.92), t).clamp(0.0, 1.0);
            eff.frost_blur = lerp(start_fb, start_fb.max(0.85), t).clamp(0.0, 1.5);
            eff.frost_refract = lerp(start_fr, start_fr.max(0.95), t).clamp(0.0, 1.5);
            eff.frost_regrow_speed = eff.frost_regrow_speed.max(lerp(eff.frost_regrow_speed, 0.42, t));

            eff.snow_enabled = true;
            let target_snow = ((eff.snow_amount as f32) * 1.85).clamp(480.0, 3200.0);
            let start_snow = if base.snow_enabled {
                eff.snow_amount as f32
            } else {
                40.0
            };
            eff.snow_amount = lerp(start_snow, target_snow.max(start_snow), t).round() as u32;
            eff.snow_speed = lerp(eff.snow_speed, (eff.snow_speed * 1.45).clamp(1.2, 2.4), t);
            let wind_sign = if eff.wind < -1.0 { -1.0 } else { 1.0 };
            eff.wind = (eff.wind + wind_sign * 36.0 * t).clamp(-160.0, 160.0);
            eff.turbulence = (eff.turbulence + 26.0 * t).clamp(0.0, 120.0);
            eff.wind_gusts_enabled = true;
            eff.wind_gust_strength = (eff.wind_gust_strength + 0.45 * t).clamp(0.0, 2.0);
            eff.snow_squalls_enabled = true;
            eff.snow_squall_strength = (eff.snow_squall_strength + 0.40 * t).clamp(0.1, 2.0);
        }
    }
}

/// Applies non-destructive per-frame system reactivities (WASAPI audio, time-of-day mood,
/// live outdoor weather, and idle-freeze scenario) onto a copy of `Settings` without altering saved user preferences.
pub fn apply_system_modulation(
    base: &Settings,
    audio: AudioLevels,
    diurnal: Option<DiurnalMood>,
    weather: Option<&WeatherSnapshot>,
    idle_freeze_progress: f32,
) -> Settings {
    let mut eff = base.clone();

    if base.time_of_day_enabled {
        if let Some(d) = diurnal {
            let k = base.time_of_day_strength.clamp(0.0, 1.0);
            let blend = |mult: f32| 1.0 + (mult - 1.0) * k;
            eff.scene_glow = (eff.scene_glow * blend(d.glow_mult)).clamp(0.0, 2.2);
            eff.halo_opacity = (eff.halo_opacity * blend(d.halo_mult)).clamp(0.0, 0.9);
            eff.snow_opacity = (eff.snow_opacity * blend(d.snow_alpha_mult)).clamp(0.08, 1.0);
            eff.frost_opacity = (eff.frost_opacity * blend(d.frost_mult)).clamp(0.0, 1.0);
            eff.cond_opacity = (eff.cond_opacity * blend(d.frost_mult)).clamp(0.0, 1.0);
            let warm_shift = d.warmth * k;
            if warm_shift.abs() > 0.01 {
                eff.scene_tint_strength =
                    (eff.scene_tint_strength + warm_shift.max(0.0) * 0.25).clamp(0.0, 1.0);
            }
        }
    }

    if base.weather_sync_enabled {
        if let Some(w) = weather.filter(|w| w.ok) {
            let k = base.weather_strength.clamp(0.0, 1.0);
            let wind_sign = if base.wind < -1.0 { -1.0 } else { 1.0 };
            let real_wind = wind_sign * (w.wind_ms * 5.2).clamp(2.0, 88.0);
            eff.wind = eff.wind * (1.0 - 0.72 * k) + real_wind * (0.72 * k);
            eff.turbulence =
                (eff.turbulence + w.wind_ms * 3.0 * k).clamp(0.0, 130.0);
            if eff.wind_gusts_enabled {
                eff.wind_gust_strength =
                    (eff.wind_gust_strength + w.wind_ms * 0.032 * k).clamp(0.0, 2.0);
                eff.wind_updraft_strength =
                    (eff.wind_updraft_strength + w.wind_ms * 0.022 * k).clamp(0.0, 2.0);
            }

            let is_snow_code = matches!(w.weather_code, 71 | 73 | 75 | 77 | 85 | 86);
            let snow_boost = if w.snowfall_cm > 0.05 || is_snow_code {
                (1.0 + (0.45 + w.snowfall_cm * 0.4).min(0.95) * k).min(2.0)
            } else if w.precip_mm > 0.1 {
                1.0 + 0.28 * k
            } else {
                1.0 - 0.18 * k
            };
            eff.snow_amount = ((eff.snow_amount as f32) * snow_boost).clamp(40.0, 8000.0) as u32;
            eff.snow_speed =
                (eff.snow_speed * (1.0 + (w.wind_ms * 0.028).min(0.45) * k)).clamp(0.2, 2.8);

            if w.temp_c <= 0.0 {
                let freeze = ((-w.temp_c) / 14.0).clamp(0.0, 1.0) * k;
                eff.frost_opacity = (eff.frost_opacity * (1.0 + 0.35 * freeze)).clamp(0.0, 1.0);
                eff.frost_crystal_detail =
                    (eff.frost_crystal_detail + 0.22 * freeze).clamp(0.0, 1.0);
                eff.frost_drips_amount =
                    (eff.frost_drips_amount * (1.0 - 0.25 * freeze)).clamp(0.0, 1.5);
            } else if w.temp_c >= 6.0 {
                let thaw = ((w.temp_c - 6.0) / 14.0).clamp(0.0, 1.0) * k;
                eff.frost_opacity = (eff.frost_opacity * (1.0 - 0.50 * thaw)).clamp(0.0, 1.0);
                eff.cond_opacity = (eff.cond_opacity * (1.0 + 0.28 * thaw)).clamp(0.0, 1.0);
                eff.cond_beads = (eff.cond_beads + 0.25 * thaw).clamp(0.0, 1.5);
                eff.frost_drips_amount = (eff.frost_drips_amount + 0.30 * thaw).clamp(0.0, 1.5);
            }
        }
    }

    if base.audio_react_enabled && audio.active {
        let sens = base.audio_react_sensitivity.clamp(0.0, 1.5);
        let mode_gain = match base.audio_react_mode {
            AudioReactMode::Ambient => 0.62,
            AudioReactMode::Rhythm => 1.0,
            AudioReactMode::Spectrum => 1.08,
        };
        let k = sens * mode_gain;

        if base.audio_react_garland {
            // Keep global bloom restrained so per-bulb 16-band spectrum & beat ripples retain crisp contrast
            eff.scene_glow = (eff.scene_glow
                + audio.level * 0.14 * k
                + audio.mid * 0.08 * k
                + audio.pulse * 0.24 * k)
                .clamp(0.0, 2.0);
            eff.halo_opacity = (eff.halo_opacity
                + audio.bass * 0.06 * k
                + audio.pulse * 0.10 * k)
                .clamp(0.0, 0.78);
            eff.glow_scale = (eff.glow_scale
                + audio.bass * 0.10 * k
                + audio.pulse * 0.14 * k)
                .clamp(0.30, 1.75);
            if eff.lens_flare_style != LensFlareStyle::Off {
                eff.lens_flare_strength = (eff.lens_flare_strength
                    + audio.pulse * 0.36 * k
                    + audio.treble * 0.24 * k)
                    .clamp(0.0, 1.65);
            }
            eff.snow_light_reactivity = (eff.snow_light_reactivity
                + audio.pulse * 0.24 * k
                + audio.mid * 0.12 * k)
                .clamp(0.0, 1.7);
        }

        if base.audio_react_snow {
            eff.turbulence = (eff.turbulence + audio.bass * 26.0 * k + audio.mid * 12.0 * k)
                .clamp(0.0, 130.0);
            eff.snow_speed =
                (eff.snow_speed * (1.0 + audio.pulse * 0.22 * k + audio.level * 0.10 * k))
                    .clamp(0.2, 2.8);
        }

        if base.audio_react_sparkle {
            eff.snow_crystal_twinkle =
                (eff.snow_crystal_twinkle + audio.treble * 0.52 * sens).clamp(0.0, 1.0);
        }

        if base.audio_react_glass {
            eff.frost_prism_strength = (eff.frost_prism_strength
                + audio.mid * 0.36 * k
                + audio.treble * 0.34 * k)
                .clamp(0.0, 1.5);
            eff.frost_light_response = (eff.frost_light_response
                + audio.bass * 0.30 * k
                + audio.pulse * 0.26 * k)
                .clamp(0.0, 1.5);
            eff.cond_light_response =
                (eff.cond_light_response + audio.mid * 0.24 * k + audio.pulse * 0.22 * k)
                    .clamp(0.0, 1.5);
            eff.cond_glare_strength = (eff.cond_glare_strength
                + audio.treble * 0.25 * k
                + audio.pulse * 0.22 * k)
                .clamp(0.0, 1.5);
        }
    }

    apply_idle_freeze_modulation(&mut eff, base, idle_freeze_progress);

    eff
}

#[derive(Debug, Clone, Default)]
pub struct UpdateSnapshot {
    pub checked: bool,
    pub checking: bool,
    pub update_available: bool,
    pub latest_tag: String,
    pub release_url: String,
    pub status_text: String,
}

#[derive(serde::Deserialize)]
struct GhReleaseItem {
    #[serde(default)]
    tag_name: String,
    #[serde(default)]
    html_url: String,
    #[serde(default)]
    draft: bool,
}

/// Parses a version tag like `v0.5.0-beta`, `v0.6.0-beta.2`, or `v1.0.0` into a sortable key
/// `(major, minor, patch, is_stable, pre_rank, pre_num)` where stable > rc > beta > alpha.
pub fn parse_release_version(tag: &str) -> Option<(u32, u32, u32, u8, u8, u32)> {
    let trimmed = tag.trim().trim_start_matches(['v', 'V']);
    let (core, pre) = match trimmed.split_once('-') {
        Some((c, p)) => (c, Some(p)),
        None => (trimmed, None),
    };
    let mut nums = core.split('.');
    let major = nums.next()?.parse::<u32>().ok()?;
    let minor = nums.next().unwrap_or("0").parse::<u32>().ok()?;
    let patch = nums.next().unwrap_or("0").parse::<u32>().ok()?;
    let (is_stable, pre_rank, pre_num) = match pre {
        None => (1u8, 255u8, 0u32),
        Some(p) => {
            let low = p.to_ascii_lowercase();
            let rank = if low.starts_with("rc") {
                3
            } else if low.starts_with("beta") {
                2
            } else if low.starts_with("alpha") {
                1
            } else {
                0
            };
            let digits: String = low.chars().filter(|c| c.is_ascii_digit()).collect();
            let num = digits.parse::<u32>().unwrap_or(0);
            (0u8, rank, num)
        }
    };
    Some((major, minor, patch, is_stable, pre_rank, pre_num))
}

pub fn is_newer_release_tag(current_tag: &str, remote_tag: &str) -> bool {
    match (
        parse_release_version(current_tag),
        parse_release_version(remote_tag),
    ) {
        (Some(cur), Some(rem)) => rem > cur,
        _ => false,
    }
}

pub struct UpdateChecker {
    state: Arc<Mutex<UpdateSnapshot>>,
}

impl UpdateChecker {
    pub fn new() -> Self {
        Self {
            state: Arc::new(Mutex::new(UpdateSnapshot::default())),
        }
    }

    pub fn snapshot(&self) -> UpdateSnapshot {
        self.state.lock().map(|s| s.clone()).unwrap_or_default()
    }

    pub fn check_async(&self) {
        {
            let Ok(mut guard) = self.state.lock() else {
                return;
            };
            if guard.checking {
                return;
            }
            guard.checking = true;
            guard.status_text = "Проверяю релизы на GitHub...".to_owned();
        }

        let shared = Arc::clone(&self.state);
        let _ = thread::Builder::new()
            .name("ambientdesk-updater".to_owned())
            .spawn(move || {
                let path = format!("/repos/{APP_GITHUB_REPO}/releases?per_page=5");
                let res = winhttp_get("api.github.com", &path).and_then(|body| {
                    let items: Vec<GhReleaseItem> = serde_json::from_str(&body)
                        .map_err(|_| "Некорректный ответ GitHub API".to_owned())?;
                    Ok(items)
                });

                if let Ok(mut guard) = shared.lock() {
                    guard.checking = false;
                    guard.checked = true;
                    match res {
                        Ok(items) => {
                            let latest = items
                                .into_iter()
                                .filter(|it| !it.draft && !it.tag_name.trim().is_empty())
                                .max_by_key(|it| parse_release_version(&it.tag_name));
                            if let Some(rel) = latest {
                                let safe_url = if rel
                                    .html_url
                                    .starts_with("https://github.com/Nyashers/AmbientDesk")
                                {
                                    rel.html_url
                                } else {
                                    APP_RELEASES_URL.to_owned()
                                };
                                guard.latest_tag = rel.tag_name.clone();
                                guard.release_url = safe_url;
                                if is_newer_release_tag(APP_CURRENT_TAG, &rel.tag_name) {
                                    guard.update_available = true;
                                    guard.status_text =
                                        format!("Доступно обновление: {}", rel.tag_name);
                                } else {
                                    guard.update_available = false;
                                    guard.status_text =
                                        format!("Актуальная версия ({APP_VERSION})");
                                }
                            } else {
                                guard.update_available = false;
                                guard.status_text = format!("Актуальная версия ({APP_VERSION})");
                            }
                        }
                        Err(e) => {
                            guard.status_text = format!("Не удалось проверить: {e}");
                        }
                    }
                }
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diurnal_mood_phases_cover_24h() {
        let morning = compute_diurnal_mood_at(8, 0);
        assert_eq!(morning.phase_label, "Утро");
        let day = compute_diurnal_mood_at(13, 30);
        assert_eq!(day.phase_label, "День");
        let evening = compute_diurnal_mood_at(19, 15);
        assert_eq!(evening.phase_label, "Вечер");
        let night = compute_diurnal_mood_at(23, 45);
        assert_eq!(night.phase_label, "Ночь");
        assert!(evening.glow_mult > day.glow_mult);
    }

    #[test]
    fn modulation_does_not_alter_when_disabled() {
        let base = Settings::default();
        let eff = apply_system_modulation(
            &base,
            AudioLevels {
                bass: 0.9,
                mid: 0.8,
                treble: 0.85,
                level: 0.9,
                pulse: 0.9,
                active: true,
                ..AudioLevels::default()
            },
            Some(compute_diurnal_mood_at(20, 0)),
            None,
            0.0,
        );
        assert_eq!(eff.scene_glow, base.scene_glow);
        assert_eq!(eff.snow_amount, base.snow_amount);
    }

    #[test]
    fn idle_freeze_progress_ramps_thaws_and_respects_fullscreen_pause() {
        let mut s = Settings::default();
        s.idle_freeze_enabled = true;
        s.idle_freeze_delay_sec = 30;
        s.idle_freeze_duration_sec = 20;
        s.idle_freeze_thaw_on_input = true;

        // Before delay: stays at 0
        let mut p = step_idle_freeze_progress(0.0, 15.0, 0.25, &s, false, false);
        assert_eq!(p, 0.0);

        // Past delay: advances smoothly at 1/20 per second
        for _ in 0..40 {
            p = step_idle_freeze_progress(p, 45.0, 0.25, &s, false, false);
        }
        assert!((p - 0.5).abs() < 0.02, "expected ~0.5 after 10s, got {p}");

        // Fullscreen game pauses and thaws progress back toward 0
        let p_fs = step_idle_freeze_progress(p, 90.0, 0.25, &s, false, true);
        assert!(p_fs < p, "fullscreen pause must reduce idle freeze progress");

        // Returning user input thaws faster when thaw_on_input is enabled than when disabled
        let p_fast = step_idle_freeze_progress(p, 0.1, 0.25, &s, false, false);
        s.idle_freeze_thaw_on_input = false;
        let p_slow = step_idle_freeze_progress(p, 0.1, 0.25, &s, false, false);
        assert!(p_fast < p_slow && p_slow < p);

        // Test mode ramps even with idle_sec = 0 and idle_freeze_enabled = false
        s.idle_freeze_enabled = false;
        let p_test = step_idle_freeze_progress(0.0, 0.0, 0.25, &s, true, false);
        assert!(p_test > 0.02);
    }

    #[test]
    fn idle_freeze_scenarios_emerge_smoothly_even_from_frost_off() {
        let mut base = Settings::default();
        base.frost_mode = FrostMode::Off;
        base.idle_freeze_scenario = IdleFreezeScenario::CornerFrost;

        // Tiny progress must not jump straight to base.frost_width (0.24)
        let early = apply_system_modulation(&base, AudioLevels::default(), None, None, 0.08);
        assert_eq!(early.frost_mode, FrostMode::Frost);
        assert!(
            early.frost_width < 0.05 && early.frost_opacity < 0.05,
            "frost must creep smoothly from corners, got w={} op={}",
            early.frost_width,
            early.frost_opacity
        );

        let full_corner = apply_system_modulation(&base, AudioLevels::default(), None, None, 1.0);
        assert!(full_corner.frost_width >= 0.43 && full_corner.frost_opacity >= 0.89);

        base.idle_freeze_scenario = IdleFreezeScenario::DeepGlaze;
        let full_glaze = apply_system_modulation(&base, AudioLevels::default(), None, None, 1.0);
        assert_eq!(full_glaze.frost_mode, FrostMode::Both);
        assert!(full_glaze.cond_opacity >= 0.75 && full_glaze.frost_drips_enabled);

        base.idle_freeze_scenario = IdleFreezeScenario::BlizzardFreeze;
        let full_bliz = apply_system_modulation(&base, AudioLevels::default(), None, None, 1.0);
        assert!(full_bliz.snow_enabled && full_bliz.snow_amount > base.snow_amount);
        assert!(full_bliz.wind.abs() > base.wind.abs());
    }

    #[test]
    fn release_tag_comparison_handles_betas_and_stable() {
        assert!(is_newer_release_tag("v0.5.0-beta", "v0.6.0-beta"));
        assert!(is_newer_release_tag("v0.5.0-beta", "v0.5.0"));
        assert!(is_newer_release_tag("v0.5.0-beta", "v0.5.0-beta.2"));
        assert!(is_newer_release_tag("v0.5.0-beta", "v1.0.0"));
        assert!(!is_newer_release_tag("v0.5.0-beta", "v0.5.0-beta"));
        assert!(!is_newer_release_tag("v0.5.0-beta", "v0.4.9"));
    }
}
