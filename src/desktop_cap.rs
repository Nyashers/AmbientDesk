use std::time::{Duration, Instant};
use windows::core::{Interface, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, GENERIC_ALL, LUID};
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_UNKNOWN, D3D_FEATURE_LEVEL_11_0};
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, ID3D11Device5, ID3D11DeviceContext, ID3D11DeviceContext4,
    ID3D11Fence, ID3D11Resource, ID3D11Texture2D, D3D11_BIND_RENDER_TARGET,
    D3D11_BIND_SHADER_RESOURCE, D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT,
    D3D11_MAPPED_SUBRESOURCE, D3D11_MAP_READ, D3D11_RESOURCE_MISC_SHARED,
    D3D11_RESOURCE_MISC_SHARED_NTHANDLE, D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC,
    D3D11_USAGE_DEFAULT, D3D11_USAGE_STAGING,
};
use windows::Win32::Graphics::Direct3D12::{
    ID3D12DeviceChild, ID3D12Fence, ID3D12Resource, D3D12_FENCE_FLAG_SHARED,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_B8G8R8A8_UNORM_SRGB, DXGI_MODE_ROTATION,
    DXGI_MODE_ROTATION_ROTATE180, DXGI_MODE_ROTATION_ROTATE270, DXGI_MODE_ROTATION_ROTATE90,
    DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, IDXGIAdapter, IDXGIAdapter1, IDXGIFactory1, IDXGIOutput1,
    IDXGIOutputDuplication, IDXGIResource1, DXGI_ERROR_ACCESS_LOST, DXGI_ERROR_WAIT_TIMEOUT,
    DXGI_OUTDUPL_FRAME_INFO, DXGI_SHARED_RESOURCE_READ, DXGI_SHARED_RESOURCE_WRITE,
};
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC,
    SelectObject, SetStretchBltMode, StretchBlt, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
    DIB_RGB_COLORS, HALFTONE, HGDIOBJ, SRCCOPY,
};

use crate::gpu::make_tex_bind_group;

/// Rotation of the raw DXGI Desktop Duplication scanout surface relative to the upright
/// Windows desktop coordinate space. Matches the rotation code passed in `FrameUniforms::u25.w`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u32)]
pub enum DesktopRotation {
    #[default]
    Identity = 0,
    Rotate90 = 1,
    Rotate180 = 2,
    Rotate270 = 3,
}

impl DesktopRotation {
    pub fn from_dxgi(r: DXGI_MODE_ROTATION) -> Self {
        if r == DXGI_MODE_ROTATION_ROTATE90 {
            Self::Rotate90
        } else if r == DXGI_MODE_ROTATION_ROTATE180 {
            Self::Rotate180
        } else if r == DXGI_MODE_ROTATION_ROTATE270 {
            Self::Rotate270
        } else {
            Self::Identity
        }
    }

    pub fn degrees(self) -> u32 {
        match self {
            Self::Identity => 0,
            Self::Rotate90 => 90,
            Self::Rotate180 => 180,
            Self::Rotate270 => 270,
        }
    }
}

/// If a virtual/driver output already pre-rotates the acquired texture to match the desktop's
/// portrait/landscape orientation, skip redundant 90/270 rotation so the image stays upright.
pub fn effective_blit_rotation(
    rot: DesktopRotation,
    src_w: u32,
    src_h: u32,
    dst_w: u32,
    dst_h: u32,
) -> DesktopRotation {
    if matches!(rot, DesktopRotation::Rotate90 | DesktopRotation::Rotate270)
        && src_w != src_h
        && dst_w != dst_h
        && (src_w > src_h) == (dst_w > dst_h)
    {
        DesktopRotation::Identity
    } else {
        rot
    }
}

/// Maps an upright destination pixel `(dx, dy)` in `dst_w x dst_h` to the corresponding raw
/// DXGI scanout pixel `(sx, sy)` in `src_w x src_h`. Exact integer mirror of `fs_desktop_blit`.
pub fn map_rotated_pixel(
    dx: usize,
    dy: usize,
    dst_w: usize,
    dst_h: usize,
    src_w: usize,
    src_h: usize,
    rot: DesktopRotation,
) -> (usize, usize) {
    let dw = dst_w.max(1);
    let dh = dst_h.max(1);
    let sw = src_w.max(1);
    let sh = src_h.max(1);
    let (sx, sy) = match rot {
        DesktopRotation::Identity => ((dx * sw) / dw, (dy * sh) / dh),
        DesktopRotation::Rotate90 => ((dy * sw) / dh, ((dw - 1 - dx.min(dw - 1)) * sh) / dw),
        DesktopRotation::Rotate180 => (
            ((dw - 1 - dx.min(dw - 1)) * sw) / dw,
            ((dh - 1 - dy.min(dh - 1)) * sh) / dh,
        ),
        DesktopRotation::Rotate270 => (((dh - 1 - dy.min(dh - 1)) * sw) / dh, (dx * sh) / dw),
    };
    (sx.min(sw - 1), sy.min(sh - 1))
}

/// Computes pixel overlap area between `target_rect` `(x, y, w, h)` and a DXGI output rect.
pub fn rect_overlap_area(
    target_rect: (i32, i32, u32, u32),
    b_left: i32,
    b_top: i32,
    b_right: i32,
    b_bottom: i32,
) -> i64 {
    let a_left = target_rect.0 as i64;
    let a_top = target_rect.1 as i64;
    let a_right = a_left + target_rect.2 as i64;
    let a_bottom = a_top + target_rect.3 as i64;
    let ox = (a_right.min(b_right as i64) - a_left.max(b_left as i64)).max(0);
    let oy = (a_bottom.min(b_bottom as i64) - a_top.max(b_top as i64)).max(0);
    ox * oy
}

/// Cross-API DX11->DX12 fence values to stage on `wgpu::Queue` around the frame submit.
pub struct PendingDx12Sync {
    pub wait_fence: ID3D12Fence,
    pub wait_value: u64,
    pub signal_fence: ID3D12Fence,
    pub signal_value: u64,
}

struct Dx12SharedTex {
    _shared_tex_11: ID3D11Texture2D,
    shared_res_11: ID3D11Resource,
    _wgpu_tex: wgpu::Texture,
    bg: wgpu::BindGroup,
    w: u32,
    h: u32,
}

struct Dx12Interop {
    ctx4: ID3D11DeviceContext4,
    dev5: ID3D11Device5,
    cap_fence_11: ID3D11Fence,
    cap_fence_12: ID3D12Fence,
    done_fence_11: ID3D11Fence,
    done_fence_12: ID3D12Fence,
    cap_val: u64,
    done_val: u64,
    shared: Option<Dx12SharedTex>,
}

struct DuplInner {
    device: ID3D11Device,
    ctx: ID3D11DeviceContext,
    dupl: IDXGIOutputDuplication,
    luid_matches: bool,
    rotation: DesktopRotation,
    staging: Option<ID3D11Texture2D>,
    staging_w: u32,
    staging_h: u32,
}

/// Captures a Windows monitor desktop under its overlay via DXGI Desktop Duplication
/// (zero-copy D3D11->DX12 shared texture with cross-API fences and GPU rotation when on the same
/// adapter LUID, rotated staging fallback across adapters, plus live ~20 Hz GDI fallback when DXGI
/// is unavailable). Requires `WDA_EXCLUDEFROMCAPTURE` on the overlay to avoid feedback loops.
pub struct DesktopCapturer {
    inner: Option<DuplInner>,
    interop: Option<Dx12Interop>,
    monitor_rect: (i32, i32, u32, u32),
    zero_copy_failed: bool,
    active_blit_rotation: DesktopRotation,
    last_gdi_ok: bool,
    cpu_downscale_buf: Vec<u8>,
    last_target_size: (u32, u32),
    last_init_attempt: Option<Instant>,
    last_gdi_attempt: Option<Instant>,
    last_upload: Option<Instant>,
    pub has_valid_frame: bool,
    pub last_status: &'static str,
}

impl DesktopCapturer {
    pub fn new_for_monitor(monitor_rect: (i32, i32, u32, u32)) -> Self {
        Self {
            inner: None,
            interop: None,
            monitor_rect,
            zero_copy_failed: false,
            active_blit_rotation: DesktopRotation::Identity,
            last_gdi_ok: false,
            cpu_downscale_buf: Vec::new(),
            last_target_size: (0, 0),
            last_init_attempt: None,
            last_gdi_attempt: None,
            last_upload: None,
            has_valid_frame: false,
            last_status: "disabled",
        }
    }

    pub fn active_blit_rotation_u32(&self) -> u32 {
        self.active_blit_rotation as u32
    }

    pub fn rotation_degrees(&self) -> u32 {
        self.inner
            .as_ref()
            .map(|i| i.rotation.degrees())
            .unwrap_or(0)
    }

    pub fn set_monitor_rect(&mut self, device: Option<&wgpu::Device>, rect: (i32, i32, u32, u32)) {
        if self.monitor_rect != rect {
            self.shutdown(device);
            self.monitor_rect = rect;
        }
    }

    pub fn invalidate(&mut self) {
        self.has_valid_frame = false;
        self.last_upload = None;
        self.last_gdi_attempt = None;
    }

    pub fn shutdown(&mut self, device: Option<&wgpu::Device>) {
        if self.interop.is_some() {
            if let Some(dev) = device {
                let _ = dev.poll(wgpu::PollType::Wait {
                    submission_index: None,
                    timeout: Some(Duration::from_millis(50)),
                });
            }
        }
        self.interop = None;
        self.inner = None;
        self.active_blit_rotation = DesktopRotation::Identity;
        self.last_gdi_ok = false;
        self.last_init_attempt = None;
        self.last_gdi_attempt = None;
        self.last_upload = None;
        self.last_target_size = (0, 0);
        self.has_valid_frame = false;
        self.last_status = "disabled";
    }

    pub fn freeze_snapshot(&mut self) -> bool {
        if self.has_valid_frame {
            self.last_status = "frozen_snapshot";
            true
        } else {
            self.last_status = "disabled";
            false
        }
    }

    fn ensure_dupl(&mut self, device: &wgpu::Device) -> bool {
        if self.inner.is_some() {
            return true;
        }
        let retry_interval = if self.has_valid_frame && self.last_gdi_ok {
            Duration::from_millis(3000)
        } else {
            Duration::from_millis(1200)
        };
        if let Some(prev) = self.last_init_attempt {
            if prev.elapsed() < retry_interval {
                return false;
            }
        }
        self.last_init_attempt = Some(Instant::now());
        let d3d12_luid = unsafe {
            device
                .as_hal::<wgpu::hal::api::Dx12>()
                .map(|dx12_dev| dx12_dev.raw_device().GetAdapterLuid())
        };
        match init_duplication_for_monitor(d3d12_luid, self.monitor_rect) {
            Ok(d) => {
                if self.interop.is_some() {
                    let _ = device.poll(wgpu::PollType::Wait {
                        submission_index: None,
                        timeout: Some(Duration::from_millis(50)),
                    });
                    self.interop = None;
                }
                self.inner = Some(d);
                self.last_status = "dxgi_ready";
                true
            }
            Err(_) => {
                if !self.has_valid_frame {
                    self.last_status = "dxgi_unavailable";
                }
                false
            }
        }
    }

    /// Updates `target_tex` (`Bgra8Unorm`, `target_w x target_h`) when desktop pixels arrive.
    /// Returns `(desktop_ready, optional_dx12_sync)`.
    #[allow(clippy::too_many_arguments)]
    pub fn update_into_desktop_tex(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        tex_samp_bgl: &wgpu::BindGroupLayout,
        linear_samp: &wgpu::Sampler,
        uniform_bg: &wgpu::BindGroup,
        blit_pipeline: &wgpu::RenderPipeline,
        target_tex: &wgpu::Texture,
        target_view: &wgpu::TextureView,
        target_w: u32,
        target_h: u32,
    ) -> (bool, Option<PendingDx12Sync>) {
        if target_w == 0 || target_h == 0 {
            return (false, None);
        }

        let size_changed = self.last_target_size != (target_w, target_h);
        if size_changed && self.has_valid_frame {
            // When RenderQuality changes on a static desktop, re-blit directly from GPU shared tex
            // if available, or invalidate so Tier 2/3 immediately refills at the new resolution.
            if let Some(shared) = self.interop.as_ref().and_then(|io| io.shared.as_ref()) {
                let raw_rot = self
                    .inner
                    .as_ref()
                    .map(|i| i.rotation)
                    .unwrap_or(DesktopRotation::Identity);
                self.active_blit_rotation =
                    effective_blit_rotation(raw_rot, shared.w, shared.h, target_w, target_h);
                record_desktop_blit(encoder, blit_pipeline, uniform_bg, &shared.bg, target_view);
                self.last_target_size = (target_w, target_h);
                self.last_status = "dxgi_zero_copy";
                return (true, None);
            }
            self.has_valid_frame = false;
        }

        // Throttle active polling (~80 Hz) so 60 FPS window dragging stays smooth,
        // while static screens exit fast on DXGI_ERROR_WAIT_TIMEOUT without GPU copies.
        if self.has_valid_frame && !size_changed {
            if let Some(last) = self.last_upload {
                if last.elapsed() < Duration::from_millis(12) {
                    return (true, None);
                }
            }
        }

        // Never block the D3D11 GPU engine on a cross-API Wait while DX12 is still reading
        // `shared_res_11`: if the previous DX12 frame has not completed yet, skip capture for
        // this frame and reuse the last desktop texture (eliminates D3D11<->DX12 TDR deadlocks).
        if let Some(io) = self.interop.as_ref() {
            if io.done_val > 0 {
                let completed = unsafe { io.done_fence_12.GetCompletedValue() };
                if completed != u64::MAX && completed < io.done_val {
                    return (self.has_valid_frame, None);
                }
            }
        }

        let mut pending_sync = None;

        if self.ensure_dupl(device) {
            let mut need_reinit = false;
            let mut captured_now = false;

            if let Some(inner) = self.inner.as_mut() {
                let mut frame_info = DXGI_OUTDUPL_FRAME_INFO::default();
                let mut desktop_res = None;
                let timeout_ms = if self.has_valid_frame { 0 } else { 8 };
                let acq = unsafe {
                    inner
                        .dupl
                        .AcquireNextFrame(timeout_ms, &mut frame_info, &mut desktop_res)
                };

                match acq {
                    Ok(()) => {
                        let has_image_update = frame_info.LastPresentTime != 0
                            || frame_info.AccumulatedFrames > 0
                            || !self.has_valid_frame;
                        if has_image_update {
                            if let Some(res) = desktop_res {
                                if let Ok(src_tex) = res.cast::<ID3D11Texture2D>() {
                                    let mut desc = D3D11_TEXTURE2D_DESC::default();
                                    unsafe { src_tex.GetDesc(&mut desc) };
                                    if (desc.Format == DXGI_FORMAT_B8G8R8A8_UNORM
                                        || desc.Format == DXGI_FORMAT_B8G8R8A8_UNORM_SRGB)
                                        && desc.Width > 0
                                        && desc.Height > 0
                                    {
                                        // Release borrow of `inner` cleanly via split check or raw clone
                                        let inner_dev = inner.device.clone();
                                        let inner_ctx = inner.ctx.clone();
                                        let luid_ok = inner.luid_matches;
                                        let eff_rot = effective_blit_rotation(
                                            inner.rotation,
                                            desc.Width,
                                            desc.Height,
                                            target_w,
                                            target_h,
                                        );

                                        if luid_ok && !self.zero_copy_failed {
                                            if self.interop.is_none() {
                                                match init_dx12_interop(
                                                    &inner_dev, &inner_ctx, device,
                                                ) {
                                                    Some(io) => self.interop = Some(io),
                                                    None => self.zero_copy_failed = true,
                                                }
                                            }
                                            if let Some(io) = self.interop.as_mut() {
                                                if let Some(sync) = copy_dupl_zero_copy(
                                                    io,
                                                    device,
                                                    encoder,
                                                    tex_samp_bgl,
                                                    linear_samp,
                                                    uniform_bg,
                                                    blit_pipeline,
                                                    target_view,
                                                    &src_tex,
                                                    desc.Width,
                                                    desc.Height,
                                                ) {
                                                    self.active_blit_rotation = eff_rot;
                                                    pending_sync = Some(sync);
                                                    self.has_valid_frame = true;
                                                    self.last_upload = Some(Instant::now());
                                                    self.last_target_size = (target_w, target_h);
                                                    self.last_status = "dxgi_zero_copy";
                                                    captured_now = true;
                                                } else {
                                                    let _ = device.poll(wgpu::PollType::Wait {
                                                        submission_index: None,
                                                        timeout: Some(Duration::from_millis(50)),
                                                    });
                                                    self.interop = None;
                                                    self.zero_copy_failed = true;
                                                }
                                            }
                                        }

                                        if !captured_now {
                                            if let Some(inner_mut) = self.inner.as_mut() {
                                                if copy_dupl_staging_to_wgpu(
                                                    inner_mut,
                                                    &src_tex,
                                                    desc.Width,
                                                    desc.Height,
                                                    desc.Format,
                                                    eff_rot,
                                                    queue,
                                                    target_tex,
                                                    target_w,
                                                    target_h,
                                                    &mut self.cpu_downscale_buf,
                                                ) {
                                                    self.active_blit_rotation =
                                                        DesktopRotation::Identity;
                                                    self.has_valid_frame = true;
                                                    self.last_upload = Some(Instant::now());
                                                    self.last_target_size = (target_w, target_h);
                                                    self.last_status = "dxgi_staging";
                                                    captured_now = true;
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        if let Some(inner_mut) = self.inner.as_mut() {
                            if unsafe { inner_mut.dupl.ReleaseFrame() }.is_err() {
                                need_reinit = true;
                            }
                        }
                    }
                    Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => {}
                    Err(e) if e.code() == DXGI_ERROR_ACCESS_LOST => {
                        need_reinit = true;
                    }
                    Err(_) => {
                        need_reinit = true;
                    }
                }
            }

            if need_reinit {
                if captured_now {
                    // `encoder` already references `io.shared` and `pending_sync` for this submit;
                    // drop only `inner` so duplication re-initializes cleanly on a subsequent frame.
                    self.inner = None;
                    self.last_status = "dxgi_reinit";
                } else {
                    let _ = device.poll(wgpu::PollType::Wait {
                        submission_index: None,
                        timeout: Some(Duration::from_millis(50)),
                    });
                    self.interop = None;
                    self.inner = None;
                    self.last_status = "dxgi_reinit";
                }
            }

            if captured_now || self.has_valid_frame {
                return (true, pending_sync);
            }
        }

        // Tier 3 GDI fallback:
        // - When DXGI is active (`inner.is_some()`), only take a one-shot initial seed while
        //   waiting for the first dirty desktop present.
        // - When DXGI is unavailable (`inner.is_none()`), refresh smoothly at ~20 Hz so secondary
        //   or virtual monitors never freeze on a stale screenshot (backing off to 1 s if GDI fails).
        let want_gdi = !self.has_valid_frame || self.inner.is_none();
        let gdi_interval = if self.inner.is_none() && self.last_gdi_ok {
            Duration::from_millis(50)
        } else if self.inner.is_some() {
            Duration::from_millis(500)
        } else {
            Duration::from_millis(1000)
        };
        let gdi_due = self
            .last_gdi_attempt
            .is_none_or(|t| t.elapsed() >= gdi_interval);
        if want_gdi && gdi_due {
            self.last_gdi_attempt = Some(Instant::now());
            let ok = try_gdi_snapshot(queue, target_tex, target_w, target_h, self.monitor_rect);
            self.last_gdi_ok = ok;
            if ok {
                self.active_blit_rotation = DesktopRotation::Identity;
                self.has_valid_frame = true;
                self.last_upload = Some(Instant::now());
                self.last_target_size = (target_w, target_h);
                if self.inner.is_some() {
                    self.last_status = "dxgi_seeded";
                } else {
                    self.last_status = "gdi_fallback";
                }
            } else if self.inner.is_none() && !self.has_valid_frame {
                self.last_status = "dxgi_unavailable";
            }
        }

        (self.has_valid_frame, pending_sync)
    }
}

fn record_desktop_blit(
    encoder: &mut wgpu::CommandEncoder,
    blit_pipeline: &wgpu::RenderPipeline,
    uniform_bg: &wgpu::BindGroup,
    src_bg: &wgpu::BindGroup,
    target_view: &wgpu::TextureView,
) {
    let mut rp = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("desktop_blit_pass"),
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
    });
    rp.set_pipeline(blit_pipeline);
    rp.set_bind_group(0, uniform_bg, &[]);
    rp.set_bind_group(1, src_bg, &[]);
    rp.draw(0..3, 0..1);
}

fn init_dx12_interop(
    dev11: &ID3D11Device,
    ctx11: &ID3D11DeviceContext,
    wgpu_device: &wgpu::Device,
) -> Option<Dx12Interop> {
    let dev5: ID3D11Device5 = dev11.cast().ok()?;
    let ctx4: ID3D11DeviceContext4 = ctx11.cast().ok()?;
    let dx12_dev_guard = unsafe { wgpu_device.as_hal::<wgpu::hal::api::Dx12>() }?;
    let raw12 = dx12_dev_guard.raw_device();

    let cap_fence_12: ID3D12Fence =
        unsafe { raw12.CreateFence(0, D3D12_FENCE_FLAG_SHARED) }.ok()?;
    let done_fence_12: ID3D12Fence =
        unsafe { raw12.CreateFence(0, D3D12_FENCE_FLAG_SHARED) }.ok()?;

    let cap_child: ID3D12DeviceChild = cap_fence_12.cast().ok()?;
    let done_child: ID3D12DeviceChild = done_fence_12.cast().ok()?;

    let cap_h = unsafe {
        raw12.CreateSharedHandle(&cap_child, None, GENERIC_ALL.0, PCWSTR::null())
    }
    .ok()?;
    let mut cap_fence_11: Option<ID3D11Fence> = None;
    let cap_res = unsafe { dev5.OpenSharedFence(cap_h, &mut cap_fence_11) };
    unsafe {
        let _ = CloseHandle(cap_h);
    }
    cap_res.ok()?;
    let cap_fence_11 = cap_fence_11?;

    let done_h = unsafe {
        raw12.CreateSharedHandle(&done_child, None, GENERIC_ALL.0, PCWSTR::null())
    }
    .ok()?;
    let mut done_fence_11: Option<ID3D11Fence> = None;
    let done_res = unsafe { dev5.OpenSharedFence(done_h, &mut done_fence_11) };
    unsafe {
        let _ = CloseHandle(done_h);
    }
    done_res.ok()?;
    let done_fence_11 = done_fence_11?;

    Some(Dx12Interop {
        ctx4,
        dev5,
        cap_fence_11,
        cap_fence_12,
        done_fence_11,
        done_fence_12,
        cap_val: 0,
        done_val: 0,
        shared: None,
    })
}

#[allow(clippy::too_many_arguments)]
fn copy_dupl_zero_copy(
    io: &mut Dx12Interop,
    device: &wgpu::Device,
    encoder: &mut wgpu::CommandEncoder,
    tex_samp_bgl: &wgpu::BindGroupLayout,
    linear_samp: &wgpu::Sampler,
    uniform_bg: &wgpu::BindGroup,
    blit_pipeline: &wgpu::RenderPipeline,
    target_view: &wgpu::TextureView,
    src_tex: &ID3D11Texture2D,
    src_w: u32,
    src_h: u32,
) -> Option<PendingDx12Sync> {
    let need_tex = io
        .shared
        .as_ref()
        .is_none_or(|s| s.w != src_w || s.h != src_h);

    if need_tex {
        if io.shared.is_some() {
            let _ = device.poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: Some(Duration::from_millis(50)),
            });
            io.shared = None;
        }
        let desc = D3D11_TEXTURE2D_DESC {
            Width: src_w,
            Height: src_h,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: (D3D11_BIND_SHADER_RESOURCE | D3D11_BIND_RENDER_TARGET).0 as u32,
            CPUAccessFlags: 0,
            MiscFlags: (D3D11_RESOURCE_MISC_SHARED_NTHANDLE | D3D11_RESOURCE_MISC_SHARED).0
                as u32,
        };
        let mut tex11_opt: Option<ID3D11Texture2D> = None;
        unsafe { io.dev5.CreateTexture2D(&desc, None, Some(&mut tex11_opt)) }.ok()?;
        let tex11 = tex11_opt?;
        let shared_res_11: ID3D11Resource = tex11.cast().ok()?;
        let dxgi_res: IDXGIResource1 = tex11.cast().ok()?;
        let access = (DXGI_SHARED_RESOURCE_READ | DXGI_SHARED_RESOURCE_WRITE).0;
        let nt_handle = unsafe { dxgi_res.CreateSharedHandle(None, access, PCWSTR::null()) }.ok()?;

        let res12_opt: Option<ID3D12Resource> = {
            let mut out: Option<ID3D12Resource> = None;
            let open_res = if let Some(dx12_dev) =
                unsafe { device.as_hal::<wgpu::hal::api::Dx12>() }
            {
                unsafe { dx12_dev.raw_device().OpenSharedHandle(nt_handle, &mut out) }
            } else {
                Err(windows::core::Error::from(DXGI_ERROR_ACCESS_LOST))
            };
            unsafe {
                let _ = CloseHandle(nt_handle);
            }
            open_res.ok()?;
            out
        };
        let res12 = res12_opt?;
        let extent = wgpu::Extent3d {
            width: src_w,
            height: src_h,
            depth_or_array_layers: 1,
        };
        let hal_tex = unsafe {
            wgpu::hal::dx12::Device::texture_from_raw(
                res12,
                wgpu::TextureFormat::Bgra8Unorm,
                wgpu::TextureDimension::D2,
                extent,
                1,
                1,
            )
        };
        let wgpu_tex = unsafe {
            device.create_texture_from_hal::<wgpu::hal::api::Dx12>(
                hal_tex,
                &wgpu::TextureDescriptor {
                    label: Some("dxgi_shared_tex"),
                    size: extent,
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: wgpu::TextureFormat::Bgra8Unorm,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                },
                wgpu::TextureUses::UNINITIALIZED,
            )
        };
        let view = wgpu_tex.create_view(&wgpu::TextureViewDescriptor::default());
        let bg = make_tex_bind_group(device, tex_samp_bgl, "dxgi_shared_bg", &view, linear_samp);
        io.shared = Some(Dx12SharedTex {
            _shared_tex_11: tex11,
            shared_res_11,
            _wgpu_tex: wgpu_tex,
            bg,
            w: src_w,
            h: src_h,
        });
    }

    let shared = io.shared.as_ref()?;
    let src_res: ID3D11Resource = src_tex.cast().ok()?;

    if io.done_val > 0 {
        unsafe { io.ctx4.Wait(&io.done_fence_11, io.done_val) }.ok()?;
    }
    unsafe {
        io.ctx4.CopyResource(&shared.shared_res_11, &src_res);
    }
    io.cap_val += 1;
    unsafe { io.ctx4.Signal(&io.cap_fence_11, io.cap_val) }.ok()?;
    unsafe { io.ctx4.Flush() };

    record_desktop_blit(encoder, blit_pipeline, uniform_bg, &shared.bg, target_view);

    io.done_val += 1;
    Some(PendingDx12Sync {
        wait_fence: io.cap_fence_12.clone(),
        wait_value: io.cap_val,
        signal_fence: io.done_fence_12.clone(),
        signal_value: io.done_val,
    })
}

fn init_duplication_for_monitor(
    target_luid: Option<LUID>,
    target_rect: (i32, i32, u32, u32),
) -> windows::core::Result<DuplInner> {
    let factory: IDXGIFactory1 = unsafe { CreateDXGIFactory1()? };

    let mut chosen: Option<(IDXGIAdapter1, IDXGIOutput1)> = None;
    let mut best_overlap: i64 = 0;
    let mut fallback: Option<(IDXGIAdapter1, IDXGIOutput1)> = None;
    let want_primary = target_rect.0 == 0 && target_rect.1 == 0;

    let mut a_idx = 0u32;
    'adapters: while let Ok(adapter) = unsafe { factory.EnumAdapters1(a_idx) } {
        let mut o_idx = 0u32;
        while let Ok(output) = unsafe { adapter.EnumOutputs(o_idx) } {
            if let Ok(desc) = unsafe { output.GetDesc() } {
                if desc.AttachedToDesktop.as_bool() {
                    if let Ok(out1) = output.cast::<IDXGIOutput1>() {
                        let r = desc.DesktopCoordinates;
                        let rw = (r.right - r.left).max(0) as u32;
                        let rh = (r.bottom - r.top).max(0) as u32;
                        if r.left == target_rect.0
                            && r.top == target_rect.1
                            && rw == target_rect.2
                            && rh == target_rect.3
                        {
                            chosen = Some((adapter.clone(), out1));
                            break 'adapters;
                        }
                        let ov = rect_overlap_area(target_rect, r.left, r.top, r.right, r.bottom);
                        if ov > best_overlap {
                            best_overlap = ov;
                            chosen = Some((adapter.clone(), out1.clone()));
                        }
                        if want_primary && r.left == 0 && r.top == 0 && fallback.is_none() {
                            fallback = Some((adapter.clone(), out1));
                        } else if want_primary && fallback.is_none() {
                            fallback = Some((adapter.clone(), out1));
                        }
                    }
                }
            }
            o_idx += 1;
        }
        a_idx += 1;
    }

    let (adapter1, output1) = chosen
        .or(fallback)
        .ok_or_else(|| windows::core::Error::from(DXGI_ERROR_ACCESS_LOST))?;
    let adapter_desc = unsafe { adapter1.GetDesc1()? };
    let luid_matches = target_luid.is_some_and(|l| {
        l.LowPart == adapter_desc.AdapterLuid.LowPart
            && l.HighPart == adapter_desc.AdapterLuid.HighPart
    });

    let adapter_base: IDXGIAdapter = adapter1.cast()?;

    let mut device = None;
    let mut ctx = None;
    let levels = [D3D_FEATURE_LEVEL_11_0];
    unsafe {
        D3D11CreateDevice(
            Some(&adapter_base),
            D3D_DRIVER_TYPE_UNKNOWN,
            Default::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            Some(&levels),
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            Some(&mut ctx),
        )?;
    }

    let device = device.ok_or_else(|| windows::core::Error::from(DXGI_ERROR_ACCESS_LOST))?;
    let ctx = ctx.ok_or_else(|| windows::core::Error::from(DXGI_ERROR_ACCESS_LOST))?;
    let dupl = unsafe { output1.DuplicateOutput(&device)? };
    let rotation = DesktopRotation::from_dxgi(unsafe { dupl.GetDesc() }.Rotation);

    Ok(DuplInner {
        device,
        ctx,
        dupl,
        luid_matches,
        rotation,
        staging: None,
        staging_w: 0,
        staging_h: 0,
    })
}

#[allow(clippy::too_many_arguments)]
fn copy_dupl_staging_to_wgpu(
    inner: &mut DuplInner,
    src_tex: &ID3D11Texture2D,
    src_w: u32,
    src_h: u32,
    src_fmt: windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT,
    rot: DesktopRotation,
    queue: &wgpu::Queue,
    target_tex: &wgpu::Texture,
    target_w: u32,
    target_h: u32,
    downscale_buf: &mut Vec<u8>,
) -> bool {
    let need_staging =
        inner.staging.is_none() || inner.staging_w != src_w || inner.staging_h != src_h;
    if need_staging {
        let staging_desc = D3D11_TEXTURE2D_DESC {
            Width: src_w,
            Height: src_h,
            MipLevels: 1,
            ArraySize: 1,
            Format: src_fmt,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_STAGING,
            BindFlags: 0,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            MiscFlags: 0,
        };
        let mut st = None;
        if unsafe {
            inner
                .device
                .CreateTexture2D(&staging_desc, None, Some(&mut st))
        }
        .is_err()
        {
            return false;
        }
        inner.staging = st;
        inner.staging_w = src_w;
        inner.staging_h = src_h;
    }

    let Some(staging) = inner.staging.as_ref() else {
        return false;
    };

    let Ok(dst_res) = staging.cast::<ID3D11Resource>() else {
        return false;
    };
    let Ok(src_res) = src_tex.cast::<ID3D11Resource>() else {
        return false;
    };
    unsafe { inner.ctx.CopyResource(&dst_res, &src_res) };

    let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
    if unsafe { inner.ctx.Map(&dst_res, 0, D3D11_MAP_READ, 0, Some(&mut mapped)) }.is_err() {
        return false;
    }

    let row_pitch = mapped.RowPitch as usize;
    let min_src_row = (src_w as usize) * 4;
    let total_bytes = row_pitch * (src_h as usize);

    let ok = if !mapped.pData.is_null() && row_pitch >= min_src_row && target_w > 0 && target_h > 0
    {
        let src_bytes = unsafe { std::slice::from_raw_parts(mapped.pData as *const u8, total_bytes) };
        if rot == DesktopRotation::Identity && src_w == target_w && src_h == target_h {
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: target_tex,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                src_bytes,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(mapped.RowPitch),
                    rows_per_image: Some(src_h),
                },
                wgpu::Extent3d {
                    width: target_w,
                    height: target_h,
                    depth_or_array_layers: 1,
                },
            );
        } else {
            let dst_w_u = target_w as usize;
            let dst_h_u = target_h as usize;
            let src_w_u = src_w as usize;
            let src_h_u = src_h as usize;
            let dst_row_bytes = dst_w_u * 4;
            let dst_len = dst_row_bytes * dst_h_u;
            downscale_buf.resize(dst_len, 0);
            for dy in 0..dst_h_u {
                let dst_row_off = dy * dst_row_bytes;
                for dx in 0..dst_w_u {
                    let (sx, sy) = map_rotated_pixel(dx, dy, dst_w_u, dst_h_u, src_w_u, src_h_u, rot);
                    let s = sy * row_pitch + sx * 4;
                    let d = dst_row_off + dx * 4;
                    downscale_buf[d..d + 4].copy_from_slice(&src_bytes[s..s + 4]);
                }
            }
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: target_tex,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                downscale_buf,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(target_w * 4),
                    rows_per_image: Some(target_h),
                },
                wgpu::Extent3d {
                    width: target_w,
                    height: target_h,
                    depth_or_array_layers: 1,
                },
            );
        }
        true
    } else {
        false
    };

    unsafe { inner.ctx.Unmap(&dst_res, 0) };
    ok
}

fn try_gdi_snapshot(
    queue: &wgpu::Queue,
    target_tex: &wgpu::Texture,
    w: u32,
    h: u32,
    mon_rect: (i32, i32, u32, u32),
) -> bool {
    if w == 0 || h == 0 {
        return false;
    }
    unsafe {
        let screen_dc = GetDC(None);
        if screen_dc.is_invalid() {
            return false;
        }
        let mem_dc = CreateCompatibleDC(Some(screen_dc));
        if mem_dc.is_invalid() {
            let _ = ReleaseDC(None, screen_dc);
            return false;
        }

        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w as i32,
                biHeight: -(h as i32), // Top-down DIB matching Bgra8Unorm UV orientation
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };

        let mut bits_ptr: *mut core::ffi::c_void = std::ptr::null_mut();
        let mut success = false;
        if let Ok(dib) = CreateDIBSection(Some(mem_dc), &bmi, DIB_RGB_COLORS, &mut bits_ptr, None, 0)
        {
            let old = SelectObject(mem_dc, HGDIOBJ(dib.0));
            if !old.is_invalid() {
                let sx = mon_rect.0;
                let sy = mon_rect.1;
                let sw = mon_rect.2.max(1) as i32;
                let sh = mon_rect.3.max(1) as i32;
                let copied = if sw == w as i32 && sh == h as i32 {
                    BitBlt(
                        mem_dc,
                        0,
                        0,
                        w as i32,
                        h as i32,
                        Some(screen_dc),
                        sx,
                        sy,
                        SRCCOPY,
                    )
                    .is_ok()
                } else {
                    let _ = SetStretchBltMode(mem_dc, HALFTONE);
                    StretchBlt(
                        mem_dc,
                        0,
                        0,
                        w as i32,
                        h as i32,
                        Some(screen_dc),
                        sx,
                        sy,
                        sw,
                        sh,
                        SRCCOPY,
                    )
                    .as_bool()
                };

                if copied && !bits_ptr.is_null() {
                    let bytes_per_row = w * 4;
                    let total_bytes = (bytes_per_row as usize) * (h as usize);
                    let slice =
                        std::slice::from_raw_parts(bits_ptr as *const u8, total_bytes);
                    queue.write_texture(
                        wgpu::TexelCopyTextureInfo {
                            texture: target_tex,
                            mip_level: 0,
                            origin: wgpu::Origin3d::ZERO,
                            aspect: wgpu::TextureAspect::All,
                        },
                        slice,
                        wgpu::TexelCopyBufferLayout {
                            offset: 0,
                            bytes_per_row: Some(bytes_per_row),
                            rows_per_image: Some(h),
                        },
                        wgpu::Extent3d {
                            width: w,
                            height: h,
                            depth_or_array_layers: 1,
                        },
                    );
                    success = true;
                }
                let _ = SelectObject(mem_dc, old);
            }
            let _ = DeleteObject(HGDIOBJ(dib.0));
        }

        let _ = DeleteDC(mem_dc);
        let _ = ReleaseDC(None, screen_dc);
        success
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_rotation_maps_corners_and_skips_prerotated_drivers() {
        // Hardware-unrotated 1920x1080 landscape texture onto 540x960 portrait target keeps Rotate90
        assert_eq!(
            effective_blit_rotation(DesktopRotation::Rotate90, 1920, 1080, 540, 960),
            DesktopRotation::Rotate90
        );
        // Driver that already pre-rotated surface to 1080x1920 avoids double-rotating
        assert_eq!(
            effective_blit_rotation(DesktopRotation::Rotate90, 1080, 1920, 540, 960),
            DesktopRotation::Identity
        );
        assert_eq!(
            effective_blit_rotation(DesktopRotation::Rotate180, 1920, 1080, 960, 540),
            DesktopRotation::Rotate180
        );

        // Verify all 4 corners on 4x2 landscape raw scanout -> 2x4 upright portrait target
        // Rotate90 (90 deg CW): dst(0,0)->src(0,1), dst(1,0)->src(0,0), dst(0,3)->src(3,1), dst(1,3)->src(3,0)
        assert_eq!(
            map_rotated_pixel(0, 0, 2, 4, 4, 2, DesktopRotation::Rotate90),
            (0, 1)
        );
        assert_eq!(
            map_rotated_pixel(1, 0, 2, 4, 4, 2, DesktopRotation::Rotate90),
            (0, 0)
        );
        assert_eq!(
            map_rotated_pixel(0, 3, 2, 4, 4, 2, DesktopRotation::Rotate90),
            (3, 1)
        );
        assert_eq!(
            map_rotated_pixel(1, 3, 2, 4, 4, 2, DesktopRotation::Rotate90),
            (3, 0)
        );

        // Rotate270 (90 deg CCW): dst(0,0)->src(3,0), dst(1,0)->src(3,1), dst(0,3)->src(0,0), dst(1,3)->src(0,1)
        assert_eq!(
            map_rotated_pixel(0, 0, 2, 4, 4, 2, DesktopRotation::Rotate270),
            (3, 0)
        );
        assert_eq!(
            map_rotated_pixel(1, 0, 2, 4, 4, 2, DesktopRotation::Rotate270),
            (3, 1)
        );
        assert_eq!(
            map_rotated_pixel(0, 3, 2, 4, 4, 2, DesktopRotation::Rotate270),
            (0, 0)
        );
        assert_eq!(
            map_rotated_pixel(1, 3, 2, 4, 4, 2, DesktopRotation::Rotate270),
            (0, 1)
        );

        // Rotate180 on 4x2 -> 4x2 flips both axes
        assert_eq!(
            map_rotated_pixel(0, 0, 4, 2, 4, 2, DesktopRotation::Rotate180),
            (3, 1)
        );
        assert_eq!(
            map_rotated_pixel(3, 1, 4, 2, 4, 2, DesktopRotation::Rotate180),
            (0, 0)
        );
    }

    #[test]
    fn monitor_rect_overlap_matches_negative_portrait_secondary() {
        let portrait_left = (-1080, -240, 1080, 1920);
        // Exact match with portrait left monitor
        assert_eq!(
            rect_overlap_area(portrait_left, -1080, -240, 0, 1680),
            1080 * 1920
        );
        // Zero overlap with primary monitor at (0, 0, 1920, 1080)
        assert_eq!(rect_overlap_area(portrait_left, 0, 0, 1920, 1080), 0);
        // Slight 2 px shift still yields dominant overlap
        assert!(rect_overlap_area(portrait_left, -1078, -240, 2, 1680) > 1070 * 1900);
    }
}
