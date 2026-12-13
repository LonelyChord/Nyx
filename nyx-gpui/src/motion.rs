// Continuity Motion Engine for Nyx GPUI (240Hz-ready, frame-rate independent).
// Replicates mainline Nyx & Zachary Zhang's Continuity spec:
// - Exact analytic cubic-bezier solvers:
//     NYX_SPRING       = cubic-bezier(0.32, 0.72, 0.0, 1.0)
//     NYX_PILL_SPRING  = cubic-bezier(0.28, 1.12, 0.36, 1.0)
// - Interruptible time-based `AnimTrack` (seamless mid-flight reversal)
// - Pixel-exact `Bounds<Pixels>` measurement via zero-cost `gpui::canvas` probes for 1:1 FLIP morphs

#![allow(dead_code)]

use gpui::{canvas, point, px, size, Bounds, IntoElement, Pixels, Styled};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Instant;

pub type RectSlot = Rc<Cell<Option<Bounds<Pixels>>>>;
pub type RectMap = Rc<RefCell<HashMap<String, Bounds<Pixels>>>>;

pub fn new_rect_slot() -> RectSlot {
    Rc::new(Cell::new(None))
}

pub fn new_rect_map() -> RectMap {
    Rc::new(RefCell::new(HashMap::new()))
}

/// Zero-overhead invisible probe that records its parent's exact window-space `Bounds<Pixels>`.
pub fn bounds_probe(slot: &RectSlot) -> impl IntoElement {
    let slot = slot.clone();
    canvas(
        move |bounds, _, _| {
            if bounds.size.width > px(1.0) && bounds.size.height > px(1.0) {
                slot.set(Some(bounds));
            }
        },
        |_, _, _, _| {},
    )
    .absolute()
    .inset_0()
}

/// Zero-overhead invisible probe that records a keyed card's window-space `Bounds<Pixels>`.
pub fn keyed_bounds_probe(map: &RectMap, key: String) -> impl IntoElement {
    let map = map.clone();
    canvas(
        move |bounds, _, _| {
            if bounds.size.width > px(1.0) && bounds.size.height > px(1.0) {
                map.borrow_mut().insert(key, bounds);
            }
        },
        |_, _, _, _| {},
    )
    .absolute()
    .inset_0()
}

#[inline]
pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

#[inline]
pub fn lerp_clamped(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t.clamp(0.0, 1.0)
}

#[inline]
pub fn lerp_bounds(from: Bounds<Pixels>, to: Bounds<Pixels>, t: f32) -> Bounds<Pixels> {
    let fx: f32 = from.origin.x.into();
    let fy: f32 = from.origin.y.into();
    let fw: f32 = from.size.width.into();
    let fh: f32 = from.size.height.into();
    let tx: f32 = to.origin.x.into();
    let ty: f32 = to.origin.y.into();
    let tw: f32 = to.size.width.into();
    let th: f32 = to.size.height.into();
    Bounds {
        origin: point(px(lerp(fx, tx, t)), px(lerp(fy, ty, t))),
        size: size(px(lerp(fw, tw, t).max(1.0)), px(lerp(fh, th, t).max(1.0))),
    }
}

/// Exact Newton-Raphson evaluator for CSS `cubic-bezier(x1, y1, x2, y2)`.
pub fn cubic_bezier(x1: f32, y1: f32, x2: f32, y2: f32, x: f32) -> f32 {
    if x <= 0.0 {
        return 0.0;
    }
    if x >= 1.0 {
        return 1.0;
    }
    let ax = 3.0 * x1 - 3.0 * x2 + 1.0;
    let bx = 3.0 * x2 - 6.0 * x1;
    let cx = 3.0 * x1;

    let ay = 3.0 * y1 - 3.0 * y2 + 1.0;
    let by = 3.0 * y2 - 6.0 * y1;
    let cy = 3.0 * y1;

    // Initial guess
    let mut u = x;
    for _ in 0..6 {
        let xu = ((ax * u + bx) * u + cx) * u - x;
        let dx = (3.0 * ax * u + 2.0 * bx) * u + cx;
        if dx.abs() < 1e-6 {
            break;
        }
        u = (u - xu / dx).clamp(0.0, 1.0);
    }
    ((ay * u + by) * u + cy) * u
}

/// Apple critically-damped continuity curve (`cubic-bezier(0.32, 0.72, 0, 1)`).
#[inline]
pub fn nyx_spring(t: f32) -> f32 {
    cubic_bezier(0.32, 0.72, 0.0, 1.0, t)
}

/// Fluid elastic pill glide (`cubic-bezier(0.28, 1.12, 0.36, 1)`).
#[inline]
pub fn nyx_pill_spring(t: f32) -> f32 {
    cubic_bezier(0.28, 1.12, 0.36, 1.0, t)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EaseKind {
    NyxSpring,
    PillSpring,
    EaseOut,
}

impl EaseKind {
    #[inline]
    pub fn eval(self, t: f32) -> f32 {
        let u = t.clamp(0.0, 1.0);
        match self {
            EaseKind::NyxSpring => nyx_spring(u),
            EaseKind::PillSpring => nyx_pill_spring(u),
            EaseKind::EaseOut => 1.0 - (1.0 - u).powi(3),
        }
    }
}

/// Interruptible, frame-rate-independent animation track.
#[derive(Clone, Copy, Debug)]
pub struct AnimTrack {
    pub from: f32,
    pub to: f32,
    pub started_at: Instant,
    pub duration_sec: f32,
    pub kind: EaseKind,
}

impl AnimTrack {
    pub fn settled(val: f32, now: Instant) -> Self {
        Self {
            from: val,
            to: val,
            started_at: now,
            duration_sec: 0.0,
            kind: EaseKind::NyxSpring,
        }
    }

    pub fn set_target(&mut self, target: f32, duration_sec: f32, kind: EaseKind, now: Instant) {
        let cur = self.sample(now);
        if (target - self.to).abs() < 1e-4 && self.is_active(now) {
            return;
        }
        if (cur - target).abs() < 1e-4 {
            self.from = target;
            self.to = target;
            self.duration_sec = 0.0;
            self.started_at = now;
            return;
        }
        self.from = cur;
        self.to = target;
        self.started_at = now;
        self.duration_sec = duration_sec.max(0.001);
        self.kind = kind;
    }

    #[inline]
    pub fn raw_t(&self, now: Instant) -> f32 {
        if self.duration_sec <= 0.0001 {
            return 1.0;
        }
        (now.saturating_duration_since(self.started_at).as_secs_f32() / self.duration_sec)
            .clamp(0.0, 1.0)
    }

    #[inline]
    pub fn sample(&self, now: Instant) -> f32 {
        let raw = self.raw_t(now);
        if raw >= 1.0 {
            return self.to;
        }
        lerp(self.from, self.to, self.kind.eval(raw))
    }

    #[inline]
    pub fn is_active(&self, now: Instant) -> bool {
        self.duration_sec > 0.0001
            && (self.to - self.from).abs() > 1e-4
            && now.saturating_duration_since(self.started_at).as_secs_f32() < self.duration_sec
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlightTarget {
    ImmersiveCover,
    DockCover,
    CinemaCover,
    DetailHero,
}

/// Active shared-element 1:1 FLIP artwork flight layer.
#[derive(Clone, Debug)]
pub struct ArtworkFlight {
    pub from_rect: Bounds<Pixels>,
    pub from_radius: f32,
    pub to_radius: f32,
    pub artwork_url: String,
    pub target: FlightTarget,
    pub track: AnimTrack,
}

// ---- AM-Light Second-Order Sub-Stepped Spring1D Physics (240Hz-native) ----

#[derive(Clone, Copy, Debug)]
pub struct SpringParams {
    pub mass: f32,
    pub stiffness: f32,
    pub damping: f32,
}

/// Velvety Apple Music / AM-Light lyric scroll physics.
pub const SPRING_LYRIC_SCROLL: SpringParams = SpringParams {
    mass: 1.0,
    stiffness: 92.0,
    damping: 16.0,
};

/// Crisp active-line focus illumination & scale morph.
pub const SPRING_LYRIC_FOCUS: SpringParams = SpringParams {
    mass: 1.0,
    stiffness: 115.0,
    damping: 18.8,
};

/// Optical focus-pull blur spring for inactive/hovered lyric lines.
pub const SPRING_LYRIC_BLUR: SpringParams = SpringParams {
    mass: 1.0,
    stiffness: 122.0,
    damping: 20.4,
};

/// Tactile button micro-compression on press (0.94 scale).
pub const SPRING_PRESS_IN: SpringParams = SpringParams {
    mass: 1.0,
    stiffness: 322.0,
    damping: 24.0,
};

/// Tactile button release recovery (1.0 scale).
pub const SPRING_PRESS_OUT: SpringParams = SpringParams {
    mass: 2.0,
    stiffness: 300.0,
    damping: 50.0,
};

/// Frame-rate-independent second-order damped harmonic oscillator (`m*x'' + c*x' + k*(x - target) = 0`),
/// integrated with <= 4ms semi-implicit Euler sub-steps so 60Hz, 144Hz, and 240Hz feel identical.
#[derive(Clone, Copy, Debug)]
pub struct Spring1D {
    pub pos: f32,
    pub vel: f32,
    pub target: f32,
}

impl Spring1D {
    pub fn settled(val: f32) -> Self {
        Self {
            pos: val,
            vel: 0.0,
            target: val,
        }
    }

    pub fn snap(&mut self, val: f32) {
        self.pos = val;
        self.vel = 0.0;
        self.target = val;
    }

    pub fn set_target(&mut self, target: f32) {
        self.target = target;
    }

    /// Advances the spring by `dt` seconds. Returns `true` if still in motion.
    pub fn step(&mut self, dt: f32, params: SpringParams, eps_pos: f32, eps_vel: f32) -> bool {
        if (self.pos - self.target).abs() <= eps_pos && self.vel.abs() <= eps_vel {
            self.pos = self.target;
            self.vel = 0.0;
            return false;
        }
        let mut remaining = dt.clamp(0.0, 0.064);
        let inv_m = 1.0 / params.mass.max(0.01);
        const MAX_SUBSTEP: f32 = 0.004;
        while remaining > 1e-6 {
            let h = remaining.min(MAX_SUBSTEP);
            let force = -params.stiffness * (self.pos - self.target) - params.damping * self.vel;
            self.vel += force * inv_m * h;
            self.pos += self.vel * h;
            remaining -= h;
        }
        if (self.pos - self.target).abs() <= eps_pos && self.vel.abs() <= eps_vel {
            self.pos = self.target;
            self.vel = 0.0;
            false
        } else {
            true
        }
    }
}
