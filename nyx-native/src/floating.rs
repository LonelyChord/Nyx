//! Window of the desktop lyrics: a caption over other programs, drawn with the main window's
//! graphics engine. What it shows is in `ui/caption.rs`.

use crate::desktop;
use crate::gpu::{GpuEngine, Surface};
use crate::pacing::{self, FrameClock};
use crate::state::AppState;
use crate::ui::caption::{self, Caption, CaptionButton};
use std::cell::Cell;
use std::time::{Duration, Instant};
use windows::core::w;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
use windows::Win32::UI::WindowsAndMessaging::*;

/// Shortest time between two frames. Unlike the main window, this one does not wait for the display.
const MIN_FRAME: Duration = Duration::from_micros(4_166);

/// What the pointer did, noted by the window procedure for the next `sync`.
#[derive(Default)]
struct Pointer {
    /// Distance from the window's corner to the pointer while the window is dragged.
    grip: Cell<Option<POINT>>,
    pressed: Cell<Option<CaptionButton>>,
    clicked: Cell<Option<CaptionButton>>,
    dropped: Cell<bool>,
    displays_changed: Cell<bool>,
}

struct Panel {
    hwnd: HWND,
    surface: Surface,
    pointer: Box<Pointer>,
    locked: bool,
    shown: Option<Caption>,
    changed_at: Option<Instant>,
    hover: f32,
}

impl Drop for Panel {
    fn drop(&mut self) {
        unsafe {
            SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, 0);
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

#[derive(Default)]
pub struct FloatingLyrics {
    panel: Option<Panel>,
    last_draw: Option<Instant>,
    clock: FrameClock,
    failed: bool,
}

unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let Some(pointer) = (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Pointer).as_ref() else {
        return DefWindowProcW(hwnd, msg, wp, lp);
    };
    match msg {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_LBUTTONDOWN => {
            let at = POINT { x: lp.0 as i16 as i32, y: (lp.0 >> 16) as i16 as i32 };
            let button = button_at(hwnd, at);
            pointer.pressed.set(button);
            pointer.grip.set(button.is_none().then_some(at));
            SetCapture(hwnd);
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let mut at = POINT::default();
            if let (Some(grip), Ok(())) = (pointer.grip.get(), GetCursorPos(&mut at)) {
                let flags = SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE;
                let _ = SetWindowPos(hwnd, None, at.x - grip.x, at.y - grip.y, 0, 0, flags);
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let at = POINT { x: lp.0 as i16 as i32, y: (lp.0 >> 16) as i16 as i32 };
            let pressed = pointer.pressed.take();
            pointer.clicked.set(pressed.filter(|_| button_at(hwnd, at) == pressed));
            // Ends a drag through WM_CAPTURECHANGED.
            let _ = ReleaseCapture();
            LRESULT(0)
        }
        WM_CAPTURECHANGED => {
            if pointer.grip.take().is_some() {
                pointer.dropped.set(true);
            }
            LRESULT(0)
        }
        WM_DISPLAYCHANGE | WM_DPICHANGED => {
            pointer.displays_changed.set(true);
            LRESULT(0)
        }
        WM_CLOSE => {
            pointer.clicked.set(Some(CaptionButton::Close));
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

/// Button under a point in client pixels.
fn button_at(hwnd: HWND, at: POINT) -> Option<CaptionButton> {
    let mut rc = RECT::default();
    unsafe { GetClientRect(hwnd, &mut rc) }.ok()?;
    let scale = desktop::window_scale(hwnd);
    let (x, y) = (at.x as f32 / scale, at.y as f32 / scale);
    let width = rc.right as f32 / scale;
    caption::buttons(width).into_iter().find(|(_, r)| r.contains(x, y)).map(|(b, _)| b)
}

fn pointer_over(hwnd: HWND) -> bool {
    let mut at = POINT::default();
    unsafe { GetCursorPos(&mut at).is_ok() && WindowFromPoint(at) == hwnd }
}

/// A locked window lets every click through to what is behind it.
fn set_click_through(hwnd: HWND, on: bool) {
    let style = WS_EX_LAYERED | WS_EX_TRANSPARENT;
    unsafe {
        let old = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let new = if on { old | style.0 as isize } else { old & !(style.0 as isize) };
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, new);
        if on {
            let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA);
        }
    }
}

impl Panel {
    fn open(gpu: &GpuEngine, rc: RECT) -> Option<Self> {
        unsafe {
            let module = GetModuleHandleW(None).ok()?;
            let class = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(window_proc),
                hInstance: module.into(),
                lpszClassName: w!("NyxDesktopLyrics"),
                hCursor: LoadCursorW(None, IDC_ARROW).ok()?,
                ..Default::default()
            };
            // Fails from the second time on, when the class is there already.
            RegisterClassExW(&class);
            let (w, h) = (rc.right - rc.left, rc.bottom - rc.top);
            let hwnd = CreateWindowExW(
                WS_EX_NOREDIRECTIONBITMAP | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
                class.lpszClassName,
                w!("Nyx 桌面歌詞"),
                WS_POPUP,
                rc.left,
                rc.top,
                w,
                h,
                None,
                None,
                Some(module.into()),
                None,
            )
            .ok()?;
            let scale = desktop::window_scale(hwnd);
            let Ok(surface) = gpu.create_surface(hwnd, w as u32, h as u32, scale) else {
                let _ = DestroyWindow(hwnd);
                return None;
            };
            let pointer = Box::<Pointer>::default();
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, &*pointer as *const Pointer as isize);
            Some(Self { hwnd, surface, pointer, locked: false, shown: None, changed_at: None, hover: 0.0 })
        }
    }

    fn rect(&self) -> RECT {
        let mut rc = RECT::default();
        unsafe {
            let _ = GetWindowRect(self.hwnd, &mut rc);
        }
        rc
    }

    /// Moves the window and gives it a new picture if its size or scale is another one.
    fn place(&mut self, gpu: &GpuEngine, rc: RECT) -> windows::core::Result<()> {
        let (w, h) = (rc.right - rc.left, rc.bottom - rc.top);
        unsafe {
            SetWindowPos(self.hwnd, None, rc.left, rc.top, w, h, SWP_NOZORDER | SWP_NOACTIVATE)?;
        }
        let scale = desktop::window_scale(self.hwnd);
        if !self.surface.fits(w as u32, h as u32, scale) {
            gpu.resize_surface(&mut self.surface, w as u32, h as u32, scale)?;
            self.shown = None;
        }
        Ok(())
    }
}

impl FloatingLyrics {
    /// The graphics engine was rebuilt, so pictures made with the old one are of no use.
    pub fn reset(&mut self) {
        self.panel = None;
        self.failed = false;
    }

    /// Time until `sync` has something to draw, apart from what the user does.
    pub fn next_draw_in(&self, state: &AppState, now: Instant) -> Duration {
        let Some(panel) = &self.panel else {
            return Duration::MAX;
        };
        let moving = panel.changed_at.is_some()
            || (panel.hover > 0.0 && panel.hover < 1.0)
            || panel.shown.as_ref().is_some_and(|c| c.is_sung_at(state));
        if moving {
            return self.clock.due_in(now);
        }
        caption::next_line_in(state)
    }

    /// Opens, closes, moves and redraws the window as the settings and the song require.
    /// Returns true when the main window has to be redrawn too.
    pub fn sync(&mut self, owner: HWND, gpu: &mut GpuEngine, state: &mut AppState) -> bool {
        let changed = self.follow_pointer(state);
        if !state.settings.desktop_lyrics || state.snap.now_playing.is_none() {
            self.reset();
            return changed;
        }
        if self.failed {
            return changed;
        }
        if self.update(owner, gpu, state).is_none() {
            // Tried again once the user switches it off and on, or the engine is rebuilt.
            self.panel = None;
            self.failed = true;
        }
        changed
    }

    fn follow_pointer(&mut self, state: &mut AppState) -> bool {
        let Some(panel) = &self.panel else {
            return false;
        };
        if panel.pointer.dropped.take() {
            let rc = panel.rect();
            state.settings.desktop_lyrics_pos = Some((rc.left, rc.top));
            state.save_settings();
            // Back into view, and to the scale of the monitor it is on now.
            panel.pointer.displays_changed.set(true);
        }
        match panel.pointer.clicked.take() {
            Some(CaptionButton::Close) => state.toggle_desktop_lyrics(),
            Some(CaptionButton::Lock) => state.toggle_desktop_lyrics_lock(),
            None => return false,
        }
        true
    }

    fn update(&mut self, owner: HWND, gpu: &mut GpuEngine, state: &AppState) -> Option<()> {
        let now = Instant::now();
        let place = || {
            let mut near = RECT::default();
            unsafe {
                let _ = GetWindowRect(owner, &mut near);
            }
            desktop::caption_rect(state.settings.desktop_lyrics_pos, near, caption::height(state))
        };
        let first = self.panel.is_none();
        if first {
            self.panel = Panel::open(gpu, place());
        }
        let panel = self.panel.as_mut()?;
        let height = (caption::height(state) * panel.surface.scale()).round() as i32;
        let rc = panel.rect();
        let resized = (rc.bottom - rc.top - height).abs() > 1;
        if panel.pointer.grip.get().is_none() && (panel.pointer.displays_changed.take() || resized) {
            panel.place(gpu, place()).ok()?;
        }
        if panel.locked != state.settings.desktop_lyrics_locked {
            panel.locked = !panel.locked;
            set_click_through(panel.hwnd, panel.locked);
        }

        let caption = Caption::of(state);
        let before = panel.shown.as_ref();
        if before != Some(&caption) {
            let new_text = before.is_some_and(|b| !b.same_text(&caption));
            if new_text && state.settings.anim_speed > 0.01 {
                panel.changed_at = Some(now);
            }
        } else {
            let hover_done = panel.hover == if pointer_over(panel.hwnd) { 1.0 } else { 0.0 };
            let moving = panel.changed_at.is_some() || caption.is_sung_at(state) || !hover_done;
            if !moving || !self.clock.due_in(now).is_zero() {
                return Some(());
            }
        }

        let dt = self.last_draw.map_or(0.0, |at| now.duration_since(at).as_secs_f32()).min(0.05);
        let step = dt / state.anim_dur(0.16);
        let over = pointer_over(panel.hwnd) || panel.pointer.grip.get().is_some();
        panel.hover = (panel.hover + if over { step } else { -step }).clamp(0.0, 1.0);
        let entered = panel
            .changed_at
            .map_or(1.0, |at| (now.duration_since(at).as_secs_f32() / state.anim_dur(0.24)).min(1.0));
        if entered >= 1.0 {
            panel.changed_at = None;
        }
        self.last_draw = Some(now);
        self.clock.drawn(now, pacing::interval(state.settings.frame_rate).max(MIN_FRAME));
        gpu.draw_on(&panel.surface, |gpu| caption::draw(gpu, state, &caption, entered, panel.hover));
        panel.shown = Some(caption);
        if first {
            unsafe {
                let _ = ShowWindow(panel.hwnd, SW_SHOWNOACTIVATE);
            }
        }
        Some(())
    }
}
