// Native Windows 11 Acrylic Frosted Glass System Tray Popup for Nyx Native.
// Replaces the legacy Win32 TrackPopupMenu with a DWM Acrylic (DWMSBT_TRANSIENTWINDOW)
// + Direct2D + DirectWrite crisp vector flyout featuring Now Playing info & quick transport.

use std::cell::RefCell;
use std::mem::size_of;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use windows::core::w;
use windows::Win32::Foundation::{
    GetLastError, ERROR_CLASS_ALREADY_EXISTS, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM,
};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT, D2D_RECT_F, D2D_SIZE_U,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1Factory, ID2D1HwndRenderTarget, ID2D1SolidColorBrush,
    D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ELLIPSE, D2D1_FACTORY_TYPE_SINGLE_THREADED,
    D2D1_HWND_RENDER_TARGET_PROPERTIES, D2D1_PRESENT_OPTIONS_NONE,
    D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_DEFAULT, D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, DWRITE_FACTORY_TYPE_SHARED,
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_BOLD,
    DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_FONT_WEIGHT_REGULAR, DWRITE_FONT_WEIGHT_SEMI_BOLD,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING,
    DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER, DWRITE_WORD_WRAPPING_NO_WRAP,
};
use windows::Win32::Graphics::Dwm::{
    DwmExtendFrameIntoClientArea, DwmSetWindowAttribute, DWMSBT_TRANSIENTWINDOW,
    DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DWMWINDOWATTRIBUTE,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    BeginPaint, EndPaint, GetMonitorInfoW, InvalidateRect, MonitorFromPoint, MONITORINFO,
    MONITOR_DEFAULTTONEAREST, PAINTSTRUCT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::MARGINS;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_ESCAPE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetCursorPos, GetForegroundWindow,
    GetWindowLongPtrW, GetWindowRect, IsWindow, KillTimer, LoadCursorW, PostMessageW,
    RegisterClassExW, SetCursor, SetForegroundWindow, SetTimer, SetWindowLongPtrW, ShowWindow,
    CS_HREDRAW, CS_VREDRAW, GWLP_USERDATA, HTCLIENT, IDC_ARROW, IDC_HAND, SW_SHOW, WA_INACTIVE,
    WM_ACTIVATE, WM_COMMAND, WM_DESTROY, WM_ERASEBKGND, WM_KEYDOWN, WM_KILLFOCUS, WM_LBUTTONUP,
    WM_MOUSEMOVE, WM_PAINT, WM_SETCURSOR, WM_TIMER, WNDCLASSEXW, WS_CLIPCHILDREN,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};
use windows_numerics::Vector2;

const WM_MOUSELEAVE: u32 = 0x02A3;
const DWMWA_USE_IMMERSIVE_DARK_MODE: DWMWINDOWATTRIBUTE = DWMWINDOWATTRIBUTE(20);

const POPUP_W: f32 = 252.0;
const POPUP_H: f32 = 228.0;

static CLASS_REGISTERED: AtomicBool = AtomicBool::new(false);
const POPUP_TIMER_ID: usize = 1;

thread_local! {
    static ACTIVE_POPUP: RefCell<Option<HWND>> = const { RefCell::new(None) };
    // When the popup last closed. Clicking the tray icon while the popup is
    // open first deactivates (and thus closes) it on mouse-down; the
    // WM_RBUTTONUP that follows would immediately reopen it. Suppressing a
    // show within a short window after a close gives toggle semantics.
    static LAST_CLOSED_AT: RefCell<Option<Instant>> = const { RefCell::new(None) };
}

#[derive(Clone, Debug)]
pub struct TrayPopupInfo {
    pub main_hwnd: HWND,
    pub title: String,
    pub artist: String,
    pub playing: bool,
    pub is_light: bool,
    pub accent_rgb: [f32; 3],
    pub cmd_show: usize,
    pub cmd_toggle: usize,
    pub cmd_next: usize,
    pub cmd_prev: usize,
    pub cmd_quit: usize,
}

#[derive(Clone, Copy)]
struct HitItem {
    rect: D2D_RECT_F,
    cmd: usize,
    close_after: bool,
}

struct PopupCtx {
    info: TrayPopupInfo,
    opened_at: Instant,
    dpr: f32,
    mx: f32,
    my: f32,
    tracking_leave: bool,
    hover_hand: bool,
    hover_idx: Option<usize>,
    d2d: ID2D1Factory,
    rt: ID2D1HwndRenderTarget,
    brush: ID2D1SolidColorBrush,
    dw: IDWriteFactory,
    fmt_title: IDWriteTextFormat,
    fmt_sub: IDWriteTextFormat,
    fmt_item: IDWriteTextFormat,
    hits: Vec<HitItem>,
    has_acrylic: bool,
}

fn rgba(r: f32, g: f32, b: f32, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r, g, b, a }
}

fn hex(h: u32, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: ((h >> 16) & 0xff) as f32 / 255.0,
        g: ((h >> 8) & 0xff) as f32 / 255.0,
        b: (h & 0xff) as f32 / 255.0,
        a,
    }
}

fn pt_in(r: D2D_RECT_F, x: f32, y: f32) -> bool {
    x >= r.left && x <= r.right && y >= r.top && y <= r.bottom
}

fn make_fmt(dw: &IDWriteFactory, size: f32, bold: bool, semi: bool) -> Option<IDWriteTextFormat> {
    let weight = if bold {
        DWRITE_FONT_WEIGHT_BOLD
    } else if semi {
        DWRITE_FONT_WEIGHT_SEMI_BOLD
    } else {
        DWRITE_FONT_WEIGHT_MEDIUM
    };
    let fmt = unsafe {
        dw.CreateTextFormat(
            w!("Microsoft JhengHei UI"),
            None,
            weight,
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            size,
            w!("zh-TW"),
        )
        .or_else(|_| {
            dw.CreateTextFormat(
                w!("Segoe UI"),
                None,
                DWRITE_FONT_WEIGHT_REGULAR,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                w!("en-US"),
            )
        })
        .ok()?
    };
    unsafe {
        let _ = fmt.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING);
        let _ = fmt.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        let _ = fmt.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
        if let Ok(sign) = dw.CreateEllipsisTrimmingSign(&fmt) {
            let trim = DWRITE_TRIMMING {
                granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                delimiter: 0,
                delimiterCount: 0,
            };
            let _ = fmt.SetTrimming(&trim, &sign);
        }
    }
    Some(fmt)
}

fn draw_text(
    rt: &ID2D1HwndRenderTarget,
    brush: &ID2D1SolidColorBrush,
    fmt: &IDWriteTextFormat,
    text: &str,
    rect: D2D_RECT_F,
    color: D2D1_COLOR_F,
) {
    let wide: Vec<u16> = text.encode_utf16().collect();
    unsafe {
        brush.SetColor(&color);
        rt.DrawText(&wide, fmt, &rect, brush, D2D1_DRAW_TEXT_OPTIONS_CLIP, Default::default());
    }
}

fn fill_rr(
    rt: &ID2D1HwndRenderTarget,
    brush: &ID2D1SolidColorBrush,
    rect: D2D_RECT_F,
    r: f32,
    color: D2D1_COLOR_F,
) {
    unsafe {
        brush.SetColor(&color);
        rt.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect,
                radiusX: r,
                radiusY: r,
            },
            brush,
        );
    }
}

fn stroke_rr(
    rt: &ID2D1HwndRenderTarget,
    brush: &ID2D1SolidColorBrush,
    rect: D2D_RECT_F,
    r: f32,
    color: D2D1_COLOR_F,
    w: f32,
) {
    unsafe {
        brush.SetColor(&color);
        rt.DrawRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect,
                radiusX: r,
                radiusY: r,
            },
            brush,
            w,
            None,
        );
    }
}

fn draw_triangle(
    d2d: &ID2D1Factory,
    rt: &ID2D1HwndRenderTarget,
    brush: &ID2D1SolidColorBrush,
    p0: (f32, f32),
    p1: (f32, f32),
    p2: (f32, f32),
    color: D2D1_COLOR_F,
) {
    unsafe {
        if let Ok(geo) = d2d.CreatePathGeometry() {
            if let Ok(sink) = geo.Open() {
                sink.BeginFigure(
                    Vector2 { X: p0.0, Y: p0.1 },
                    windows::Win32::Graphics::Direct2D::Common::D2D1_FIGURE_BEGIN_FILLED,
                );
                sink.AddLine(Vector2 { X: p1.0, Y: p1.1 });
                sink.AddLine(Vector2 { X: p2.0, Y: p2.1 });
                sink.EndFigure(
                    windows::Win32::Graphics::Direct2D::Common::D2D1_FIGURE_END_CLOSED,
                );
                let _ = sink.Close();
                brush.SetColor(&color);
                rt.FillGeometry(&geo, brush, None);
            }
        }
    }
}

fn render_popup(ctx: &mut PopupCtx) {
    ctx.hits.clear();
    let light = ctx.info.is_light;
    let [ar, ag, ab] = ctx.info.accent_rgb;
    let accent = rgba(ar, ag, ab, 1.0);
    let accent_soft = rgba(ar, ag, ab, if light { 0.18 } else { 0.28 });
    let text_pri = if light { hex(0x11141c, 0.96) } else { hex(0xf5f5f7, 0.98) };
    let text_sec = if light { hex(0x475569, 0.85) } else { hex(0xa1a1aa, 0.90) };
    let hover_bg = if light { hex(0x0f172a, 0.08) } else { hex(0xffffff, 0.11) };
    let pill_bg = if light { hex(0x0f172a, 0.05) } else { hex(0xffffff, 0.07) };
    let divider_c = if light { hex(0x0f172a, 0.10) } else { hex(0xffffff, 0.11) };
    let danger_c = hex(0xfb7185, 0.98);
    let danger_bg = hex(0xf43f5e, if light { 0.14 } else { 0.22 });

    unsafe {
        ctx.rt.BeginDraw();
        // Transparent clear so Windows 11 DWM Acrylic frosted glass shines cleanly behind!
        ctx.rt.Clear(Some(&rgba(0.0, 0.0, 0.0, 0.0)));
    }

    let veil_alpha = if ctx.has_acrylic { 0.34 } else { 0.96 };
    let veil = if light {
        hex(0xf8faff, veil_alpha)
    } else {
        hex(0x0d0f17, veil_alpha)
    };
    fill_rr(
        &ctx.rt,
        &ctx.brush,
        D2D_RECT_F {
            left: 0.0,
            top: 0.0,
            right: POPUP_W,
            bottom: POPUP_H,
        },
        0.0,
        veil,
    );

    // ---- 1. Now Playing Header ----
    let dot_col = if ctx.info.playing { accent } else { text_sec };
    unsafe {
        ctx.brush.SetColor(&dot_col);
        ctx.rt.FillEllipse(
            &D2D1_ELLIPSE {
                point: Vector2 { X: 22.0, Y: 28.0 },
                radiusX: 4.5,
                radiusY: 4.5,
            },
            &ctx.brush,
        );
    }
    let title = if ctx.info.title.trim().is_empty() {
        "Nyx Music"
    } else {
        ctx.info.title.as_str()
    };
    let sub = if ctx.info.artist.trim().is_empty() {
        if ctx.info.playing { "正在播放" } else { "尚未播放" }
    } else {
        ctx.info.artist.as_str()
    };
    draw_text(
        &ctx.rt,
        &ctx.brush,
        &ctx.fmt_title,
        title,
        D2D_RECT_F {
            left: 34.0,
            top: 10.0,
            right: POPUP_W - 14.0,
            bottom: 30.0,
        },
        text_pri,
    );
    draw_text(
        &ctx.rt,
        &ctx.brush,
        &ctx.fmt_sub,
        sub,
        D2D_RECT_F {
            left: 34.0,
            top: 30.0,
            right: POPUP_W - 14.0,
            bottom: 47.0,
        },
        text_sec,
    );

    // ---- 2. Inline Frosted Transport Bar (Prev / Play-Pause / Next) ----
    let bar_y = 56.0;
    let bar_h = 38.0;
    let gap = 8.0;
    let bw = (POPUP_W - 24.0 - gap * 2.0) / 3.0;
    let r_prev = D2D_RECT_F {
        left: 12.0,
        top: bar_y,
        right: 12.0 + bw,
        bottom: bar_y + bar_h,
    };
    let r_play = D2D_RECT_F {
        left: r_prev.right + gap,
        top: bar_y,
        right: r_prev.right + gap + bw,
        bottom: bar_y + bar_h,
    };
    let r_next = D2D_RECT_F {
        left: r_play.right + gap,
        top: bar_y,
        right: POPUP_W - 12.0,
        bottom: bar_y + bar_h,
    };

    // Prev button
    let h_prev = pt_in(r_prev, ctx.mx, ctx.my);
    fill_rr(&ctx.rt, &ctx.brush, r_prev, 10.0, if h_prev { hover_bg } else { pill_bg });
    stroke_rr(&ctx.rt, &ctx.brush, r_prev, 10.0, divider_c, 0.8);
    let pcx = (r_prev.left + r_prev.right) * 0.5;
    let pcy = (r_prev.top + r_prev.bottom) * 0.5;
    draw_triangle(&ctx.d2d, &ctx.rt, &ctx.brush, (pcx - 5.0, pcy), (pcx + 4.0, pcy - 5.5), (pcx + 4.0, pcy + 5.5), text_pri);
    fill_rr(
        &ctx.rt,
        &ctx.brush,
        D2D_RECT_F { left: pcx - 7.5, top: pcy - 5.5, right: pcx - 5.3, bottom: pcy + 5.5 },
        1.0,
        text_pri,
    );
    ctx.hits.push(HitItem { rect: r_prev, cmd: ctx.info.cmd_prev, close_after: false });

    // Play/Pause button (accent tinted!)
    let h_play = pt_in(r_play, ctx.mx, ctx.my);
    fill_rr(
        &ctx.rt,
        &ctx.brush,
        r_play,
        10.0,
        if h_play { rgba(ar, ag, ab, if light { 0.28 } else { 0.40 }) } else { accent_soft },
    );
    stroke_rr(&ctx.rt, &ctx.brush, r_play, 10.0, rgba(ar, ag, ab, 0.52), 1.0);
    let mcx = (r_play.left + r_play.right) * 0.5;
    let mcy = (r_play.top + r_play.bottom) * 0.5;
    if ctx.info.playing {
        fill_rr(&ctx.rt, &ctx.brush, D2D_RECT_F { left: mcx - 5.0, top: mcy - 6.0, right: mcx - 1.8, bottom: mcy + 6.0 }, 1.2, text_pri);
        fill_rr(&ctx.rt, &ctx.brush, D2D_RECT_F { left: mcx + 1.8, top: mcy - 6.0, right: mcx + 5.0, bottom: mcy + 6.0 }, 1.2, text_pri);
    } else {
        draw_triangle(&ctx.d2d, &ctx.rt, &ctx.brush, (mcx - 4.0, mcy - 6.5), (mcx + 6.5, mcy), (mcx - 4.0, mcy + 6.5), text_pri);
    }
    ctx.hits.push(HitItem { rect: r_play, cmd: ctx.info.cmd_toggle, close_after: false });

    // Next button
    let h_next = pt_in(r_next, ctx.mx, ctx.my);
    fill_rr(&ctx.rt, &ctx.brush, r_next, 10.0, if h_next { hover_bg } else { pill_bg });
    stroke_rr(&ctx.rt, &ctx.brush, r_next, 10.0, divider_c, 0.8);
    let ncx = (r_next.left + r_next.right) * 0.5;
    let ncy = (r_next.top + r_next.bottom) * 0.5;
    draw_triangle(&ctx.d2d, &ctx.rt, &ctx.brush, (ncx + 5.0, ncy), (ncx - 4.0, ncy - 5.5), (ncx - 4.0, ncy + 5.5), text_pri);
    fill_rr(
        &ctx.rt,
        &ctx.brush,
        D2D_RECT_F { left: ncx + 5.3, top: ncy - 5.5, right: ncx + 7.5, bottom: ncy + 5.5 },
        1.0,
        text_pri,
    );
    ctx.hits.push(HitItem { rect: r_next, cmd: ctx.info.cmd_next, close_after: false });

    // Divider 1
    fill_rr(
        &ctx.rt,
        &ctx.brush,
        D2D_RECT_F { left: 14.0, top: 103.0, right: POPUP_W - 14.0, bottom: 104.0 },
        0.5,
        divider_c,
    );

    // ---- 3. Sleek Menu Rows ----
    let row_show = D2D_RECT_F { left: 8.0, top: 111.0, right: POPUP_W - 8.0, bottom: 145.0 };
    let row_tog = D2D_RECT_F { left: 8.0, top: 147.0, right: POPUP_W - 8.0, bottom: 181.0 };
    let row_quit = D2D_RECT_F { left: 8.0, top: 189.0, right: POPUP_W - 8.0, bottom: 221.0 };

    // Row 1: 顯示 Nyx
    if pt_in(row_show, ctx.mx, ctx.my) {
        fill_rr(&ctx.rt, &ctx.brush, row_show, 8.0, hover_bg);
    }
    stroke_rr(
        &ctx.rt,
        &ctx.brush,
        D2D_RECT_F { left: 20.0, top: 122.0, right: 32.0, bottom: 134.0 },
        2.5,
        accent,
        1.5,
    );
    draw_text(
        &ctx.rt,
        &ctx.brush,
        &ctx.fmt_item,
        "顯示 Nyx 主視窗",
        D2D_RECT_F { left: 42.0, top: row_show.top, right: row_show.right - 10.0, bottom: row_show.bottom },
        text_pri,
    );
    ctx.hits.push(HitItem { rect: row_show, cmd: ctx.info.cmd_show, close_after: true });

    // Row 2: 暫停 / 繼續播放
    if pt_in(row_tog, ctx.mx, ctx.my) {
        fill_rr(&ctx.rt, &ctx.brush, row_tog, 8.0, hover_bg);
    }
    if ctx.info.playing {
        fill_rr(&ctx.rt, &ctx.brush, D2D_RECT_F { left: 22.0, top: 159.0, right: 24.8, bottom: 169.0 }, 1.0, text_sec);
        fill_rr(&ctx.rt, &ctx.brush, D2D_RECT_F { left: 27.2, top: 159.0, right: 30.0, bottom: 169.0 }, 1.0, text_sec);
    } else {
        draw_triangle(&ctx.d2d, &ctx.rt, &ctx.brush, (22.5, 158.5), (31.0, 164.0), (22.5, 169.5), text_sec);
    }
    draw_text(
        &ctx.rt,
        &ctx.brush,
        &ctx.fmt_item,
        if ctx.info.playing { "暫停播放" } else { "繼續播放" },
        D2D_RECT_F { left: 42.0, top: row_tog.top, right: row_tog.right - 10.0, bottom: row_tog.bottom },
        text_pri,
    );
    ctx.hits.push(HitItem { rect: row_tog, cmd: ctx.info.cmd_toggle, close_after: true });

    // Divider 2
    fill_rr(
        &ctx.rt,
        &ctx.brush,
        D2D_RECT_F { left: 14.0, top: 184.0, right: POPUP_W - 14.0, bottom: 185.0 },
        0.5,
        divider_c,
    );

    // Row 3: 完全結束 Nyx
    let h_quit = pt_in(row_quit, ctx.mx, ctx.my);
    if h_quit {
        fill_rr(&ctx.rt, &ctx.brush, row_quit, 8.0, danger_bg);
    }
    let qc = if h_quit { danger_c } else { text_sec };
    unsafe {
        ctx.brush.SetColor(&qc);
        ctx.rt.DrawLine(
            Vector2 { X: 22.0, Y: 201.0 },
            Vector2 { X: 30.0, Y: 209.0 },
            &ctx.brush,
            1.6,
            None,
        );
        ctx.rt.DrawLine(
            Vector2 { X: 30.0, Y: 201.0 },
            Vector2 { X: 22.0, Y: 209.0 },
            &ctx.brush,
            1.6,
            None,
        );
    }
    draw_text(
        &ctx.rt,
        &ctx.brush,
        &ctx.fmt_item,
        "完全結束 Nyx",
        D2D_RECT_F { left: 42.0, top: row_quit.top, right: row_quit.right - 10.0, bottom: row_quit.bottom },
        if h_quit { danger_c } else { text_pri },
    );
    ctx.hits.push(HitItem { rect: row_quit, cmd: ctx.info.cmd_quit, close_after: true });

    unsafe {
        let _ = ctx.rt.EndDraw(None, None);
    }
}

unsafe extern "system" fn popup_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut PopupCtx;
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let _ = BeginPaint(hwnd, &mut ps);
            if !ptr.is_null() {
                render_popup(&mut *ptr);
            }
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            if !ptr.is_null() {
                let ctx = &mut *ptr;
                if !ctx.tracking_leave {
                    let mut tme = TRACKMOUSEEVENT {
                        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    if TrackMouseEvent(&mut tme).is_ok() {
                        ctx.tracking_leave = true;
                    }
                }
                ctx.mx = ((lparam.0 & 0xffff) as i16 as f32) / ctx.dpr;
                ctx.my = (((lparam.0 >> 16) & 0xffff) as i16 as f32) / ctx.dpr;
                // Only repaint when the hovered item actually changes;
                // invalidating on every mouse-move repainted the whole
                // popup at mouse polling rate.
                let new_hover = ctx.hits.iter().position(|h| pt_in(h.rect, ctx.mx, ctx.my));
                if new_hover != ctx.hover_idx {
                    ctx.hover_idx = new_hover;
                    ctx.hover_hand = new_hover.is_some();
                    let _ = InvalidateRect(Some(hwnd), None, false);
                }
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            if !ptr.is_null() {
                let ctx = &mut *ptr;
                ctx.tracking_leave = false;
                ctx.mx = -100.0;
                ctx.my = -100.0;
                ctx.hover_hand = false;
                if ctx.hover_idx.take().is_some() {
                    let _ = InvalidateRect(Some(hwnd), None, false);
                }
            }
            LRESULT(0)
        }
        WM_SETCURSOR => {
            if !ptr.is_null() && (lparam.0 & 0xffff) as u32 == HTCLIENT {
                let ctx = &*ptr;
                let id = if ctx.hover_hand { IDC_HAND } else { IDC_ARROW };
                if let Ok(cur) = LoadCursorW(None, id) {
                    SetCursor(Some(cur));
                }
                return LRESULT(1);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_LBUTTONUP => {
            if !ptr.is_null() {
                let ctx = &mut *ptr;
                let x = ((lparam.0 & 0xffff) as i16 as f32) / ctx.dpr;
                let y = (((lparam.0 >> 16) & 0xffff) as i16 as f32) / ctx.dpr;
                if let Some(hit) = ctx.hits.iter().find(|h| pt_in(h.rect, x, y)).copied() {
                    let main_hwnd = ctx.info.main_hwnd;
                    let posted =
                        PostMessageW(Some(main_hwnd), WM_COMMAND, WPARAM(hit.cmd), LPARAM(0));
                    if posted.is_err() {
                        // Command never reached the main window: keep the
                        // popup open and do not flip the optimistic
                        // play/pause state, so the UI does not lie.
                        let _ = InvalidateRect(Some(hwnd), None, false);
                        return LRESULT(0);
                    }
                    if hit.cmd == ctx.info.cmd_toggle {
                        ctx.info.playing = !ctx.info.playing;
                    }
                    if hit.close_after {
                        let _ = DestroyWindow(hwnd);
                    } else {
                        let _ = InvalidateRect(Some(hwnd), None, false);
                    }
                }
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            if (wparam.0 as u16) == VK_ESCAPE.0 {
                let _ = DestroyWindow(hwnd);
                return LRESULT(0);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_KILLFOCUS => {
            let allow_close = ptr.is_null()
                || (&*ptr).opened_at.elapsed() > Duration::from_millis(180);
            if allow_close {
                let _ = DestroyWindow(hwnd);
            }
            LRESULT(0)
        }
        WM_TIMER => {
            // Safety net against a topmost popup that never got activation
            // (SetForegroundWindow can fail), in which case WM_ACTIVATE /
            // WM_KILLFOCUS may never fire and it would stick forever.
            // Close once it is neither foreground nor under the cursor.
            if wparam.0 == POPUP_TIMER_ID && !ptr.is_null() {
                let opened_long_enough =
                    (&*ptr).opened_at.elapsed() > Duration::from_millis(400);
                if opened_long_enough && GetForegroundWindow() != hwnd {
                    let mut pt = POINT::default();
                    let mut rect = RECT::default();
                    let cursor_inside = GetCursorPos(&mut pt).is_ok()
                        && GetWindowRect(hwnd, &mut rect).is_ok()
                        && pt.x >= rect.left
                        && pt.x < rect.right
                        && pt.y >= rect.top
                        && pt.y < rect.bottom;
                    if !cursor_inside {
                        let _ = DestroyWindow(hwnd);
                    }
                }
            }
            LRESULT(0)
        }
        WM_ACTIVATE => {
            if (wparam.0 & 0xffff) as u32 == WA_INACTIVE {
                let allow_close = if ptr.is_null() {
                    true
                } else {
                    (&*ptr).opened_at.elapsed() > Duration::from_millis(180)
                };
                if allow_close {
                    let _ = DestroyWindow(hwnd);
                }
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            let _ = KillTimer(Some(hwnd), POPUP_TIMER_ID);
            LAST_CLOSED_AT.with(|cell| {
                *cell.borrow_mut() = Some(Instant::now());
            });
            ACTIVE_POPUP.with(|cell| {
                let mut g = cell.borrow_mut();
                if *g == Some(hwnd) {
                    *g = None;
                }
            });
            if !ptr.is_null() {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                let _ = Box::from_raw(ptr);
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

pub fn close_tray_popup() {
    // Take the handle and end the borrow BEFORE DestroyWindow: destroying
    // synchronously sends WM_DESTROY, whose handler borrow_mut()s
    // ACTIVE_POPUP again. Holding the RefMut across the call panicked
    // (BorrowMutError) inside the wndproc and aborted the process.
    let handle = ACTIVE_POPUP.with(|cell| cell.borrow_mut().take());
    if let Some(h) = handle {
        unsafe {
            if IsWindow(Some(h)).as_bool() {
                let _ = DestroyWindow(h);
            }
        }
    }
}

pub fn show_tray_popup(info: TrayPopupInfo) {
    // Toggle semantics: invoking show while the popup is open closes it.
    let already_open = ACTIVE_POPUP.with(|cell| match *cell.borrow() {
        Some(h) => unsafe { IsWindow(Some(h)).as_bool() },
        None => false,
    });
    if already_open {
        close_tray_popup();
        return;
    }
    // The tray click that closed the popup via deactivation delivers its
    // WM_RBUTTONUP right after; do not treat that as a fresh open request.
    let just_closed = LAST_CLOSED_AT.with(|cell| {
        cell.borrow()
            .map(|t| t.elapsed() < Duration::from_millis(250))
            .unwrap_or(false)
    });
    if just_closed {
        return;
    }

    let Ok(hinstance) = (unsafe { GetModuleHandleW(None) }) else {
        return;
    };
    let class_name = w!("NyxTrayPopupClass");
    if !CLASS_REGISTERED.load(Ordering::Relaxed) {
        let cursor = unsafe { LoadCursorW(None, IDC_ARROW).ok() };
        let wc = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(popup_wnd_proc),
            hInstance: hinstance.into(),
            hCursor: cursor.unwrap_or_default(),
            lpszClassName: class_name,
            ..Default::default()
        };
        let atom = unsafe { RegisterClassExW(&wc) };
        if atom == 0 {
            // Already-registered (e.g. after a previous attempt) is fine;
            // any other failure means CreateWindowExW would fail too, so
            // bail out instead of silently proceeding. Not latching the
            // flag lets a later show retry registration.
            let already = unsafe { GetLastError() } == ERROR_CLASS_ALREADY_EXISTS;
            if !already {
                return;
            }
        }
        CLASS_REGISTERED.store(true, Ordering::Relaxed);
    }

    let mut pt = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut pt);
    }
    let mon = unsafe { MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST) };
    let mut dpi_x = 96u32;
    let mut dpi_y = 96u32;
    let dpi = unsafe {
        if windows::Win32::UI::HiDpi::GetDpiForMonitor(
            mon,
            windows::Win32::UI::HiDpi::MDT_EFFECTIVE_DPI,
            &mut dpi_x,
            &mut dpi_y,
        )
        .is_ok()
            && dpi_x >= 48
        {
            dpi_x
        } else {
            96
        }
    };
    let dpr = if dpi >= 48 { dpi as f32 / 96.0 } else { 1.0 };
    let px_w = (POPUP_W * dpr).round() as i32;
    let px_h = (POPUP_H * dpr).round() as i32;
    let mut mi = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let have_work = unsafe { GetMonitorInfoW(mon, &mut mi).as_bool() };
    let work = if have_work && mi.rcWork.right > mi.rcWork.left && mi.rcWork.bottom > mi.rcWork.top
    {
        mi.rcWork
    } else {
        // No usable monitor info: fall back to a generous box around the
        // cursor so the clamp below cannot push the popup off-screen.
        RECT {
            left: pt.x - 4096,
            top: pt.y - 4096,
            right: pt.x + 4096,
            bottom: pt.y + 4096,
        }
    };
    let pad = (10.0 * dpr).round() as i32;
    // Prefer above the cursor (tray is usually at the bottom); flip below
    // when there is no room, then clamp fully inside the work area. The
    // clamp bounds are ordered so a work area smaller than the popup
    // pins it to the top-left instead of producing an inverted range.
    let mut y = pt.y - px_h - pad;
    if y < work.top + pad {
        y = pt.y + pad;
    }
    let x = (pt.x - px_w / 2).clamp(
        work.left + pad,
        (work.right - px_w - pad).max(work.left + pad),
    );
    let y = y.clamp(
        work.top + pad,
        (work.bottom - px_h - pad).max(work.top + pad),
    );

    let Ok(hwnd) = (unsafe {
        CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            class_name,
            w!("Nyx Tray Menu"),
            WS_POPUP | WS_CLIPCHILDREN,
            x,
            y,
            px_w,
            px_h,
            None,
            None,
            Some(hinstance.into()),
            None,
        )
    }) else {
        return;
    };

    let has_acrylic = unsafe {
        let margins = MARGINS {
            cxLeftWidth: -1,
            cxRightWidth: -1,
            cyTopHeight: -1,
            cyBottomHeight: -1,
        };
        let _ = DwmExtendFrameIntoClientArea(hwnd, &margins);
        let dark: i32 = if info.is_light { 0 } else { 1 };
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &dark as *const _ as *const std::ffi::c_void,
            size_of::<i32>() as u32,
        );
        let corner = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &corner as *const _ as *const std::ffi::c_void,
            size_of::<windows::Win32::Graphics::Dwm::DWM_WINDOW_CORNER_PREFERENCE>() as u32,
        );
        let backdrop = DWMSBT_TRANSIENTWINDOW;
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_SYSTEMBACKDROP_TYPE,
            &backdrop as *const _ as *const std::ffi::c_void,
            size_of::<windows::Win32::Graphics::Dwm::DWM_SYSTEMBACKDROP_TYPE>() as u32,
        )
        .is_ok()
    };

    let Ok(d2d): windows::core::Result<ID2D1Factory> =
        (unsafe { D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None) })
    else {
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
        return;
    };
    let rt_props = D2D1_RENDER_TARGET_PROPERTIES {
        r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
        pixelFormat: D2D1_PIXEL_FORMAT {
            format: DXGI_FORMAT_B8G8R8A8_UNORM,
            alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
        },
        dpiX: 96.0 * dpr,
        dpiY: 96.0 * dpr,
        ..Default::default()
    };
    let hwnd_props = D2D1_HWND_RENDER_TARGET_PROPERTIES {
        hwnd,
        pixelSize: D2D_SIZE_U {
            width: px_w.max(1) as u32,
            height: px_h.max(1) as u32,
        },
        presentOptions: D2D1_PRESENT_OPTIONS_NONE,
    };
    let rt = unsafe {
        d2d.CreateHwndRenderTarget(&rt_props, &hwnd_props).or_else(|_| {
            let mut fallback = rt_props;
            fallback.pixelFormat.alphaMode =
                windows::Win32::Graphics::Direct2D::Common::D2D1_ALPHA_MODE_IGNORE;
            d2d.CreateHwndRenderTarget(&fallback, &hwnd_props)
        })
    };
    let Ok(rt) = rt else {
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
        return;
    };
    let Ok(brush) = (unsafe { rt.CreateSolidColorBrush(&rgba(1.0, 1.0, 1.0, 1.0), None) }) else {
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
        return;
    };
    let Ok(dw): windows::core::Result<IDWriteFactory> =
        (unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED) })
    else {
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
        return;
    };

    let (Some(fmt_title), Some(fmt_sub), Some(fmt_item)) = (
        make_fmt(&dw, 13.0, true, false),
        make_fmt(&dw, 11.5, false, false),
        make_fmt(&dw, 12.5, false, true),
    ) else {
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
        return;
    };

    let ctx = Box::new(PopupCtx {
        info,
        opened_at: Instant::now(),
        dpr,
        mx: -100.0,
        my: -100.0,
        tracking_leave: false,
        hover_hand: false,
        hover_idx: None,
        d2d,
        rt,
        brush,
        dw,
        fmt_title,
        fmt_sub,
        fmt_item,
        hits: Vec::with_capacity(8),
        has_acrylic,
    });
    let raw = Box::into_raw(ctx);
    unsafe {
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, raw as isize);
    }
    ACTIVE_POPUP.with(|cell| {
        *cell.borrow_mut() = Some(hwnd);
    });

    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);
        // Periodic check that closes a popup which never became foreground
        // (see WM_TIMER); killed in WM_DESTROY.
        let _ = SetTimer(Some(hwnd), POPUP_TIMER_ID, 500, None);
        let _ = InvalidateRect(Some(hwnd), None, false);
    }
}
