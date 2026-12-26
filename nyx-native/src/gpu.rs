// Native Direct3D 11 + DirectComposition + Direct2D 1.1 + DirectWrite GPU Engine
// for Nyx Native (240Hz lock, FP16 384x384 Aurora, True Optical Liquid Glass HLSL,
// Zero-Top-Halo Directional Shadows, and Hardware Gaussian-Blurred Lyrics Cache).

#![allow(dead_code)]

use crate::icons::create_round_stroke_style;
use crate::physics::RectF;
use crate::squircle::create_squircle_geometry;
use std::collections::HashMap;
use std::ffi::c_void;
use std::mem::{size_of, ManuallyDrop};
use std::time::Instant;
use windows::core::{w, Interface, HSTRING, PCSTR, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_BORDER_MODE_SOFT, D2D1_COLOR_F,
    D2D1_BEZIER_SEGMENT, D2D1_COMPOSITE_MODE_SOURCE_OVER, D2D1_FIGURE_BEGIN_FILLED,
    D2D1_FIGURE_END_CLOSED, D2D1_GRADIENT_STOP, D2D1_PIXEL_FORMAT, D2D_RECT_F, D2D_SIZE_F, D2D_SIZE_U,
};
use windows::Win32::Graphics::Direct2D::{
    CLSID_D2D1GaussianBlur, D2D1CreateFactory, ID2D1Bitmap1, ID2D1BitmapBrush1, ID2D1Device,
    ID2D1DeviceContext, ID2D1Effect, ID2D1Factory1, ID2D1LinearGradientBrush, ID2D1PathGeometry,
    ID2D1SolidColorBrush, ID2D1StrokeStyle, D2D1_BITMAP_BRUSH_PROPERTIES1,
    D2D1_BITMAP_OPTIONS_CANNOT_DRAW, D2D1_BITMAP_OPTIONS_TARGET, D2D1_BITMAP_PROPERTIES1,
    D2D1_BUFFER_PRECISION_8BPC_UNORM, D2D1_COLOR_INTERPOLATION_MODE_PREMULTIPLIED,
    D2D1_COLOR_SPACE_SRGB, D2D1_DEVICE_CONTEXT_OPTIONS_NONE, D2D1_DRAW_TEXT_OPTIONS_CLIP,
    D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT, D2D1_DRAW_TEXT_OPTIONS_NO_SNAP,
    D2D1_EXTEND_MODE_CLAMP, D2D1_FACTORY_TYPE_SINGLE_THREADED,
    D2D1_GAUSSIANBLUR_OPTIMIZATION_SPEED, D2D1_GAUSSIANBLUR_PROP_BORDER_MODE,
    D2D1_GAUSSIANBLUR_PROP_OPTIMIZATION, D2D1_GAUSSIANBLUR_PROP_STANDARD_DEVIATION,
    D2D1_INTERPOLATION_MODE_LINEAR, D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES,
    D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE, ID2D1Geometry, ID2D1GeometrySink,
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_ARC_SEGMENT, D2D1_ARC_SIZE_SMALL, D2D1_ELLIPSE,
    D2D1_LAYER_OPTIONS1_NONE, D2D1_LAYER_PARAMETERS1, D2D1_QUADRATIC_BEZIER_SEGMENT, D2D1_SWEEP_DIRECTION_CLOCKWISE,
    D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE,
};
use windows::Win32::Graphics::Direct3D::Fxc::D3DCompile;
use windows::Win32::Graphics::Direct3D::{
    ID3DBlob, D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP, D3D_FEATURE_LEVEL_11_0,
    D3D_FEATURE_LEVEL_11_1, D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11BlendState, ID3D11Buffer, ID3D11Device, ID3D11DeviceContext,
    ID3D11PixelShader, ID3D11RenderTargetView, ID3D11SamplerState, ID3D11ShaderResourceView,
    ID3D11Texture2D, ID3D11VertexShader, D3D11_BIND_CONSTANT_BUFFER, D3D11_BIND_RENDER_TARGET,
    D3D11_BIND_SHADER_RESOURCE, D3D11_BLEND_DESC, D3D11_BLEND_INV_SRC_ALPHA, D3D11_BLEND_ONE,
    D3D11_BLEND_OP_ADD, D3D11_BUFFER_DESC, D3D11_COLOR_WRITE_ENABLE_ALL,
    D3D11_CPU_ACCESS_WRITE, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_FILTER_MIN_MAG_MIP_LINEAR,
    D3D11_MAP_WRITE_DISCARD, D3D11_RENDER_TARGET_BLEND_DESC, D3D11_SAMPLER_DESC,
    D3D11_SDK_VERSION, D3D11_SUBRESOURCE_DATA, D3D11_TEXTURE2D_DESC, D3D11_TEXTURE_ADDRESS_CLAMP,
    D3D11_USAGE_DEFAULT, D3D11_USAGE_DYNAMIC, D3D11_VIEWPORT,
};
use windows::Win32::Graphics::DirectComposition::{
    DCompositionCreateDevice, IDCompositionDevice, IDCompositionTarget, IDCompositionVisual,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteFactory2, IDWriteFactory5, IDWriteFontCollection,
    IDWriteFontFallback, IDWriteFontSetBuilder1, IDWriteTextFormat, IDWriteTextFormat1,
    IDWriteTextLayout, IDWriteTypography,
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_FEATURE, DWRITE_FONT_FEATURE_TAG_TABULAR_FIGURES,
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT,
    DWRITE_HIT_TEST_METRICS, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_NEAR,
    DWRITE_TEXT_ALIGNMENT, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_METRICS, DWRITE_TEXT_RANGE,
    DWRITE_TRIMMING, DWRITE_UNICODE_RANGE,
    DWRITE_TRIMMING_GRANULARITY_CHARACTER, DWRITE_WORD_WRAPPING_NO_WRAP, DWRITE_WORD_WRAPPING_WRAP,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT, DXGI_FORMAT_B8G8R8A8_UNORM,
    DXGI_FORMAT_R16G16B16A16_FLOAT, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    IDXGIDevice, IDXGIFactory2, IDXGISurface, IDXGISwapChain1, IDXGISwapChain2, DXGI_PRESENT,
    DXGI_SCALING_STRETCH, DXGI_SWAP_CHAIN_DESC1,
    DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT, DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
    DXGI_USAGE_RENDER_TARGET_OUTPUT,
};
use windows::Win32::System::Threading::WaitForSingleObject;
use windows_numerics::{Matrix3x2, Vector2};

const SHADERS_HLSL: &str = include_str!("shaders.hlsl");
const AURORA_SIZE: u32 = 384;

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct RectCB {
    pub rect_ndc: [f32; 4],
    pub uv_rect: [f32; 4],
    pub p0: [f32; 4],
    pub p1: [f32; 4],
    pub p2: [f32; 4],
    pub p3: [f32; 4],
    pub p4: [f32; 4],
    pub p5: [f32; 4],
}

pub struct GpuTarget {
    pub tex: ID3D11Texture2D,
    pub rtv: ID3D11RenderTargetView,
    pub srv: ID3D11ShaderResourceView,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Copy, Debug)]
pub struct GlassParams {
    pub rect: RectF,
    pub radius: f32,
    pub is_light: bool,
    pub tint_rgb: [f32; 3],
    pub tint_strength: f32,
    pub refraction_px: f32,
    pub dispersion_px: f32,
    pub accent_rgb: [f32; 3],
    pub accent_mix: f32,
    pub extra_glow: f32,
}

#[inline]
pub fn color_rgba(hex_rgb: u32, alpha: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: ((hex_rgb >> 16) & 0xff) as f32 / 255.0,
        g: ((hex_rgb >> 8) & 0xff) as f32 / 255.0,
        b: (hex_rgb & 0xff) as f32 / 255.0,
        a: alpha.clamp(0.0, 1.0),
    }
}

#[inline]
pub fn rgb_f32(hex_rgb: u32) -> [f32; 3] {
    [
        ((hex_rgb >> 16) & 0xff) as f32 / 255.0,
        ((hex_rgb >> 8) & 0xff) as f32 / 255.0,
        (hex_rgb & 0xff) as f32 / 255.0,
    ]
}

fn compile_shader(entry: &str, target: &str) -> Result<ID3DBlob, String> {
    let entry_c = std::ffi::CString::new(entry).unwrap();
    let target_c = std::ffi::CString::new(target).unwrap();
    let mut code: Option<ID3DBlob> = None;
    let mut errs: Option<ID3DBlob> = None;
    let hr = unsafe {
        D3DCompile(
            SHADERS_HLSL.as_ptr() as *const c_void,
            SHADERS_HLSL.len(),
            PCSTR(b"shaders.hlsl\0".as_ptr()),
            None,
            None,
            PCSTR(entry_c.as_ptr() as *const u8),
            PCSTR(target_c.as_ptr() as *const u8),
            0,
            0,
            &mut code,
            Some(&mut errs),
        )
    };
    if let Err(e) = hr {
        let msg = if let Some(eb) = errs {
            let ptr = unsafe { eb.GetBufferPointer() } as *const u8;
            let len = unsafe { eb.GetBufferSize() };
            let slice = unsafe { std::slice::from_raw_parts(ptr, len) };
            String::from_utf8_lossy(slice).into_owned()
        } else {
            e.to_string()
        };
        return Err(format!("HLSL compile error ({entry}/{target}): {msg}"));
    }
    code.ok_or_else(|| format!("HLSL blob missing for {entry}"))
}

fn create_gpu_target(
    device: &ID3D11Device,
    width: u32,
    height: u32,
    format: DXGI_FORMAT,
) -> windows::core::Result<GpuTarget> {
    let w = width.max(1);
    let h = height.max(1);
    let desc = D3D11_TEXTURE2D_DESC {
        Width: w,
        Height: h,
        MipLevels: 1,
        ArraySize: 1,
        Format: format,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Usage: D3D11_USAGE_DEFAULT,
        BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
        CPUAccessFlags: 0,
        MiscFlags: 0,
    };
    let mut tex = None;
    unsafe { device.CreateTexture2D(&desc, None, Some(&mut tex))? };
    let tex = tex.unwrap();
    let mut rtv = None;
    unsafe { device.CreateRenderTargetView(&tex, None, Some(&mut rtv))? };
    let mut srv = None;
    unsafe { device.CreateShaderResourceView(&tex, None, Some(&mut srv))? };
    Ok(GpuTarget {
        tex,
        rtv: rtv.unwrap(),
        srv: srv.unwrap(),
        width: w,
        height: h,
    })
}

pub struct CachedBlurLyric {
    pub bmp: ID2D1Bitmap1,
    pub width: f32,
    pub height: f32,
}

pub struct GpuEngine {
    pub device: ID3D11Device,
    pub ctx: ID3D11DeviceContext,
    pub swap_chain: IDXGISwapChain1,
    pub back_buffer: ID3D11Texture2D,
    pub back_rtv: ID3D11RenderTargetView,

    pub dcomp_device: IDCompositionDevice,
    pub dcomp_target: IDCompositionTarget,
    pub dcomp_visual: IDCompositionVisual,

    pub d2d_factory: ID2D1Factory1,
    pub d2d_device: ID2D1Device,
    pub dc: ID2D1DeviceContext,
    pub d2d_target: ID2D1Bitmap1,
    pub dwrite: IDWriteFactory,
    pub dwrite5: Option<IDWriteFactory5>,
    font_fallback: Option<IDWriteFontFallback>,
    pub custom_font_col: Option<IDWriteFontCollection>,
    pub active_cjk_family: String,
    pub active_en_family: Option<String>,
    pub tnum_typography: IDWriteTypography,
    pub brush: ID2D1SolidColorBrush,
    pub karaoke_sweep_dark: ID2D1LinearGradientBrush,
    pub karaoke_sweep_light: ID2D1LinearGradientBrush,
    pub karaoke_glow_dark: ID2D1LinearGradientBrush,
    pub round_stroke: ID2D1StrokeStyle,
    pub blur_effect: ID2D1Effect,

    // HLSL Shaders & States
    vs_rect: ID3D11VertexShader,
    ps_aurora: ID3D11PixelShader,
    ps_blur: ID3D11PixelShader,
    ps_aurora_present: ID3D11PixelShader,
    ps_liquid_glass: ID3D11PixelShader,
    ps_cover_shadow: ID3D11PixelShader,
    cb_rect: ID3D11Buffer,
    sampler_linear: ID3D11SamplerState,
    blend_premul: ID3D11BlendState,
    blend_replace: ID3D11BlendState,

    // Offscreen GPU Render Targets
    aurora_cur: GpuTarget,
    aurora_prev: GpuTarget,
    aurora_tmp: GpuTarget,
    backdrop_full_copy: GpuTarget,
    backdrop_half_a: GpuTarget,
    backdrop_half_b: GpuTarget,
    stage_snap_tex: ID3D11Texture2D,
    stage_snap_bmp: ID2D1Bitmap1,
    /// The same picture out of focus, at half size.
    stage_blur_tex: ID3D11Texture2D,
    stage_blur_bmp: ID2D1Bitmap1,
    stage_snap_valid: bool,
    /// Background of this frame before anything was drawn on it. Made on first use.
    base_copy: Option<(ID3D11Texture2D, ID2D1BitmapBrush1)>,
    last_aurora_art_url: String,
    last_aurora_light: bool,
    last_aurora_inputs: Option<(f32, [f32; 3], [f32; 3], bool)>,
    last_aurora_tick: Instant,
    aurora_fade_start: Instant,

    // Caches
    pub art_bitmaps: HashMap<String, ID2D1Bitmap1>,
    /// Cover brushes per URL, largest first, each half the size of the previous one.
    pub art_brushes: HashMap<String, Vec<(ID2D1Bitmap1, ID2D1BitmapBrush1)>>,
    pub art_srvs: HashMap<String, ID3D11ShaderResourceView>,
    art_lru: HashMap<String, u64>,
    art_clock: u64,
    text_formats: HashMap<(u32, u32, bool, u8), IDWriteTextFormat>,
    text_layouts: HashMap<u64, (IDWriteTextLayout, f32, f32)>,
    squircle_cache: HashMap<(i32, i32, i32), ID2D1PathGeometry>,
    blurred_lyrics: HashMap<(u64, u32), CachedBlurLyric>,

    pub width_px: u32,
    pub height_px: u32,
    pub dpr: f32,
    frame_latency_handle: Option<HANDLE>,
    device_lost: bool,
    d2d_active: bool,
    clip_stack: Vec<ClipShape>,
    /// Flat style: colour of floating panels, which replace glass, shadows and the aurora.
    pub flat_panel: Option<D2D1_COLOR_F>,
    /// Opacity of the glass panels and shadows drawn from now on.
    pub glass_alpha: f32,
}

/// Picture of a second window, drawn by the main window's engine with its fonts and caches.
pub struct Surface {
    swap_chain: IDXGISwapChain1,
    target: ID2D1Bitmap1,
    visual: IDCompositionVisual,
    _window: IDCompositionTarget,
    width_px: u32,
    height_px: u32,
    dpr: f32,
}

impl Surface {
    pub fn scale(&self) -> f32 {
        self.dpr
    }

    pub fn fits(&self, width_px: u32, height_px: u32, dpr: f32) -> bool {
        (self.width_px, self.height_px) == (width_px, height_px) && (self.dpr - dpr).abs() < 0.001
    }
}

#[derive(Clone)]
enum ClipShape {
    Rect(RectF),
    Masked { bounds: RectF, mask: ID2D1Geometry },
    Fade { bounds: RectF, opacity: f32 },
    Circle { cx: f32, cy: f32, r: f32 },
}

impl GpuEngine {
    pub fn new(hwnd: HWND, width_px: u32, height_px: u32, dpr: f32) -> Result<Self, String> {
        let w = width_px.max(1);
        let h = height_px.max(1);
        let feature_levels = [D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0];
        let mut device = None;
        let mut ctx = None;
        let mut create_res = unsafe {
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                windows::Win32::Foundation::HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                Some(&feature_levels),
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut ctx),
            )
        };
        if create_res.is_err() {
            device = None;
            ctx = None;
            create_res = unsafe {
                D3D11CreateDevice(
                    None,
                    D3D_DRIVER_TYPE_WARP,
                    windows::Win32::Foundation::HMODULE::default(),
                    D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                    Some(&feature_levels),
                    D3D11_SDK_VERSION,
                    Some(&mut device),
                    None,
                    Some(&mut ctx),
                )
            };
        }
        create_res.map_err(|e| format!("D3D11CreateDevice failed (Hardware & WARP): {e}"))?;
        let device =
            device.ok_or_else(|| "D3D11CreateDevice returned null device".to_string())?;
        let ctx = ctx.ok_or_else(|| "D3D11CreateDevice returned null context".to_string())?;

        let dxgi_device: IDXGIDevice = device.cast().map_err(|e| e.to_string())?;
        let adapter = unsafe { dxgi_device.GetAdapter().map_err(|e| e.to_string())? };
        let dxgi_factory: IDXGIFactory2 =
            unsafe { adapter.GetParent().map_err(|e| e.to_string())? };

        let sc_desc = DXGI_SWAP_CHAIN_DESC1 {
            Width: w,
            Height: h,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            Stereo: false.into(),
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: 2,
            Scaling: DXGI_SCALING_STRETCH,
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
            AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
            Flags: DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT.0 as u32,
        };
        let swap_chain = unsafe {
            dxgi_factory
                .CreateSwapChainForComposition(&device, &sc_desc, None)
                .map_err(|e| format!("CreateSwapChainForComposition failed: {e}"))?
        };
        // Frame-latency waitable object: at most 1 queued frame, wait before
        // rendering the next one instead of queueing ~3 stale frames.
        let frame_latency_handle = swap_chain
            .cast::<IDXGISwapChain2>()
            .ok()
            .and_then(|sc2| unsafe {
                let _ = sc2.SetMaximumFrameLatency(1);
                let h = sc2.GetFrameLatencyWaitableObject();
                if h.is_invalid() { None } else { Some(h) }
            });

        // DirectComposition binding
        let dcomp_device: IDCompositionDevice = unsafe {
            DCompositionCreateDevice(&dxgi_device)
                .map_err(|e| format!("DCompositionCreateDevice failed: {e}"))?
        };
        let dcomp_target = unsafe {
            dcomp_device
                .CreateTargetForHwnd(hwnd, true)
                .map_err(|e| format!("CreateTargetForHwnd failed: {e}"))?
        };
        let dcomp_visual = unsafe {
            dcomp_device
                .CreateVisual()
                .map_err(|e| format!("CreateVisual failed: {e}"))?
        };
        unsafe {
            dcomp_visual
                .SetContent(&swap_chain)
                .map_err(|e| e.to_string())?;
            dcomp_target
                .SetRoot(&dcomp_visual)
                .map_err(|e| e.to_string())?;
            dcomp_device.Commit().map_err(|e| e.to_string())?;
        }

        // Direct2D 1.1 & DirectWrite
        let d2d_factory: ID2D1Factory1 = unsafe {
            D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)
                .map_err(|e| format!("D2D1CreateFactory failed: {e}"))?
        };
        let d2d_device = unsafe {
            d2d_factory
                .CreateDevice(&dxgi_device)
                .map_err(|e| format!("D2D CreateDevice failed: {e}"))?
        };
        let dc = unsafe {
            d2d_device
                .CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)
                .map_err(|e| format!("D2D CreateDeviceContext failed: {e}"))?
        };
        unsafe {
            dc.SetDpi(96.0 * dpr, 96.0 * dpr);
            dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        }

        let dwrite: IDWriteFactory = unsafe {
            DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)
                .map_err(|e| format!("DWriteCreateFactory failed: {e}"))?
        };
        let font_fallback = kanji_fallback(&dwrite).ok();
        let tnum_typography = unsafe {
            let typo = dwrite.CreateTypography().map_err(|e| e.to_string())?;
            typo.AddFontFeature(DWRITE_FONT_FEATURE {
                nameTag: DWRITE_FONT_FEATURE_TAG_TABULAR_FIGURES,
                parameter: 1,
            })
            .map_err(|e| e.to_string())?;
            typo
        };

        let brush = unsafe {
            dc.CreateSolidColorBrush(&color_rgba(0xffffff, 1.0), None)
                .map_err(|e| e.to_string())?
        };
        let make_sweep_brush = |hex: u32, pending_a: f32| -> Result<ID2D1LinearGradientBrush, String> {
            // Smooth 5-stop S-curve feathered intra-glyph sweep (lit 1.0 -> soft curve -> pending_a)
            let stops = [
                D2D1_GRADIENT_STOP { position: 0.00, color: color_rgba(hex, 1.0) },
                D2D1_GRADIENT_STOP { position: 0.25, color: color_rgba(hex, pending_a + (1.0 - pending_a) * 0.88) },
                D2D1_GRADIENT_STOP { position: 0.50, color: color_rgba(hex, pending_a + (1.0 - pending_a) * 0.50) },
                D2D1_GRADIENT_STOP { position: 0.75, color: color_rgba(hex, pending_a + (1.0 - pending_a) * 0.14) },
                D2D1_GRADIENT_STOP { position: 1.00, color: color_rgba(hex, pending_a) },
            ];
            let col = unsafe {
                dc.CreateGradientStopCollection(
                    &stops,
                    D2D1_COLOR_SPACE_SRGB,
                    D2D1_COLOR_SPACE_SRGB,
                    D2D1_BUFFER_PRECISION_8BPC_UNORM,
                    D2D1_EXTEND_MODE_CLAMP,
                    D2D1_COLOR_INTERPOLATION_MODE_PREMULTIPLIED,
                )
                .map_err(|e| e.to_string())?
            };
            let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                startPoint: Vector2 { X: 0.0, Y: 0.0 },
                endPoint: Vector2 { X: 100.0, Y: 0.0 },
            };
            unsafe {
                dc.CreateLinearGradientBrush(&props, None, &col)
                    .map_err(|e| e.to_string())
            }
        };
        let karaoke_sweep_dark = make_sweep_brush(0xf5f5f7, 0.34)?;
        let karaoke_sweep_light = make_sweep_brush(0x11141c, 0.34)?;
        let karaoke_glow_dark = {
            let stops = [
                D2D1_GRADIENT_STOP { position: 0.00, color: color_rgba(0xffffff, 0.0) },
                D2D1_GRADIENT_STOP { position: 0.50, color: color_rgba(0xffffff, 1.0) },
                D2D1_GRADIENT_STOP { position: 1.00, color: color_rgba(0xffffff, 0.0) },
            ];
            let col = unsafe {
                dc.CreateGradientStopCollection(
                    &stops,
                    D2D1_COLOR_SPACE_SRGB,
                    D2D1_COLOR_SPACE_SRGB,
                    D2D1_BUFFER_PRECISION_8BPC_UNORM,
                    D2D1_EXTEND_MODE_CLAMP,
                    D2D1_COLOR_INTERPOLATION_MODE_PREMULTIPLIED,
                )
                .map_err(|e| e.to_string())?
            };
            let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                startPoint: Vector2 { X: 0.0, Y: 0.0 },
                endPoint: Vector2 { X: 100.0, Y: 0.0 },
            };
            unsafe {
                dc.CreateLinearGradientBrush(&props, None, &col)
                    .map_err(|e| e.to_string())?
            }
        };
        let round_stroke = create_round_stroke_style(&d2d_factory).map_err(|e| e.to_string())?;
        let blur_effect = unsafe {
            let eff = dc
                .CreateEffect(&CLSID_D2D1GaussianBlur)
                .map_err(|e| format!("CreateEffect GaussianBlur failed: {e}"))?;
            let opt = D2D1_GAUSSIANBLUR_OPTIMIZATION_SPEED.0 as u32;
            let _ = eff.SetValue(
                D2D1_GAUSSIANBLUR_PROP_OPTIMIZATION.0 as u32,
                windows::Win32::Graphics::Direct2D::D2D1_PROPERTY_TYPE_ENUM,
                &opt.to_ne_bytes(),
            );
            let bm = D2D1_BORDER_MODE_SOFT.0 as u32;
            let _ = eff.SetValue(
                D2D1_GAUSSIANBLUR_PROP_BORDER_MODE.0 as u32,
                windows::Win32::Graphics::Direct2D::D2D1_PROPERTY_TYPE_ENUM,
                &bm.to_ne_bytes(),
            );
            eff
        };

        // Compile HLSL shaders
        let vs_blob = compile_shader("VS_Rect", "vs_5_0")?;
        let ps_aur_blob = compile_shader("PS_Aurora", "ps_5_0")?;
        let ps_blur_blob = compile_shader("PS_Blur", "ps_5_0")?;
        let ps_pres_blob = compile_shader("PS_AuroraPresent", "ps_5_0")?;
        let ps_glass_blob = compile_shader("PS_LiquidGlass", "ps_5_0")?;
        let ps_shd_blob = compile_shader("PS_DirectionalCoverShadow", "ps_5_0")?;

        let blob_bytes = |b: &ID3DBlob| -> &[u8] {
            unsafe {
                std::slice::from_raw_parts(b.GetBufferPointer() as *const u8, b.GetBufferSize())
            }
        };

        let mut vs_rect = None;
        let mut ps_aurora = None;
        let mut ps_blur = None;
        let mut ps_aurora_present = None;
        let mut ps_liquid_glass = None;
        let mut ps_cover_shadow = None;
        unsafe {
            device
                .CreateVertexShader(blob_bytes(&vs_blob), None, Some(&mut vs_rect))
                .map_err(|e| e.to_string())?;
            device
                .CreatePixelShader(blob_bytes(&ps_aur_blob), None, Some(&mut ps_aurora))
                .map_err(|e| e.to_string())?;
            device
                .CreatePixelShader(blob_bytes(&ps_blur_blob), None, Some(&mut ps_blur))
                .map_err(|e| e.to_string())?;
            device
                .CreatePixelShader(blob_bytes(&ps_pres_blob), None, Some(&mut ps_aurora_present))
                .map_err(|e| e.to_string())?;
            device
                .CreatePixelShader(blob_bytes(&ps_glass_blob), None, Some(&mut ps_liquid_glass))
                .map_err(|e| e.to_string())?;
            device
                .CreatePixelShader(blob_bytes(&ps_shd_blob), None, Some(&mut ps_cover_shadow))
                .map_err(|e| e.to_string())?;
        }

        // Constant buffer
        let cb_desc = D3D11_BUFFER_DESC {
            ByteWidth: size_of::<RectCB>() as u32,
            Usage: D3D11_USAGE_DYNAMIC,
            BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
            CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0 as u32,
            ..Default::default()
        };
        let mut cb_rect = None;
        unsafe {
            device
                .CreateBuffer(&cb_desc, None, Some(&mut cb_rect))
                .map_err(|e| e.to_string())?;
        }

        // Linear clamp sampler
        let samp_desc = D3D11_SAMPLER_DESC {
            Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
            AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
            AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
            AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
            MaxLOD: f32::MAX,
            ..Default::default()
        };
        let mut sampler_linear = None;
        unsafe {
            device
                .CreateSamplerState(&samp_desc, Some(&mut sampler_linear))
                .map_err(|e| e.to_string())?;
        }

        // Premultiplied alpha blend state & replace blend state
        let mut bd_premul = D3D11_BLEND_DESC::default();
        bd_premul.RenderTarget[0] = D3D11_RENDER_TARGET_BLEND_DESC {
            BlendEnable: true.into(),
            SrcBlend: D3D11_BLEND_ONE,
            DestBlend: D3D11_BLEND_INV_SRC_ALPHA,
            BlendOp: D3D11_BLEND_OP_ADD,
            SrcBlendAlpha: D3D11_BLEND_ONE,
            DestBlendAlpha: D3D11_BLEND_INV_SRC_ALPHA,
            BlendOpAlpha: D3D11_BLEND_OP_ADD,
            RenderTargetWriteMask: D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8,
        };
        let mut blend_premul = None;
        unsafe {
            device
                .CreateBlendState(&bd_premul, Some(&mut blend_premul))
                .map_err(|e| e.to_string())?;
        }

        let mut bd_rep = D3D11_BLEND_DESC::default();
        bd_rep.RenderTarget[0].RenderTargetWriteMask = D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8;
        let mut blend_replace = None;
        unsafe {
            device
                .CreateBlendState(&bd_rep, Some(&mut blend_replace))
                .map_err(|e| e.to_string())?;
        }

        // Backbuffer & D2D render target
        let (back_buffer, back_rtv, d2d_target) =
            Self::bind_backbuffer(&device, &swap_chain, &dc, dpr)?;

        // Offscreen FP16 Aurora targets + Half-Res Backdrop Liquid Glass targets
        let aurora_cur = create_gpu_target(
            &device,
            AURORA_SIZE,
            AURORA_SIZE,
            DXGI_FORMAT_R16G16B16A16_FLOAT,
        )
        .map_err(|e| e.to_string())?;
        let aurora_prev = create_gpu_target(
            &device,
            AURORA_SIZE,
            AURORA_SIZE,
            DXGI_FORMAT_R16G16B16A16_FLOAT,
        )
        .map_err(|e| e.to_string())?;
        let aurora_tmp = create_gpu_target(
            &device,
            AURORA_SIZE,
            AURORA_SIZE,
            DXGI_FORMAT_R16G16B16A16_FLOAT,
        )
        .map_err(|e| e.to_string())?;
        let backdrop_full_copy =
            create_gpu_target(&device, w, h, DXGI_FORMAT_B8G8R8A8_UNORM)
                .map_err(|e| e.to_string())?;
        let hw = (w / 2).max(1);
        let hh = (h / 2).max(1);
        let backdrop_half_a =
            create_gpu_target(&device, hw, hh, DXGI_FORMAT_B8G8R8A8_UNORM)
                .map_err(|e| e.to_string())?;
        let backdrop_half_b =
            create_gpu_target(&device, hw, hh, DXGI_FORMAT_B8G8R8A8_UNORM)
                .map_err(|e| e.to_string())?;
        let (stage_snap_tex, stage_snap_bmp) =
            Self::create_stage_snap(&device, &dc, w, h, dpr)?;
        let (stage_blur_tex, stage_blur_bmp) =
            Self::create_stage_snap(&device, &dc, hw, hh, dpr * 0.5)?;

        let now = Instant::now();
        Ok(Self {
            device,
            ctx,
            swap_chain,
            back_buffer,
            back_rtv,
            dcomp_device,
            dcomp_target,
            dcomp_visual,
            d2d_factory,
            d2d_device,
            dc,
            d2d_target,
            dwrite,
            dwrite5: None,
            font_fallback,
            custom_font_col: None,
            active_cjk_family: "Noto Sans TC".to_string(),
            active_en_family: Some("Plus Jakarta Sans".to_string()),
            tnum_typography,
            brush,
            karaoke_sweep_dark,
            karaoke_sweep_light,
            karaoke_glow_dark,
            round_stroke,
            blur_effect,
            vs_rect: vs_rect.unwrap(),
            ps_aurora: ps_aurora.unwrap(),
            ps_blur: ps_blur.unwrap(),
            ps_aurora_present: ps_aurora_present.unwrap(),
            ps_liquid_glass: ps_liquid_glass.unwrap(),
            ps_cover_shadow: ps_cover_shadow.unwrap(),
            cb_rect: cb_rect.unwrap(),
            sampler_linear: sampler_linear.unwrap(),
            blend_premul: blend_premul.unwrap(),
            blend_replace: blend_replace.unwrap(),
            aurora_cur,
            aurora_prev,
            aurora_tmp,
            backdrop_full_copy,
            backdrop_half_a,
            backdrop_half_b,
            stage_snap_tex,
            stage_snap_bmp,
            stage_blur_tex,
            stage_blur_bmp,
            stage_snap_valid: false,
            base_copy: None,
            last_aurora_art_url: String::new(),
            last_aurora_light: false,
            last_aurora_inputs: None,
            last_aurora_tick: now - std::time::Duration::from_secs(1),
            aurora_fade_start: now - std::time::Duration::from_secs(2),
            art_bitmaps: HashMap::new(),
            art_brushes: HashMap::new(),
            art_srvs: HashMap::new(),
            art_lru: HashMap::new(),
            art_clock: 0,
            text_formats: HashMap::new(),
            text_layouts: HashMap::with_capacity(256),
            squircle_cache: HashMap::new(),
            blurred_lyrics: HashMap::new(),
            width_px: w,
            height_px: h,
            dpr,
            frame_latency_handle,
            device_lost: false,
            d2d_active: false,
            clip_stack: Vec::with_capacity(4),
            flat_panel: None,
            glass_alpha: 1.0,
        })
    }

    fn surface_picture(
        &self,
        w: u32,
        h: u32,
        dpr: f32,
    ) -> windows::core::Result<(IDXGISwapChain1, ID2D1Bitmap1)> {
        let desc = DXGI_SWAP_CHAIN_DESC1 {
            Width: w,
            Height: h,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: 2,
            Scaling: DXGI_SCALING_STRETCH,
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
            AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
            ..Default::default()
        };
        let props = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0 * dpr,
            dpiY: 96.0 * dpr,
            bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
            ..Default::default()
        };
        unsafe {
            let factory: IDXGIFactory2 = self.device.cast::<IDXGIDevice>()?.GetAdapter()?.GetParent()?;
            let swap_chain = factory.CreateSwapChainForComposition(&self.device, &desc, None)?;
            let picture: IDXGISurface = swap_chain.GetBuffer(0)?;
            let target = self.dc.CreateBitmapFromDxgiSurface(&picture, Some(&props))?;
            Ok((swap_chain, target))
        }
    }

    pub fn create_surface(&self, hwnd: HWND, w: u32, h: u32, dpr: f32) -> windows::core::Result<Surface> {
        let (w, h) = (w.max(1), h.max(1));
        let (swap_chain, target) = self.surface_picture(w, h, dpr)?;
        unsafe {
            let window = self.dcomp_device.CreateTargetForHwnd(hwnd, true)?;
            let visual = self.dcomp_device.CreateVisual()?;
            visual.SetContent(&swap_chain)?;
            window.SetRoot(&visual)?;
            self.dcomp_device.Commit()?;
            Ok(Surface { swap_chain, target, visual, _window: window, width_px: w, height_px: h, dpr })
        }
    }

    /// Gives `surface` a picture of another size. Its window stays the same, because Windows
    /// allows only one composition target for each.
    pub fn resize_surface(
        &self,
        surface: &mut Surface,
        w: u32,
        h: u32,
        dpr: f32,
    ) -> windows::core::Result<()> {
        let (w, h) = (w.max(1), h.max(1));
        let (swap_chain, target) = self.surface_picture(w, h, dpr)?;
        unsafe {
            surface.visual.SetContent(&swap_chain)?;
            self.dcomp_device.Commit()?;
        }
        surface.swap_chain = swap_chain;
        surface.target = target;
        (surface.width_px, surface.height_px, surface.dpr) = (w, h, dpr);
        Ok(())
    }

    /// Runs `draw` with `surface` in place of the main window, and shows the result.
    pub fn draw_on(&mut self, surface: &Surface, draw: impl FnOnce(&mut Self)) {
        self.end_d2d();
        let main = (self.d2d_target.clone(), self.width_px, self.height_px, self.dpr);
        self.set_target((surface.target.clone(), surface.width_px, surface.height_px, surface.dpr));
        draw(self);
        self.end_d2d();
        self.set_target(main);
        let hr = unsafe { surface.swap_chain.Present(0, DXGI_PRESENT(0)) };
        self.device_lost |= is_device_lost(hr);
    }

    fn set_target(&mut self, (target, width_px, height_px, dpr): (ID2D1Bitmap1, u32, u32, f32)) {
        unsafe {
            self.dc.SetTarget(&target);
            self.dc.SetDpi(96.0 * dpr, 96.0 * dpr);
        }
        self.d2d_target = target;
        self.width_px = width_px;
        self.height_px = height_px;
        self.dpr = dpr;
    }

    /// The graphics device is gone and the engine has to be built anew.
    pub fn is_lost(&self) -> bool {
        self.device_lost
    }

    fn bind_backbuffer(
        device: &ID3D11Device,
        swap_chain: &IDXGISwapChain1,
        dc: &ID2D1DeviceContext,
        dpr: f32,
    ) -> Result<(ID3D11Texture2D, ID3D11RenderTargetView, ID2D1Bitmap1), String> {
        let back_buffer: ID3D11Texture2D = unsafe {
            swap_chain
                .GetBuffer(0)
                .map_err(|e| format!("GetBuffer(0) failed: {e}"))?
        };
        let mut back_rtv = None;
        unsafe {
            device
                .CreateRenderTargetView(&back_buffer, None, Some(&mut back_rtv))
                .map_err(|e| e.to_string())?;
        }
        let surface: IDXGISurface = back_buffer.cast().map_err(|e| e.to_string())?;
        let bmp_props = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0 * dpr,
            dpiY: 96.0 * dpr,
            bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
            ..Default::default()
        };
        let d2d_target = unsafe {
            dc.CreateBitmapFromDxgiSurface(&surface, Some(&bmp_props))
                .map_err(|e| format!("CreateBitmapFromDxgiSurface failed: {e}"))?
        };
        unsafe {
            dc.SetTarget(&d2d_target);
            dc.SetDpi(96.0 * dpr, 96.0 * dpr);
        }
        Ok((back_buffer, back_rtv.unwrap(), d2d_target))
    }

    fn create_stage_snap(
        device: &ID3D11Device,
        dc: &ID2D1DeviceContext,
        w: u32,
        h: u32,
        dpr: f32,
    ) -> Result<(ID3D11Texture2D, ID2D1Bitmap1), String> {
        let desc = D3D11_TEXTURE2D_DESC {
            Width: w.max(1),
            Height: h.max(1),
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
            ..Default::default()
        };
        let mut tex = None;
        unsafe {
            device
                .CreateTexture2D(&desc, None, Some(&mut tex))
                .map_err(|e| format!("stage_snap CreateTexture2D failed: {e}"))?;
        }
        let tex = tex.unwrap();
        let surf: IDXGISurface = tex.cast().map_err(|e| e.to_string())?;
        let props = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0 * dpr,
            dpiY: 96.0 * dpr,
            ..Default::default()
        };
        let bmp = unsafe {
            dc.CreateBitmapFromDxgiSurface(&surf, Some(&props))
                .map_err(|e| format!("stage_snap CreateBitmapFromDxgiSurface failed: {e}"))?
        };
        Ok((tex, bmp))
    }

    /// Freezes the clean pre-playbar frame (`backdrop_full_copy`) into `stage_snap_tex` in 0.015ms on GPU
    /// so departing pages glide/fade out cleanly without overlapping the incoming page!
    pub fn freeze_stage_snapshot(&mut self) {
        unsafe {
            self.ctx
                .CopyResource(&self.stage_snap_tex, &self.backdrop_full_copy.tex);
            self.ctx
                .CopyResource(&self.stage_blur_tex, &self.backdrop_half_a.tex);
        }
        self.stage_snap_valid = true;
    }

    /// Draws the frozen departing `.page-frame` snapshot with smooth opacity, scale, and translation.
    pub fn draw_stage_snapshot(
        &mut self,
        stage: RectF,
        opacity: f32,
        scale: f32,
        dx: f32,
        dy: f32,
    ) {
        self.draw_stage_picture(false, stage, opacity, scale, dx, dy);
    }

    /// Like `draw_stage_snapshot`, out of focus by `blur` (0 to 1). Glass style only.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_stage_defocused(
        &mut self,
        stage: RectF,
        opacity: f32,
        blur: f32,
        scale: f32,
        dx: f32,
        dy: f32,
    ) {
        if blur < 0.99 {
            self.draw_stage_picture(false, stage, opacity, scale, dx, dy);
        }
        self.draw_stage_picture(true, stage, opacity * blur, scale, dx, dy);
    }

    /// Keeps the picture drawn so far in this frame for `draw_base`.
    pub fn keep_base(&mut self) {
        self.end_d2d();
        if self.base_copy.is_none() {
            let props = D2D1_BITMAP_BRUSH_PROPERTIES1 {
                extendModeX: D2D1_EXTEND_MODE_CLAMP,
                extendModeY: D2D1_EXTEND_MODE_CLAMP,
                interpolationMode: D2D1_INTERPOLATION_MODE_LINEAR,
            };
            self.base_copy =
                Self::create_stage_snap(&self.device, &self.dc, self.width_px, self.height_px, self.dpr)
                    .ok()
                    .and_then(|(tex, bmp)| {
                        let brush = unsafe { self.dc.CreateBitmapBrush(&bmp, Some(&props), None) };
                        Some((tex, brush.ok()?))
                    });
        }
        if let Some((tex, _)) = &self.base_copy {
            unsafe {
                self.ctx.CopyResource(tex, &self.back_buffer);
            }
        }
    }

    /// Fills a rounded panel with the part of the kept picture behind it.
    pub fn fill_with_base(&mut self, rect: RectF, radius: f32, opacity: f32) {
        self.begin_d2d();
        let Ok(shape) = create_squircle_geometry(&self.d2d_factory, rect, radius) else { return };
        if let Some((_, brush)) = &self.base_copy {
            unsafe {
                brush.SetOpacity(opacity.clamp(0.0, 1.0));
                self.dc.FillGeometry(&shape, brush, None);
            }
        }
    }

    fn draw_stage_picture(
        &mut self,
        blurred: bool,
        stage: RectF,
        opacity: f32,
        scale: f32,
        dx: f32,
        dy: f32,
    ) {
        if !self.stage_snap_valid || opacity <= 0.01 {
            return;
        }
        self.begin_d2d();
        let sw = stage.w * scale;
        let sh = stage.h * scale;
        let dst = D2D_RECT_F {
            left: stage.x + (stage.w - sw) * 0.5 + dx,
            top: stage.y + (stage.h - sh) * 0.5 + dy,
            right: stage.x + (stage.w - sw) * 0.5 + dx + sw,
            bottom: stage.y + (stage.h - sh) * 0.5 + dy + sh,
        };
        let src = D2D_RECT_F {
            left: stage.x,
            top: stage.y,
            right: stage.right(),
            bottom: stage.bottom(),
        };
        unsafe {
            self.dc.DrawBitmap(
                if blurred { &self.stage_blur_bmp } else { &self.stage_snap_bmp },
                Some(&dst),
                opacity.clamp(0.0, 1.0),
                D2D1_INTERPOLATION_MODE_LINEAR,
                Some(&src),
                None,
            );
        }
    }

    pub fn resize(&mut self, width_px: u32, height_px: u32, dpr: f32) -> Result<(), String> {
        let w = width_px.max(1);
        let h = height_px.max(1);
        if w == self.width_px && h == self.height_px && (dpr - self.dpr).abs() < 0.001 {
            return Ok(());
        }
        self.end_d2d();
        unsafe {
            self.dc.SetTarget(None);
            self.ctx.OMSetRenderTargets(None, None);
        }
        // Temporarily drop references to old backbuffer before ResizeBuffers
        // Create dummy placeholders? Even cleaner: drop old targets via Option?
        // Instead we recreate via swap_chain after clearing target:
        self.d2d_target = unsafe {
            let props = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET,
                ..Default::default()
            };
            self.dc
                .CreateBitmap(D2D_SIZE_U { width: 1, height: 1 }, None, 0, &props)
                .map_err(|e| e.to_string())?
        };
        let dummy_t =
            create_gpu_target(&self.device, 1, 1, DXGI_FORMAT_B8G8R8A8_UNORM).map_err(|e| e.to_string())?;
        self.back_buffer = dummy_t.tex;
        self.back_rtv = dummy_t.rtv;
        let resize_res = unsafe {
            self.ctx.Flush();
            self.swap_chain.ResizeBuffers(
                2,
                w,
                h,
                DXGI_FORMAT_B8G8R8A8_UNORM,
                DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT,
            )
        };
        if let Err(e) = resize_res {
            // Restore the old size instead of leaving 1x1 dummy targets bound
            // (which rendered a permanent blank window). Caller may retry.
            let (ow, oh) = (self.width_px, self.height_px);
            let restored = unsafe {
                self.swap_chain.ResizeBuffers(
                    2,
                    ow,
                    oh,
                    DXGI_FORMAT_B8G8R8A8_UNORM,
                    DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT,
                )
            };
            if restored.is_ok() {
                if let Ok((bb, rtv, d2d_t)) =
                    Self::bind_backbuffer(&self.device, &self.swap_chain, &self.dc, self.dpr)
                {
                    self.back_buffer = bb;
                    self.back_rtv = rtv;
                    self.d2d_target = d2d_t;
                }
            }
            if e.code() == windows::Win32::Graphics::Dxgi::DXGI_ERROR_DEVICE_REMOVED
                || e.code() == windows::Win32::Graphics::Dxgi::DXGI_ERROR_DEVICE_RESET
            {
                self.device_lost = true;
            }
            return Err(format!("ResizeBuffers failed: {e}"));
        }
        let (bb, rtv, d2d_t) = Self::bind_backbuffer(&self.device, &self.swap_chain, &self.dc, dpr)?;
        self.back_buffer = bb;
        self.back_rtv = rtv;
        self.d2d_target = d2d_t;
        self.backdrop_full_copy =
            create_gpu_target(&self.device, w, h, DXGI_FORMAT_B8G8R8A8_UNORM)
                .map_err(|e| e.to_string())?;
        let hw = (w / 2).max(1);
        let hh = (h / 2).max(1);
        self.backdrop_half_a =
            create_gpu_target(&self.device, hw, hh, DXGI_FORMAT_B8G8R8A8_UNORM)
                .map_err(|e| e.to_string())?;
        self.backdrop_half_b =
            create_gpu_target(&self.device, hw, hh, DXGI_FORMAT_B8G8R8A8_UNORM)
                .map_err(|e| e.to_string())?;
        let (stex, sbmp) = Self::create_stage_snap(&self.device, &self.dc, w, h, dpr)?;
        self.stage_snap_tex = stex;
        self.stage_snap_bmp = sbmp;
        let (btex, bbmp) = Self::create_stage_snap(&self.device, &self.dc, hw, hh, dpr * 0.5)?;
        self.stage_blur_tex = btex;
        self.stage_blur_bmp = bbmp;
        self.base_copy = None;
        self.stage_snap_valid = false;
        self.width_px = w;
        self.height_px = h;
        self.dpr = dpr;
        self.squircle_cache.clear();
        self.blurred_lyrics.clear();
        unsafe {
            let _ = self.dcomp_device.Commit();
        }
        Ok(())
    }

    pub fn width_dip(&self) -> f32 {
        self.width_px as f32 / self.dpr.max(0.5)
    }

    pub fn height_dip(&self) -> f32 {
        self.height_px as f32 / self.dpr.max(0.5)
    }

    pub fn begin_d2d(&mut self) {
        if !self.d2d_active {
            unsafe {
                self.dc.SetTarget(&self.d2d_target);
                self.dc.BeginDraw();
                for shape in &self.clip_stack {
                    self.apply_clip(shape);
                }
            }
            self.d2d_active = true;
        }
    }

    pub fn end_d2d(&mut self) {
        if self.d2d_active {
            unsafe {
                for shape in self.clip_stack.iter().rev() {
                    self.remove_clip(shape);
                }
                if let Err(e) = self.dc.EndDraw(None, None) {
                    // D2DERR_RECREATE_TARGET (0x8899000C): device lost, ask
                    // the caller to rebuild the whole engine.
                    if e.code().0 == 0x8899000Cu32 as i32 {
                        self.device_lost = true;
                    }
                }
            }
            self.d2d_active = false;
        }
    }

    pub fn push_clip(&mut self, rect: RectF) {
        self.push_shape(ClipShape::Rect(rect));
    }

    /// Like `push_clip` with a circle. It needs an extra layer, so use it only while animating.
    pub fn push_circle_clip(&mut self, cx: f32, cy: f32, r: f32) {
        self.push_shape(ClipShape::Circle { cx, cy, r });
    }

    /// Like `push_clip` with rounded corners. It needs an extra layer, so use it only while animating.
    pub fn push_rounded_clip(&mut self, rect: RectF, radius: f32) {
        let mask = create_squircle_geometry(&self.d2d_factory, rect, radius)
            .ok()
            .and_then(|g| g.cast::<ID2D1Geometry>().ok());
        self.push_shape(match mask {
            Some(mask) => ClipShape::Masked { bounds: rect, mask },
            None => ClipShape::Rect(rect),
        });
    }

    /// Draws everything up to the next `pop_clip` at this opacity, glass and shadows included.
    /// Keep `bounds` small: the graphics card needs an extra picture of that size.
    pub fn push_fade(&mut self, bounds: RectF, opacity: f32) {
        self.glass_alpha = opacity;
        self.push_shape(ClipShape::Fade { bounds, opacity });
    }

    fn push_shape(&mut self, shape: ClipShape) {
        if self.d2d_active {
            self.apply_clip(&shape);
        }
        self.clip_stack.push(shape);
    }

    pub fn pop_clip(&mut self) {
        if let Some(shape) = self.clip_stack.pop() {
            if matches!(shape, ClipShape::Fade { .. }) {
                self.glass_alpha = 1.0;
            }
            if self.d2d_active {
                self.remove_clip(&shape);
            }
        }
    }

    fn apply_clip(&self, shape: &ClipShape) {
        let bounds = |r: &RectF| D2D_RECT_F { left: r.x, top: r.y, right: r.right(), bottom: r.bottom() };
        match shape {
            ClipShape::Rect(r) => unsafe {
                self.dc.PushAxisAlignedClip(&bounds(r), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            },
            ClipShape::Masked { bounds: r, mask } => self.push_mask(bounds(r), Some(mask.clone()), 1.0),
            ClipShape::Fade { bounds: r, opacity } => self.push_mask(bounds(r), None, *opacity),
            ClipShape::Circle { cx, cy, r } => {
                let circle = D2D1_ELLIPSE { point: Vector2 { X: *cx, Y: *cy }, radiusX: *r, radiusY: *r };
                let mask = unsafe { self.d2d_factory.CreateEllipseGeometry(&circle).ok() };
                self.push_mask(
                    bounds(&RectF::new(cx - r, cy - r, r * 2.0, r * 2.0)),
                    mask.and_then(|m| m.cast::<ID2D1Geometry>().ok()),
                    1.0,
                );
            }
        }
    }

    fn push_mask(&self, bounds: D2D_RECT_F, mask: Option<ID2D1Geometry>, opacity: f32) {
        let mut params = D2D1_LAYER_PARAMETERS1 {
            contentBounds: bounds,
            geometricMask: ManuallyDrop::new(mask),
            maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            maskTransform: Matrix3x2::identity(),
            opacity,
            opacityBrush: ManuallyDrop::new(None),
            layerOptions: D2D1_LAYER_OPTIONS1_NONE,
        };
        unsafe {
            self.dc.PushLayer(&params, None);
            ManuallyDrop::drop(&mut params.geometricMask);
        }
    }

    fn remove_clip(&self, shape: &ClipShape) {
        unsafe {
            match shape {
                ClipShape::Rect(_) => self.dc.PopAxisAlignedClip(),
                ClipShape::Masked { .. } | ClipShape::Fade { .. } | ClipShape::Circle { .. } => self.dc.PopLayer(),
            }
        }
    }

    /// Starts a flat frame: an empty window filled with one colour.
    pub fn fill_window(&mut self, color: D2D1_COLOR_F, radius: f32) {
        self.begin_d2d();
        unsafe {
            self.dc.Clear(Some(&D2D1_COLOR_F::default()));
        }
        let full = RectF::new(0.0, 0.0, self.width_dip(), self.height_dip());
        self.fill_squircle(full, radius, color);
    }

    fn fill_path(&mut self, color: D2D1_COLOR_F, start: Vector2, build: impl FnOnce(&ID2D1GeometrySink)) {
        self.begin_d2d();
        self.set_brush(color);
        unsafe {
            let Ok(path) = self.d2d_factory.CreatePathGeometry() else { return };
            let Ok(sink) = path.Open() else { return };
            sink.BeginFigure(start, D2D1_FIGURE_BEGIN_FILLED);
            build(&sink);
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            if sink.Close().is_ok() {
                self.dc.FillGeometry(&path, &self.brush, None);
            }
        }
    }

    /// A moon whose lit part grows from a crescent on the right (`phase` 0) to full (1).
    pub fn fill_moon(&mut self, cx: f32, cy: f32, r: f32, phase: f32, dark: D2D1_COLOR_F, lit: D2D1_COLOR_F) {
        self.begin_d2d();
        self.set_brush(dark);
        let disc = D2D1_ELLIPSE { point: Vector2 { X: cx, Y: cy }, radiusX: r, radiusY: r };
        unsafe {
            self.dc.FillEllipse(&disc, &self.brush);
        }
        let phase = phase.clamp(0.0, 1.0);
        if phase < 0.002 {
            return;
        }
        let (top, bottom) = (Vector2 { X: cx, Y: cy - r }, Vector2 { X: cx, Y: cy + r });
        // The edge of the shadow is half an ellipse that flattens to a line at half moon.
        let half = (r * (1.0 - 2.0 * phase).abs()).max(0.01);
        let arc = |point: Vector2, width: f32, clockwise: bool| D2D1_ARC_SEGMENT {
            point,
            size: D2D_SIZE_F { width, height: r },
            rotationAngle: 0.0,
            sweepDirection: if clockwise {
                D2D1_SWEEP_DIRECTION_CLOCKWISE
            } else {
                D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE
            },
            arcSize: D2D1_ARC_SIZE_SMALL,
        };
        self.fill_path(lit, top, |sink| unsafe {
            sink.AddArc(&arc(bottom, r, true));
            sink.AddArc(&arc(top, half, phase > 0.5));
        });
    }

    /// The part of a window with rounded bottom corners below a wave whose rest line is at `y`.
    /// `shift` moves the wave by whole periods, each as wide as the window.
    #[allow(clippy::too_many_arguments)]
    pub fn fill_wave(&mut self, w: f32, h: f32, corner: f32, y: f32, height: f32, shift: f32, color: D2D1_COLOR_F) {
        const STEPS: usize = 24;
        let turn = std::f32::consts::TAU;
        let at = |i: usize| i as f32 / STEPS as f32;
        let curve = |t: f32| y - height * (turn * (t + shift)).sin();
        // Slope per third of a step, for the control points of a smooth curve.
        let slope = |t: f32| -height * (turn * (t + shift)).cos() * turn / (STEPS as f32 * 3.0);
        let p = |x: f32, y: f32| Vector2 { X: x, Y: y };
        let third = w / (STEPS as f32 * 3.0);
        self.fill_path(color, p(0.0, curve(0.0)), |sink| unsafe {
            for i in 0..STEPS {
                let (a, b) = (at(i), at(i + 1));
                sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                    point1: p(a * w + third, curve(a) + slope(a)),
                    point2: p(b * w - third, curve(b) - slope(b)),
                    point3: p(b * w, curve(b)),
                });
            }
            sink.AddLine(p(w, h - corner));
            sink.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT { point1: p(w, h), point2: p(w - corner, h) });
            sink.AddLine(p(corner, h));
            sink.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT { point1: p(0.0, h), point2: p(0.0, h - corner) });
        });
    }


    fn write_cb(&self, cb: &RectCB) {
        unsafe {
            let mut mapped = std::mem::zeroed();
            if self
                .ctx
                .Map(&self.cb_rect, 0, D3D11_MAP_WRITE_DISCARD, 0, Some(&mut mapped))
                .is_ok()
            {
                std::ptr::copy_nonoverlapping(cb as *const RectCB, mapped.pData as *mut RectCB, 1);
                self.ctx.Unmap(&self.cb_rect, 0);
            }
        }
    }

    fn draw_hlsl_quad(
        &self,
        rtv: &ID3D11RenderTargetView,
        vp_w: u32,
        vp_h: u32,
        ps: &ID3D11PixelShader,
        srvs: &[Option<ID3D11ShaderResourceView>],
        cb: &RectCB,
        blend: bool,
    ) {
        self.write_cb(cb);
        let vp = D3D11_VIEWPORT {
            TopLeftX: 0.0,
            TopLeftY: 0.0,
            Width: vp_w as f32,
            Height: vp_h as f32,
            MinDepth: 0.0,
            MaxDepth: 1.0,
        };
        unsafe {
            let rtvs = [Some(rtv.clone())];
            self.ctx.OMSetRenderTargets(Some(&rtvs), None);
            self.ctx.RSSetViewports(Some(&[vp]));
            self.ctx
                .OMSetBlendState(if blend { &self.blend_premul } else { &self.blend_replace }, None, 0xffffffff);
            self.ctx
                .IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
            self.ctx.IASetInputLayout(None);
            self.ctx.VSSetShader(&self.vs_rect, None);
            self.ctx.PSSetShader(ps, None);
            let cbs = [Some(self.cb_rect.clone())];
            self.ctx.VSSetConstantBuffers(0, Some(&cbs));
            self.ctx.PSSetConstantBuffers(0, Some(&cbs));
            let samps = [Some(self.sampler_linear.clone())];
            self.ctx.PSSetSamplers(0, Some(&samps));
            if !srvs.is_empty() {
                self.ctx.PSSetShaderResources(0, Some(srvs));
            }
            self.ctx.Draw(4, 0);
            // Unbind SRVs so textures can be bound as RTV in subsequent passes
            let null_srvs: [Option<ID3D11ShaderResourceView>; 2] = [None, None];
            self.ctx.PSSetShaderResources(0, Some(&null_srvs));
        }
    }

    /// Uploads a decoded RGBA8 image (converted to premultiplied BGRA8) to BOTH Direct2D and D3D11 SRV.
    /// Uses LRU eviction and returns evicted keys so the caller can drop them from `art_decode_requested`.
    pub fn upload_art_rgba(
        &mut self,
        key: String,
        w: u32,
        h: u32,
        rgba: &[u8],
        mips: &[(u32, u32, Vec<u8>)],
    ) -> Vec<String> {
        const MAX_GPU_ART: usize = 260;
        const EVICT_GPU_ART_BATCH: usize = 48;

        if w == 0 || h == 0 || rgba.len() < (w * h * 4) as usize {
            return Vec::new();
        }
        let mut evicted = Vec::new();
        if !self.art_bitmaps.contains_key(&key) && self.art_bitmaps.len() >= MAX_GPU_ART {
            evicted = select_lru_evictions(&self.art_lru, MAX_GPU_ART, EVICT_GPU_ART_BATCH);
            for old in &evicted {
                self.art_bitmaps.remove(old);
                self.art_brushes.remove(old);
                self.art_srvs.remove(old);
                self.art_lru.remove(old);
            }
        }
        self.art_clock = self.art_clock.wrapping_add(1);
        self.art_lru.insert(key.clone(), self.art_clock);
        let bgra = premultiplied_bgra(w, h, rgba);
        let mut levels = Vec::with_capacity(1 + mips.len());
        if let Some((bmp, brush)) = self.create_art_brush(w, h, &bgra) {
            self.art_bitmaps.insert(key.clone(), bmp.clone());
            levels.push((bmp, brush));
            for (mw, mh, mip) in mips {
                if mip.len() < (mw * mh * 4) as usize {
                    break;
                }
                let mip_bgra = premultiplied_bgra(*mw, *mh, mip);
                let Some(level) = self.create_art_brush(*mw, *mh, &mip_bgra) else {
                    break;
                };
                levels.push(level);
            }
            self.art_brushes.insert(key.clone(), levels);
        }

        // Also upload as D3D11 SRV for FP16 Aurora shader
        let tdesc = D3D11_TEXTURE2D_DESC {
            Width: w,
            Height: h,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
            ..Default::default()
        };
        let init = D3D11_SUBRESOURCE_DATA {
            pSysMem: bgra.as_ptr() as *const c_void,
            SysMemPitch: w * 4,
            SysMemSlicePitch: 0,
        };
        let mut tex = None;
        if unsafe { self.device.CreateTexture2D(&tdesc, Some(&init), Some(&mut tex)) }.is_ok() {
            if let Some(t) = tex {
                let mut srv = None;
                if unsafe { self.device.CreateShaderResourceView(&t, None, Some(&mut srv)) }.is_ok()
                {
                    if let Some(s) = srv {
                        self.art_srvs.insert(key, s);
                    }
                }
            }
        }
        evicted
    }

    fn create_art_brush(
        &self,
        w: u32,
        h: u32,
        bgra: &[u8],
    ) -> Option<(ID2D1Bitmap1, ID2D1BitmapBrush1)> {
        let props = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
            ..Default::default()
        };
        let bprops = D2D1_BITMAP_BRUSH_PROPERTIES1 {
            extendModeX: D2D1_EXTEND_MODE_CLAMP,
            extendModeY: D2D1_EXTEND_MODE_CLAMP,
            interpolationMode: D2D1_INTERPOLATION_MODE_LINEAR,
        };
        unsafe {
            let bmp = self
                .dc
                .CreateBitmap(
                    D2D_SIZE_U { width: w, height: h },
                    Some(bgra.as_ptr() as *const c_void),
                    w * 4,
                    &props,
                )
                .ok()?;
            let brush = self.dc.CreateBitmapBrush(&bmp, Some(&bprops), None).ok()?;
            Some((bmp, brush))
        }
    }

    /// Updates the 384x384 FP16 living rotating aurora at 30 Hz (AM-Light architecture)
    /// and presents it with TPDF dithering + borderless Squircle window mask at full 240 Hz!
    pub fn render_aurora_backdrop(
        &mut self,
        art_url: &str,
        phase: f32,
        is_light: bool,
        ambient_on: bool,
        cinema_t: f32,
        accent1: [f32; 3],
        accent2: [f32; 3],
        window_radius_dip: f32,
    ) {
        self.end_d2d();
        let now = Instant::now();
        let art_changed = art_url != self.last_aurora_art_url || is_light != self.last_aurora_light;
        // Static frames reuse the blurred texture, including when hovering while paused.
        let inputs = (phase, accent1, accent2, self.art_srvs.contains_key(art_url));
        if !ambient_on || art_changed {
            self.last_aurora_inputs = None;
        }
        let should_update_fp16 = self.last_aurora_inputs.is_none()
            || (self.last_aurora_inputs != Some(inputs)
                && now.duration_since(self.last_aurora_tick).as_millis() >= 33);

        if art_changed {
            // Snapshot current aurora into aurora_prev for smooth 700ms crossfade
            unsafe {
                self.ctx
                    .CopyResource(&self.aurora_prev.tex, &self.aurora_cur.tex);
            }
            self.last_aurora_art_url = art_url.to_string();
            self.last_aurora_light = is_light;
            self.aurora_fade_start = now;
        }

        if ambient_on && should_update_fp16 {
            self.last_aurora_inputs = Some(inputs);
            self.last_aurora_tick = now;
            let art_srv = self.art_srvs.get(art_url).cloned();
            let has_art = if art_srv.is_some() { 1.0 } else { 0.0 };

            // Pass 1: Synthesize rotating multi-current aurora into aurora_tmp
            let cb_aur = RectCB {
                rect_ndc: [-1.0, 1.0, 1.0, -1.0],
                uv_rect: [0.0, 0.0, 1.0, 1.0],
                p0: [phase, if is_light { 1.0 } else { 0.0 }, has_art, 1.0],
                p1: [accent1[0], accent1[1], accent1[2], 1.0],
                p2: [accent2[0], accent2[1], accent2[2], 1.0],
                ..Default::default()
            };
            self.draw_hlsl_quad(
                &self.aurora_tmp.rtv,
                AURORA_SIZE,
                AURORA_SIZE,
                &self.ps_aurora,
                &[art_srv],
                &cb_aur,
                false,
            );

            // Pass 2 & 3: Wide separable Gaussian blur (2 iterations for silky liquid aurora clouds!)
            let inv = 1.0 / (AURORA_SIZE as f32);
            for &rad in &[3.2f32, 6.0f32] {
                let cb_h = RectCB {
                    rect_ndc: [-1.0, 1.0, 1.0, -1.0],
                    uv_rect: [0.0, 0.0, 1.0, 1.0],
                    p0: [inv, 0.0, rad, 0.0],
                    ..Default::default()
                };
                self.draw_hlsl_quad(
                    &self.aurora_cur.rtv,
                    AURORA_SIZE,
                    AURORA_SIZE,
                    &self.ps_blur,
                    &[Some(self.aurora_tmp.srv.clone())],
                    &cb_h,
                    false,
                );
                let cb_v = RectCB {
                    rect_ndc: [-1.0, 1.0, 1.0, -1.0],
                    uv_rect: [0.0, 0.0, 1.0, 1.0],
                    p0: [0.0, inv, rad, 0.0],
                    ..Default::default()
                };
                self.draw_hlsl_quad(
                    &self.aurora_tmp.rtv,
                    AURORA_SIZE,
                    AURORA_SIZE,
                    &self.ps_blur,
                    &[Some(self.aurora_cur.srv.clone())],
                    &cb_v,
                    false,
                );
            }
            // Final blurred aurora sits in aurora_tmp -> copy into aurora_cur
            unsafe {
                self.ctx
                    .CopyResource(&self.aurora_cur.tex, &self.aurora_tmp.tex);
            }
        }

        // Present to main SwapChain backbuffer with TPDF dithering + Apple Squircle window mask
        let fade_raw = (now.duration_since(self.aurora_fade_start).as_secs_f32() / 0.72).clamp(0.0, 1.0);
        let fade_t = fade_raw * fade_raw * (3.0 - 2.0 * fade_raw);
        let cb_pres = RectCB {
            rect_ndc: [-1.0, 1.0, 1.0, -1.0],
            uv_rect: [0.0, 0.0, 1.0, 1.0],
            p0: [
                fade_t,
                if is_light { 1.0 } else { 0.0 },
                cinema_t,
                window_radius_dip * self.dpr,
            ],
            p1: [
                self.width_px as f32,
                self.height_px as f32,
                if ambient_on { 1.0 } else { 0.0 },
                0.0,
            ],
            ..Default::default()
        };
        self.draw_hlsl_quad(
            &self.back_rtv,
            self.width_px,
            self.height_px,
            &self.ps_aurora_present,
            &[
                Some(self.aurora_cur.srv.clone()),
                Some(self.aurora_prev.srv.clone()),
            ],
            &cb_pres,
            false,
        );
    }

    /// Captures the live rendered SwapChain backbuffer and runs a fast half-resolution
    /// separable Gaussian blur so subsequent `draw_liquid_glass(...)` calls refract real scrolling content!
    pub fn capture_and_blur_backdrop(&mut self) {
        self.end_d2d();
        unsafe {
            self.ctx
                .CopyResource(&self.backdrop_full_copy.tex, &self.back_buffer);
        }
        // Without glass, only page transitions need the copy.
        if self.flat_panel.is_some() {
            return;
        }
        let hw = self.backdrop_half_a.width;
        let hh = self.backdrop_half_a.height;
        let inv_w = 1.0 / (hw as f32);
        let inv_h = 1.0 / (hh as f32);

        // Downsample + Horizontal blur pass 1
        let cb_h1 = RectCB {
            rect_ndc: [-1.0, 1.0, 1.0, -1.0],
            uv_rect: [0.0, 0.0, 1.0, 1.0],
            p0: [inv_w, 0.0, 1.85, 0.0],
            ..Default::default()
        };
        self.draw_hlsl_quad(
            &self.backdrop_half_b.rtv,
            hw,
            hh,
            &self.ps_blur,
            &[Some(self.backdrop_full_copy.srv.clone())],
            &cb_h1,
            false,
        );
        // Vertical blur pass 1
        let cb_v1 = RectCB {
            rect_ndc: [-1.0, 1.0, 1.0, -1.0],
            uv_rect: [0.0, 0.0, 1.0, 1.0],
            p0: [0.0, inv_h, 1.85, 0.0],
            ..Default::default()
        };
        self.draw_hlsl_quad(
            &self.backdrop_half_a.rtv,
            hw,
            hh,
            &self.ps_blur,
            &[Some(self.backdrop_half_b.srv.clone())],
            &cb_v1,
            false,
        );
        // Second wide pass for creamy macOS/AM-Light optical glass diffusion
        let cb_h2 = RectCB {
            rect_ndc: [-1.0, 1.0, 1.0, -1.0],
            uv_rect: [0.0, 0.0, 1.0, 1.0],
            p0: [inv_w, 0.0, 2.8, 0.0],
            ..Default::default()
        };
        self.draw_hlsl_quad(
            &self.backdrop_half_b.rtv,
            hw,
            hh,
            &self.ps_blur,
            &[Some(self.backdrop_half_a.srv.clone())],
            &cb_h2,
            false,
        );
        let cb_v2 = RectCB {
            rect_ndc: [-1.0, 1.0, 1.0, -1.0],
            uv_rect: [0.0, 0.0, 1.0, 1.0],
            p0: [0.0, inv_h, 2.8, 0.0],
            ..Default::default()
        };
        self.draw_hlsl_quad(
            &self.backdrop_half_a.rtv,
            hw,
            hh,
            &self.ps_blur,
            &[Some(self.backdrop_half_b.srv.clone())],
            &cb_v2,
            false,
        );
    }

    fn rect_dip_to_ndc(&self, r: RectF) -> [f32; 4] {
        let vw = self.width_dip().max(1.0);
        let vh = self.height_dip().max(1.0);
        let x0 = (r.x / vw) * 2.0 - 1.0;
        let x1 = ((r.x + r.w) / vw) * 2.0 - 1.0;
        let y0 = 1.0 - (r.y / vh) * 2.0;
        let y1 = 1.0 - ((r.y + r.h) / vh) * 2.0;
        [x0, y0, x1, y1]
    }

    /// Renders an AM-Light Optical Liquid Glass capsule refracting the captured backdrop.
    pub fn draw_liquid_glass(&mut self, p: GlassParams) {
        if let Some(panel) = self.flat_panel {
            self.fill_squircle(p.rect, p.radius, panel);
            return;
        }
        self.end_d2d();
        let pad = 2.0;
        let draw_rect = RectF::new(p.rect.x - pad, p.rect.y - pad, p.rect.w + pad * 2.0, p.rect.h + pad * 2.0);
        let cb = RectCB {
            rect_ndc: self.rect_dip_to_ndc(draw_rect),
            uv_rect: [0.0, 0.0, 1.0, 1.0],
            p0: [
                p.rect.x * self.dpr,
                p.rect.y * self.dpr,
                p.rect.w * self.dpr,
                p.rect.h * self.dpr,
            ],
            p1: [
                p.radius * self.dpr,
                self.width_px as f32,
                self.height_px as f32,
                self.dpr,
            ],
            p2: [
                if p.is_light { 1.0 } else { 0.0 },
                p.tint_strength,
                p.refraction_px,
                p.dispersion_px,
            ],
            p3: [p.tint_rgb[0], p.tint_rgb[1], p.tint_rgb[2], p.extra_glow],
            p4: [p.accent_rgb[0], p.accent_rgb[1], p.accent_rgb[2], p.accent_mix],
            p5: [self.glass_alpha.clamp(0.0, 1.0), 0.0, 0.0, 0.0],
        };
        self.draw_hlsl_quad(
            &self.back_rtv,
            self.width_px,
            self.height_px,
            &self.ps_liquid_glass,
            &[
                Some(self.backdrop_half_a.srv.clone()),
                Some(self.backdrop_full_copy.srv.clone()),
            ],
            &cb,
            true,
        );
    }

    /// Renders AM-Light's zero-top-halo directional elevation shadow underneath a cover or capsule.
    pub fn draw_directional_shadow(
        &mut self,
        cover_rect: RectF,
        radius: f32,
        scale: f32,
        is_light: bool,
        accent_rgb: Option<[f32; 3]>,
        opacity: f32,
    ) {
        let opacity = opacity * self.glass_alpha;
        if opacity <= 0.01 || self.flat_panel.is_some() {
            return;
        }
        self.end_d2d();
        let pad_x = 58.0 * scale;
        let pad_top = 8.0 * scale;
        let pad_bot = 88.0 * scale;
        let quad = RectF::new(
            cover_rect.x - pad_x,
            cover_rect.y - pad_top,
            cover_rect.w + pad_x * 2.0,
            cover_rect.h + pad_top + pad_bot,
        );
        let (has_acc, acc) = match accent_rgb {
            Some(c) => (1.0, c),
            None => (0.0, [0.0; 3]),
        };
        let cb = RectCB {
            rect_ndc: self.rect_dip_to_ndc(quad),
            uv_rect: [0.0, 0.0, 1.0, 1.0],
            p0: [
                cover_rect.x * self.dpr,
                cover_rect.y * self.dpr,
                cover_rect.w * self.dpr,
                cover_rect.h * self.dpr,
            ],
            p1: [
                radius * self.dpr,
                scale * self.dpr,
                if is_light { 1.0 } else { 0.0 },
                has_acc,
            ],
            p2: [acc[0], acc[1], acc[2], opacity],
            ..Default::default()
        };
        self.draw_hlsl_quad(
            &self.back_rtv,
            self.width_px,
            self.height_px,
            &self.ps_cover_shadow,
            &[],
            &cb,
            true,
        );
    }

    // ---- Direct2D Squircle & Drawing Helpers ----

    pub fn get_squircle(&mut self, w: f32, h: f32, r: f32) -> Option<ID2D1PathGeometry> {
        let key = ((w * 2.0).round() as i32, (h * 2.0).round() as i32, (r * 2.0).round() as i32);
        if let Some(g) = self.squircle_cache.get(&key) {
            return Some(g.clone());
        }
        if self.squircle_cache.len() > 160 {
            self.squircle_cache.clear();
        }
        let geom = create_squircle_geometry(&self.d2d_factory, RectF::new(0.0, 0.0, w, h), r).ok()?;
        self.squircle_cache.insert(key, geom.clone());
        Some(geom)
    }

    pub fn set_brush(&self, color: D2D1_COLOR_F) {
        unsafe {
            self.brush.SetColor(&color);
        }
    }

    pub fn fill_squircle(&mut self, rect: RectF, radius: f32, color: D2D1_COLOR_F) {
        self.begin_d2d();
        let Some(geom) = self.get_squircle(rect.w, rect.h, radius) else {
            return;
        };
        self.set_brush(color);
        unsafe {
            let mut prev = Matrix3x2::default();
            self.dc.GetTransform(&mut prev);
            self.dc.SetTransform(&Matrix3x2::translation(rect.x, rect.y));
            self.dc.FillGeometry(&geom, &self.brush, None);
            self.dc.SetTransform(&prev);
        }
    }

    pub fn stroke_squircle(&mut self, rect: RectF, radius: f32, color: D2D1_COLOR_F, stroke_w: f32) {
        self.begin_d2d();
        let Some(geom) = self.get_squircle(rect.w, rect.h, radius) else {
            return;
        };
        self.set_brush(color);
        unsafe {
            let mut prev = Matrix3x2::default();
            self.dc.GetTransform(&mut prev);
            self.dc.SetTransform(&Matrix3x2::translation(rect.x, rect.y));
            self.dc.DrawGeometry(&geom, &self.brush, stroke_w, None);
            self.dc.SetTransform(&prev);
        }
    }

    /// Draws an artwork bitmap cleanly clipped inside an Apple continuous-curvature Squircle!
    /// Uses a cached `ID2D1BitmapBrush1` with ObjectFit::Cover matrix: ZERO `PushLayer`, SINGLE GPU draw call!
    pub fn draw_squircle_artwork(
        &mut self,
        rect: RectF,
        radius: f32,
        art_url: &str,
        placeholder: D2D1_COLOR_F,
        opacity: f32,
    ) {
        self.begin_d2d();
        // Smallest level that still covers the target in physical pixels.
        let target_px = rect.w.max(rect.h) * self.dpr;
        let art_level = self.art_brushes.get(art_url).and_then(|levels| {
            levels
                .iter()
                .rev()
                .find(|(bmp, _)| {
                    let sz = unsafe { bmp.GetSize() };
                    sz.width.min(sz.height) >= target_px
                })
                .or_else(|| levels.first())
                .cloned()
        });
        if art_level.is_some() {
            self.art_clock = self.art_clock.wrapping_add(1);
            if let Some(slot) = self.art_lru.get_mut(art_url) {
                *slot = self.art_clock;
            }
        }
        let Some(geom) = self.get_squircle(rect.w, rect.h, radius) else {
            return;
        };
        unsafe {
            let mut prev = Matrix3x2::default();
            self.dc.GetTransform(&mut prev);
            self.dc.SetTransform(&Matrix3x2::translation(rect.x, rect.y));
            if let Some((bmp, brush)) = art_level {
                let bsz = bmp.GetSize();
                let scale = (rect.w / bsz.width.max(1.0)).max(rect.h / bsz.height.max(1.0));
                let tx = (rect.w - bsz.width * scale) * 0.5;
                let ty = (rect.h - bsz.height * scale) * 0.5;
                let mat = Matrix3x2 {
                    M11: scale,
                    M12: 0.0,
                    M21: 0.0,
                    M22: scale,
                    M31: tx,
                    M32: ty,
                };
                brush.SetTransform(&mat);
                brush.SetOpacity(opacity);
                self.dc.FillGeometry(&geom, &brush, None);
            } else {
                self.set_brush(placeholder);
                self.dc.FillGeometry(&geom, &self.brush, None);
            }
            self.dc.SetTransform(&prev);
        }
    }

    // ---- DirectWrite Private Font Collection & Mixed CJK/Latin Typography ----

    /// Loads all cached `.ttf` / `.otf` font files from `dir` into an isolated in-process
    /// DirectWrite `IDWriteFontCollection` (zero system font registry pollution!) and invalidates caches.
    pub fn reload_custom_fonts(&mut self, dir: &std::path::Path) {
        if self.dwrite5.is_none() {
            self.dwrite5 = self.dwrite.cast::<IDWriteFactory5>().ok();
        }
        let Some(ref dw5) = self.dwrite5 else {
            return;
        };
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        let mut files = Vec::new();
        for e in entries.flatten() {
            let p = e.path();
            if let Some(ext) = p.extension().and_then(|s| s.to_str()) {
                if ext.eq_ignore_ascii_case("ttf") || ext.eq_ignore_ascii_case("otf") {
                    if std::fs::metadata(&p).map(|m| m.len() > 4096).unwrap_or(false) {
                        files.push(p);
                    }
                }
            }
        }
        if files.is_empty() {
            return;
        }
        unsafe {
            let Ok(builder_base) = dw5.CreateFontSetBuilder() else {
                return;
            };
            let Ok(builder): windows::core::Result<IDWriteFontSetBuilder1> = builder_base.cast() else {
                return;
            };
            let mut added = 0usize;
            for path in &files {
                let h = HSTRING::from(path.as_os_str());
                if let Ok(ff) = self.dwrite.CreateFontFileReference(PCWSTR(h.as_ptr()), None) {
                    if builder.AddFontFile(&ff).is_ok() {
                        added += 1;
                    }
                }
            }
            if added == 0 {
                return;
            }
            if let Ok(font_set) = builder.CreateFontSet() {
                if let Ok(col1) = dw5.CreateFontCollectionFromFontSet(&font_set) {
                    if let Ok(col) = col1.cast::<IDWriteFontCollection>() {
                        self.custom_font_col = Some(col);
                        self.text_formats.clear();
                        self.text_layouts.clear();
                        self.blurred_lyrics.clear();
                    }
                }
            }
        }
    }

    fn custom_collection_has(&self, family: &str) -> bool {
        let Some(ref col) = self.custom_font_col else {
            return false;
        };
        let h = HSTRING::from(family);
        let mut idx = 0u32;
        let mut exists = windows::core::BOOL(0);
        unsafe {
            col.FindFamilyName(PCWSTR(h.as_ptr()), &mut idx, &mut exists).is_ok() && exists.as_bool()
        }
    }

    /// Updates active CJK & Latin/digit font presets; clears layout/blur caches only when changed.
    pub fn set_font_preset(&mut self, cjk_preset: &str, en_preset: &str) {
        let cjk = match cjk_preset {
            "zen-maru" => "Zen Maru Gothic",
            "noto-serif" => "Noto Serif TC",
            "system" => "Segoe UI Variable Text",
            _ => "Noto Sans TC",
        };
        let en = match en_preset {
            "plus-jakarta" => Some("Plus Jakarta Sans"),
            "inter" => Some("Inter"),
            _ => None,
        };
        if self.active_cjk_family != cjk || self.active_en_family.as_deref() != en {
            self.active_cjk_family = cjk.to_string();
            self.active_en_family = en.map(String::from);
            self.text_formats.clear();
            self.text_layouts.clear();
            self.blurred_lyrics.clear();
        }
    }

    /// Applies sleek geometric Latin/digit font (`Plus Jakarta Sans` / `Inter`) to ASCII/Latin runs
    /// inside mixed CJK+English strings while keeping CJK characters in the active CJK font!
    fn apply_latin_font_runs(&self, layout: &IDWriteTextLayout, wide: &[u16]) {
        let Some(ref en_fam) = self.active_en_family else {
            return;
        };
        if !self.custom_collection_has(en_fam) {
            return;
        }
        let Some(ref col) = self.custom_font_col else {
            return;
        };
        let en_h = HSTRING::from(en_fam.as_str());
        let n = wide.len();
        let mut i = 0usize;
        while i < n {
            // Skip non-Latin/non-ASCII characters
            let c = wide[i];
            let is_lat = |ch: u16| (ch >= 0x0021 && ch <= 0x024F) || ch == 0x2019 || ch == 0x2013;
            let is_alnum = |ch: u16| {
                (ch >= b'0' as u16 && ch <= b'9' as u16)
                    || (ch >= b'A' as u16 && ch <= b'Z' as u16)
                    || (ch >= b'a' as u16 && ch <= b'z' as u16)
                    || (ch >= 0x00C0 && ch <= 0x024F)
            };
            if is_lat(c) {
                let start = i;
                let mut has_alnum = is_alnum(c);
                i += 1;
                while i < n {
                    let ch = wide[i];
                    if is_lat(ch) {
                        if is_alnum(ch) {
                            has_alnum = true;
                        }
                        i += 1;
                    } else if ch == b' ' as u16 && (i + 1 == n || is_lat(wide[i + 1])) {
                        i += 1;
                    } else {
                        break;
                    }
                }
                if has_alnum {
                    let range = DWRITE_TEXT_RANGE {
                        startPosition: start as u32,
                        length: (i - start) as u32,
                    };
                    unsafe {
                        let _ = layout.SetFontCollection(col, range);
                        let _ = layout.SetFontFamilyName(PCWSTR(en_h.as_ptr()), range);
                    }
                }
            } else {
                i += 1;
            }
        }
    }

    pub fn text_format(
        &mut self,
        size_px: f32,
        weight: u32,
        wrap: bool,
        align: DWRITE_TEXT_ALIGNMENT,
    ) -> Option<IDWriteTextFormat> {
        let key = ((size_px * 10.0).round() as u32, weight, wrap, align.0 as u8);
        if let Some(f) = self.text_formats.get(&key) {
            return Some(f.clone());
        }
        // Use private custom font collection if the active CJK font is loaded there (e.g. Zen Maru Gothic),
        // otherwise gracefully fall back to system Noto Sans TC / Noto Serif TC / Segoe UI!
        let (family_name, use_custom) = if self.custom_collection_has(&self.active_cjk_family) {
            (self.active_cjk_family.as_str(), true)
        } else if self.active_cjk_family == "Zen Maru Gothic" {
            ("Noto Sans TC", false)
        } else {
            (self.active_cjk_family.as_str(), false)
        };
        let family = HSTRING::from(family_name);
        let locale = HSTRING::from("zh-TW");
        let font_col = if use_custom {
            self.custom_font_col.as_ref()
        } else {
            None
        };
        let fmt = unsafe {
            self.dwrite
                .CreateTextFormat(
                    PCWSTR(family.as_ptr()),
                    font_col,
                    DWRITE_FONT_WEIGHT(weight as i32),
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    size_px,
                    PCWSTR(locale.as_ptr()),
                )
                .ok()?
        };
        if let (Some(fallback), Ok(fmt1)) = (&self.font_fallback, fmt.cast::<IDWriteTextFormat1>()) {
            unsafe {
                let _ = fmt1.SetFontFallback(fallback);
            }
        }
        unsafe {
            let _ = fmt.SetWordWrapping(if wrap {
                DWRITE_WORD_WRAPPING_WRAP
            } else {
                DWRITE_WORD_WRAPPING_NO_WRAP
            });
            let _ = fmt.SetTextAlignment(align);
            let _ = fmt.SetParagraphAlignment(if wrap {
                DWRITE_PARAGRAPH_ALIGNMENT_NEAR
            } else {
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER
            });
            if !wrap {
                let ellipsis = self.dwrite.CreateEllipsisTrimmingSign(&fmt).ok();
                let trim = DWRITE_TRIMMING {
                    granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                    delimiter: 0,
                    delimiterCount: 0,
                };
                let _ = fmt.SetTrimming(&trim, ellipsis.as_ref());
            }
        }
        self.text_formats.insert(key, fmt.clone());
        Some(fmt)
    }

    #[inline]
    fn layout_cache_key(
        text: &str,
        w_q: u32,
        h_q: u32,
        size_q: u32,
        weight: u32,
        flags: u32,
    ) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        let mix = |h: &mut u64, v: u64| {
            *h ^= v;
            *h = h.wrapping_mul(0x0100_0000_01b3);
        };
        mix(&mut h, w_q as u64);
        mix(&mut h, h_q as u64);
        mix(&mut h, size_q as u64);
        mix(&mut h, weight as u64);
        mix(&mut h, flags as u64);
        for &b in text.as_bytes() {
            mix(&mut h, b as u64);
        }
        h
    }

    pub fn draw_text(
        &mut self,
        text: &str,
        rect: RectF,
        size_px: f32,
        weight: u32,
        color: D2D1_COLOR_F,
        wrap: bool,
        align: DWRITE_TEXT_ALIGNMENT,
        tabular: bool,
    ) {
        if text.is_empty() || rect.w <= 1.0 || rect.h <= 1.0 {
            return;
        }
        self.begin_d2d();
        let w_q = rect.w.round() as u32;
        let h_q = rect.h.round() as u32;
        let s_q = (size_px * 10.0).round() as u32;
        let flags = (wrap as u32) | ((tabular as u32) << 1) | ((align.0 as u32) << 2);
        let key = Self::layout_cache_key(text, w_q, h_q, s_q, weight, flags);

        let layout = if let Some((l, _, _)) = self.text_layouts.get(&key) {
            l.clone()
        } else {
            if self.text_layouts.len() > 768 {
                self.text_layouts.clear();
            }
            let Some(fmt) = self.text_format(size_px, weight, wrap, align) else {
                return;
            };
            let wide: Vec<u16> = text.encode_utf16().collect();
            let Ok(l) = (unsafe {
                self.dwrite
                    .CreateTextLayout(&wide, &fmt, w_q as f32, h_q as f32)
            }) else {
                return;
            };
            self.apply_latin_font_runs(&l, &wide);
            if tabular {
                unsafe {
                    let _ = l.SetTypography(
                        &self.tnum_typography,
                        DWRITE_TEXT_RANGE {
                            startPosition: 0,
                            length: wide.len() as u32,
                        },
                    );
                }
            }
            self.text_layouts.insert(key, (l.clone(), 0.0, 0.0));
            l
        };
        self.set_brush(color);
        unsafe {
            self.dc.DrawTextLayout(
                Vector2 { X: rect.x, Y: rect.y },
                &layout,
                &self.brush,
                D2D1_DRAW_TEXT_OPTIONS_CLIP | D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
            );
        }
    }

    pub fn create_lyric_layout(
        &mut self,
        text: &str,
        max_w: f32,
        font_px: f32,
        weight: u32,
    ) -> Option<(IDWriteTextLayout, f32, f32)> {
        let w_q = max_w.max(80.0).round() as u32;
        let s_q = (font_px * 10.0).round() as u32;
        let key = Self::layout_cache_key(text, w_q, 400, s_q, weight, 0x8000_0001);
        if let Some(hit) = self.text_layouts.get(&key) {
            return Some(hit.clone());
        }
        if self.text_layouts.len() > 768 {
            self.text_layouts.clear();
        }
        let fmt = self.text_format(font_px, weight, true, DWRITE_TEXT_ALIGNMENT_LEADING)?;
        let wide: Vec<u16> = text.encode_utf16().collect();
        let layout = unsafe {
            self.dwrite
                .CreateTextLayout(&wide, &fmt, w_q as f32, 400.0)
                .ok()?
        };
        self.apply_latin_font_runs(&layout, &wide);
        let mut metrics = Default::default();
        unsafe {
            layout.GetMetrics(&mut metrics).ok()?;
        }
        let res = (layout, metrics.widthIncludingTrailingWhitespace, metrics.height);
        self.text_layouts.insert(key, res.clone());
        Some(res)
    }

    /// Width in DIPs of a single line of text, rounded up so a box of this width never trims it.
    pub fn measure_text(&mut self, text: &str, size_px: f32, weight: u32) -> f32 {
        self.get_text_layout(
            text,
            4096.0,
            64.0,
            size_px,
            weight,
            false,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            false,
        )
        .and_then(|l| {
            let mut m = DWRITE_TEXT_METRICS::default();
            unsafe { l.GetMetrics(&mut m).ok().map(|_| m) }
        })
        .map_or(0.0, |m| m.widthIncludingTrailingWhitespace.ceil() + 1.0)
    }

    /// Gets or creates a cached DirectWrite `IDWriteTextLayout` matching `draw_text` parameters.
    #[allow(clippy::too_many_arguments)]
    pub fn get_text_layout(
        &mut self,
        text: &str,
        w: f32,
        h: f32,
        size_px: f32,
        weight: u32,
        wrap: bool,
        align: DWRITE_TEXT_ALIGNMENT,
        tabular: bool,
    ) -> Option<IDWriteTextLayout> {
        if text.is_empty() || w <= 1.0 || h <= 1.0 {
            return None;
        }
        let w_q = w.round() as u32;
        let h_q = h.round() as u32;
        let s_q = (size_px * 10.0).round() as u32;
        let flags = (wrap as u32) | ((tabular as u32) << 1) | ((align.0 as u32) << 2);
        let key = Self::layout_cache_key(text, w_q, h_q, s_q, weight, flags);
        if let Some((l, _, _)) = self.text_layouts.get(&key) {
            return Some(l.clone());
        }
        if self.text_layouts.len() > 768 {
            self.text_layouts.clear();
        }
        let fmt = self.text_format(size_px, weight, wrap, align)?;
        let wide: Vec<u16> = text.encode_utf16().collect();
        let l = unsafe {
            self.dwrite
                .CreateTextLayout(&wide, &fmt, w_q as f32, h_q as f32)
                .ok()?
        };
        self.apply_latin_font_runs(&l, &wide);
        if tabular {
            unsafe {
                let _ = l.SetTypography(
                    &self.tnum_typography,
                    DWRITE_TEXT_RANGE {
                        startPosition: 0,
                        length: wide.len() as u32,
                    },
                );
            }
        }
        self.text_layouts.insert(key, (l.clone(), 0.0, 0.0));
        Some(l)
    }

    /// Maps a DIP pointer coordinate `(px, py)` inside `rect` to an exact UTF-16 character index.
    #[allow(clippy::too_many_arguments)]
    pub fn hit_test_text_point(
        &mut self,
        text: &str,
        rect: RectF,
        size_px: f32,
        weight: u32,
        wrap: bool,
        align: DWRITE_TEXT_ALIGNMENT,
        px: f32,
        py: f32,
    ) -> usize {
        let Some(layout) = self.get_text_layout(text, rect.w, rect.h, size_px, weight, wrap, align, false) else {
            return 0;
        };
        let mut trailing = windows::core::BOOL(0);
        let mut inside = windows::core::BOOL(0);
        let mut m = DWRITE_HIT_TEST_METRICS::default();
        if unsafe {
            layout.HitTestPoint(px - rect.x, py - rect.y, &mut trailing, &mut inside, &mut m)
        }
        .is_ok()
        {
            let pos = m.textPosition as usize + if trailing.as_bool() { m.length as usize } else { 0 };
            let max_u16 = text.encode_utf16().count();
            pos.min(max_u16)
        } else {
            0
        }
    }

    /// Draws smooth rounded selection highlight rectangles behind UTF-16 character range `[start..end)`.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_text_selection_highlight(
        &mut self,
        text: &str,
        rect: RectF,
        size_px: f32,
        weight: u32,
        wrap: bool,
        align: DWRITE_TEXT_ALIGNMENT,
        start_u16: usize,
        end_u16: usize,
        color: D2D1_COLOR_F,
    ) {
        let lo = start_u16.min(end_u16);
        let hi = start_u16.max(end_u16);
        if hi <= lo {
            return;
        }
        let Some(layout) = self.get_text_layout(text, rect.w, rect.h, size_px, weight, wrap, align, false) else {
            return;
        };
        let mut count = 0u32;
        unsafe {
            let _ = layout.HitTestTextRange(
                lo as u32,
                (hi - lo) as u32,
                rect.x,
                rect.y,
                None,
                &mut count,
            );
        }
        if count == 0 {
            return;
        }
        let mut buf = vec![DWRITE_HIT_TEST_METRICS::default(); count.min(32) as usize];
        let mut actual = 0u32;
        if unsafe {
            layout.HitTestTextRange(
                lo as u32,
                (hi - lo) as u32,
                rect.x,
                rect.y,
                Some(&mut buf),
                &mut actual,
            )
        }
        .is_ok()
        {
            self.begin_d2d();
            for m in buf.iter().take(actual as usize) {
                if m.width > 0.5 && m.height > 0.5 {
                    let hr = RectF::new(m.left - 1.5, m.top, m.width + 3.0, m.height);
                    self.fill_squircle(hr, 4.0, color);
                }
            }
        }
    }

    /// Draws a crisp vertical text caret at UTF-16 index `pos_u16` inside `rect`.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_text_caret(
        &mut self,
        text: &str,
        rect: RectF,
        size_px: f32,
        weight: u32,
        wrap: bool,
        align: DWRITE_TEXT_ALIGNMENT,
        pos_u16: usize,
        color: D2D1_COLOR_F,
    ) {
        let (cx, cy, ch) = if text.is_empty() {
            (rect.x + 1.0, rect.y + (rect.h - size_px * 1.2) * 0.5, size_px * 1.2)
        } else if let Some(layout) =
            self.get_text_layout(text, rect.w, rect.h, size_px, weight, wrap, align, false)
        {
            let mut px = 0.0f32;
            let mut py = 0.0f32;
            let mut m = DWRITE_HIT_TEST_METRICS::default();
            let max_u16 = text.encode_utf16().count();
            let (idx, trail) = if pos_u16 >= max_u16 && max_u16 > 0 {
                (max_u16 - 1, true)
            } else {
                (pos_u16.min(max_u16), false)
            };
            if unsafe { layout.HitTestTextPosition(idx as u32, trail, &mut px, &mut py, &mut m) }.is_ok() {
                (rect.x + px, rect.y + py + 1.0, (m.height - 2.0).max(size_px))
            } else {
                (rect.x + 1.0, rect.y + (rect.h - size_px * 1.2) * 0.5, size_px * 1.2)
            }
        } else {
            return;
        };
        let clamped_x = cx.clamp(rect.x, rect.right() - 2.0);
        self.fill_squircle(RectF::new(clamped_x, cy, 1.6, ch), 0.8, color);
    }

    /// Draws an inactive lyric line with TRUE Direct2D Hardware Gaussian Blur cached as a GPU bitmap!
    /// Zero per-frame blur cost: caches by `(hash(text, max_w, font_px, is_light), quantized_sigma)`.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_blurred_lyric_line(
        &mut self,
        cache_key: u64,
        text: &str,
        x: f32,
        y: f32,
        max_w: f32,
        font_px: f32,
        sigma: f32,
        scale: f32,
        color: D2D1_COLOR_F,
    ) {
        self.begin_d2d();
        let q_sigma = ((sigma.clamp(0.0, 5.5) * 2.0).round() as u32).max(1);
        let sigma_f = (q_sigma as f32) * 0.5;
        let pad = (sigma_f * 3.0).ceil() + 4.0;

        if !self.blurred_lyrics.contains_key(&(cache_key, q_sigma)) {
            if self.blurred_lyrics.len() > 140 {
                self.blurred_lyrics.clear();
            }
            if let Some((layout, _lw, lh)) = self.create_lyric_layout(text, max_w, font_px, 700) {
                let bw_dip = (max_w + pad * 2.0).ceil();
                let bh_dip = (lh + pad * 2.0).ceil();
                let bw_px = ((bw_dip * self.dpr).ceil() as u32).clamp(4, 2048);
                let bh_px = ((bh_dip * self.dpr).ceil() as u32).clamp(4, 1024);
                let props = D2D1_BITMAP_PROPERTIES1 {
                    pixelFormat: D2D1_PIXEL_FORMAT {
                        format: DXGI_FORMAT_B8G8R8A8_UNORM,
                        alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                    },
                    dpiX: 96.0 * self.dpr,
                    dpiY: 96.0 * self.dpr,
                    bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET,
                    ..Default::default()
                };
                if let (Ok(raw_bmp), Ok(blur_bmp)) = unsafe {
                    (
                        self.dc.CreateBitmap(D2D_SIZE_U { width: bw_px, height: bh_px }, None, 0, &props),
                        self.dc.CreateBitmap(D2D_SIZE_U { width: bw_px, height: bh_px }, None, 0, &props),
                    )
                } {
                    // End current frame target, render crisp white text -> raw_bmp, run hardware GaussianBlur -> blur_bmp!
                    self.end_d2d();
                    unsafe {
                        // Step A: draw solid white text into raw_bmp
                        self.dc.SetTarget(&raw_bmp);
                        self.dc.BeginDraw();
                        self.dc.Clear(Some(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.0 }));
                        self.brush.SetColor(&D2D1_COLOR_F {
                            r: color.r,
                            g: color.g,
                            b: color.b,
                            a: 1.0,
                        });
                        self.dc.DrawTextLayout(
                            Vector2 { X: pad, Y: pad },
                            &layout,
                            &self.brush,
                            D2D1_DRAW_TEXT_OPTIONS_NO_SNAP | D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
                        );
                        let _ = self.dc.EndDraw(None, None);

                        // Step B: run GPU CLSID_D2D1GaussianBlur -> blur_bmp
                        self.blur_effect.SetInput(0, &raw_bmp, true);
                        let _ = self.blur_effect.SetValue(
                            D2D1_GAUSSIANBLUR_PROP_STANDARD_DEVIATION.0 as u32,
                            windows::Win32::Graphics::Direct2D::D2D1_PROPERTY_TYPE_FLOAT,
                            &sigma_f.to_ne_bytes(),
                        );
                        self.dc.SetTarget(&blur_bmp);
                        self.dc.BeginDraw();
                        self.dc.Clear(Some(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.0 }));
                        if let Ok(out_img) = self.blur_effect.GetOutput() {
                            self.dc.DrawImage(
                                &out_img,
                                None,
                                None,
                                D2D1_INTERPOLATION_MODE_LINEAR,
                                D2D1_COMPOSITE_MODE_SOURCE_OVER,
                            );
                        }
                        let _ = self.dc.EndDraw(None, None);
                        self.dc.SetTarget(&self.d2d_target);
                    }
                    self.begin_d2d();
                    self.blurred_lyrics.insert(
                        (cache_key, q_sigma),
                        CachedBlurLyric {
                            bmp: blur_bmp,
                            width: bw_dip,
                            height: bh_dip,
                        },
                    );
                }
            }
        }

        if let Some(entry) = self.blurred_lyrics.get(&(cache_key, q_sigma)) {
            let s = scale.clamp(0.4, 1.5);
            let dst = D2D_RECT_F {
                left: x - pad * s,
                top: y - pad * s,
                right: x + (entry.width - pad) * s,
                bottom: y + (entry.height - pad) * s,
            };
            unsafe {
                self.dc.DrawBitmap(
                    &entry.bmp,
                    Some(&dst),
                    color.a,
                    D2D1_INTERPOLATION_MODE_LINEAR,
                    None,
                    None,
                );
            }
        }
    }

    /// Draws a single karaoke word with TRUE pixel-level intra-glyph horizontal feathered linear gradient sweep
    /// (zero per-frame brush allocation, full DirectWrite kerning preserved, 240Hz subpixel NO_SNAP!).
    #[allow(clippy::too_many_arguments)]
    pub fn draw_karaoke_word_sweep(
        &mut self,
        layout: &IDWriteTextLayout,
        x: f32,
        y: f32,
        grad_start_x: f32,
        grad_end_x: f32,
        is_light: bool,
        line_alpha: f32,
        frontier_x: f32,
        glow_radius: f32,
        glow_alpha: f32,
    ) {
        self.begin_d2d();
        let sweep_brush = if is_light {
            &self.karaoke_sweep_light
        } else {
            &self.karaoke_sweep_dark
        };
        unsafe {
            // Optional soft feathered luminous crest right at the moving sweep frontier (dark mode only)
            if !is_light && glow_alpha > 0.015 && glow_radius > 4.0 {
                self.karaoke_glow_dark.SetStartPoint(Vector2 {
                    X: frontier_x - glow_radius,
                    Y: y,
                });
                self.karaoke_glow_dark.SetEndPoint(Vector2 {
                    X: frontier_x + glow_radius,
                    Y: y,
                });
                self.karaoke_glow_dark.SetOpacity(glow_alpha.clamp(0.0, 0.35));
                for &(dx, dy) in &[(-1.0, -0.8), (1.0, -0.8), (0.0, 1.1)] {
                    self.dc.DrawTextLayout(
                        Vector2 { X: x + dx, Y: y + dy },
                        layout,
                        &self.karaoke_glow_dark,
                        D2D1_DRAW_TEXT_OPTIONS_NO_SNAP,
                    );
                }
            }

            sweep_brush.SetStartPoint(Vector2 { X: grad_start_x, Y: y });
            sweep_brush.SetEndPoint(Vector2 { X: grad_end_x, Y: y });
            sweep_brush.SetOpacity(line_alpha.clamp(0.0, 1.0));
            self.dc.DrawTextLayout(
                Vector2 { X: x, Y: y },
                layout,
                sweep_brush,
                D2D1_DRAW_TEXT_OPTIONS_NO_SNAP | D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
            );
        }
    }

    pub fn clear_blurred_lyrics_cache(&mut self) {
        self.blurred_lyrics.clear();
    }

    /// Block until the swap chain is ready for another frame (max 1 queued).
    /// Call before rendering; timeout guards against a wedged compositor.
    pub fn wait_frame_latency(&self) {
        if let Some(h) = self.frame_latency_handle {
            unsafe {
                let _ = WaitForSingleObject(h, 100);
            }
        }
    }

    /// Presents the frame to DirectComposition (double-buffered FLIP_SEQUENTIAL).
    /// Note: DirectComposition visual tree is committed at init & resize ONLY (zero per-frame DWM IPC!).
    /// Returns `(end_d2d_ms, present_ms, device_lost, occluded)`.
    pub fn present(&mut self, vsync: bool) -> (f64, f64, bool, bool) {
        let t0 = Instant::now();
        self.end_d2d();
        let d2d_ms = t0.elapsed().as_secs_f64() * 1000.0;
        let t1 = Instant::now();
        let hr = unsafe {
            self.swap_chain.Present(if vsync { 1 } else { 0 }, DXGI_PRESENT(0))
        };
        let device_lost = self.device_lost || is_device_lost(hr);
        let occluded = hr.0 == 0x087A_0001u32 as i32; // DXGI_STATUS_OCCLUDED
        let pres_ms = t1.elapsed().as_secs_f64() * 1000.0;
        (d2d_ms, pres_ms, device_lost, occluded)
    }
}

impl Drop for GpuEngine {
    fn drop(&mut self) {
        if let Some(h) = self.frame_latency_handle.take() {
            unsafe {
                let _ = CloseHandle(h);
            }
        }
    }
}

fn is_device_lost(hr: windows::core::HRESULT) -> bool {
    use windows::Win32::Graphics::Dxgi::{DXGI_ERROR_DEVICE_REMOVED, DXGI_ERROR_DEVICE_RESET};
    hr == DXGI_ERROR_DEVICE_REMOVED || hr == DXGI_ERROR_DEVICE_RESET
}

/// Fonts for characters missing in the chosen one. Noto Sans TC lacks kanji that only Japanese
/// uses, and the Windows fallback draws those in a thin font whatever weight was asked for.
fn kanji_fallback(dwrite: &IDWriteFactory) -> windows::core::Result<IDWriteFontFallback> {
    let factory: IDWriteFactory2 = dwrite.cast()?;
    let ranges = [
        DWRITE_UNICODE_RANGE { first: 0x3005, last: 0x3007 },
        DWRITE_UNICODE_RANGE { first: 0x3400, last: 0x4dbf },
        DWRITE_UNICODE_RANGE { first: 0x4e00, last: 0x9fff },
        DWRITE_UNICODE_RANGE { first: 0xf900, last: 0xfaff },
    ];
    let families = [w!("Noto Sans JP"), w!("Yu Gothic UI"), w!("Yu Gothic"), w!("Meiryo")];
    let families = families.map(|f| f.as_ptr());
    unsafe {
        let builder = factory.CreateFontFallbackBuilder()?;
        builder.AddMapping(&ranges, &families, None, PCWSTR::null(), PCWSTR::null(), 1.0)?;
        builder.AddMappings(&factory.GetSystemFontFallback()?)?;
        builder.CreateFontFallback()
    }
}

fn premultiplied_bgra(w: u32, h: u32, rgba: &[u8]) -> Vec<u8> {
    let mut bgra = vec![0u8; (w * h * 4) as usize];
    for (src, dst) in rgba.chunks_exact(4).zip(bgra.chunks_exact_mut(4)) {
        let a = src[3] as u32;
        dst[0] = ((src[2] as u32 * a) / 255) as u8;
        dst[1] = ((src[1] as u32 * a) / 255) as u8;
        dst[2] = ((src[0] as u32 * a) / 255) as u8;
        dst[3] = src[3];
    }
    bgra
}

fn select_lru_evictions(
    lru: &HashMap<String, u64>,
    max_entries: usize,
    batch: usize,
) -> Vec<String> {
    if lru.len() < max_entries || batch == 0 {
        return Vec::new();
    }
    let mut pairs: Vec<(&String, u64)> = lru.iter().map(|(k, &ts)| (k, ts)).collect();
    pairs.sort_by_key(|&(_, ts)| ts);
    pairs
        .into_iter()
        .take(batch.min(lru.len()))
        .map(|(k, _)| k.clone())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lru_eviction_picks_oldest_keys_only_at_capacity() {
        let mut lru = HashMap::new();
        lru.insert("a".to_string(), 10);
        lru.insert("b".to_string(), 2);
        lru.insert("c".to_string(), 5);
        assert!(select_lru_evictions(&lru, 4, 2).is_empty());
        assert_eq!(
            select_lru_evictions(&lru, 3, 2),
            vec!["b".to_string(), "c".to_string()]
        );
        assert!(select_lru_evictions(&lru, 3, 0).is_empty());
    }
}
