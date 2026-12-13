// AM-Light calibrated second-order sub-stepped Spring1D physics + Apple Continuity FLIP curves.
// Frame-rate independent up to 240Hz+ with <= 4ms semi-implicit Euler sub-steps.

#![allow(dead_code)]

use std::time::Instant;

#[derive(Clone, Copy, Debug, Default)]
pub struct RectF {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl RectF {
    #[inline]
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    #[inline]
    pub fn right(&self) -> f32 {
        self.x + self.w
    }

    #[inline]
    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }

    #[inline]
    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }

    #[inline]
    pub fn inset(&self, dx: f32, dy: f32) -> Self {
        Self {
            x: self.x + dx,
            y: self.y + dy,
            w: (self.w - dx * 2.0).max(0.0),
            h: (self.h - dy * 2.0).max(0.0),
        }
    }

    #[inline]
    pub fn lerp(a: Self, b: Self, t: f32) -> Self {
        Self {
            x: lerp(a.x, b.x, t),
            y: lerp(a.y, b.y, t),
            w: lerp(a.w, b.w, t).max(1.0),
            h: lerp(a.h, b.h, t).max(1.0),
        }
    }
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
pub fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0).max(1e-6)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Exact Newton-Raphson CSS `cubic-bezier(x1, y1, x2, y2)`.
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

#[inline]
pub fn nyx_spring(t: f32) -> f32 {
    cubic_bezier(0.32, 0.72, 0.0, 1.0, t)
}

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

// ---- AM-Light Second-Order Sub-Stepped Spring1D Physics ----

#[derive(Clone, Copy, Debug)]
pub struct SpringParams {
    pub mass: f32,
    pub stiffness: f32,
    pub damping: f32,
}

pub const SPRING_LYRIC_SCROLL: SpringParams = SpringParams {
    mass: 1.0,
    stiffness: 92.0,
    damping: 16.0,
};

pub const SPRING_PAGE_SCROLL: SpringParams = SpringParams {
    mass: 1.0,
    stiffness: 185.0,
    damping: 26.0,
};

pub const SPRING_LYRIC_FOCUS: SpringParams = SpringParams {
    mass: 1.0,
    stiffness: 115.0,
    damping: 18.8,
};

pub const SPRING_LYRIC_BLUR: SpringParams = SpringParams {
    mass: 1.0,
    stiffness: 122.0,
    damping: 20.4,
};

pub const SPRING_LYRIC_SCALE: SpringParams = SpringParams {
    mass: 1.0,
    stiffness: 108.0,
    damping: 17.5,
};

pub const SPRING_CHAR_FLOAT: SpringParams = SpringParams {
    mass: 1.0,
    stiffness: 135.0,
    damping: 18.2,
};

pub const SPRING_PRESS_IN: SpringParams = SpringParams {
    mass: 1.0,
    stiffness: 322.0,
    damping: 24.0,
};

pub const SPRING_PRESS_OUT: SpringParams = SpringParams {
    mass: 2.0,
    stiffness: 300.0,
    damping: 50.0,
};

#[derive(Clone, Copy, Debug)]
pub struct Spring1D {
    pub pos: f32,
    pub vel: f32,
    pub target: f32,
}

impl Spring1D {
    pub const fn settled(val: f32) -> Self {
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

/// AM-Light CJK stroke-density glow attenuation so dense Hanzi/Kana stay crisp under frontier bloom.
#[inline]
pub fn cjk_stroke_attenuation(ch: char) -> f32 {
    let cp = ch as u32;
    if (0x4E00..=0x9FFF).contains(&cp)
        || (0x3400..=0x4DBF).contains(&cp)
        || (0xF900..=0xFAFF).contains(&cp)
    {
        0.46
    } else if (0x3040..=0x30FF).contains(&cp)
        || (0x31F0..=0x31FF).contains(&cp)
        || (0xAC00..=0xD7AF).contains(&cp)
    {
        0.58
    } else {
        1.0
    }
}
