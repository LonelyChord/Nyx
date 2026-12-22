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
    // NaN t (poisoned animation state) must not propagate into layout:
    // treat it as finished rather than rendering NaN geometry forever.
    let t = if t.is_finite() { t.clamp(0.0, 1.0) } else { 1.0 };
    a + (b - a) * t
}

#[inline]
pub fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    if !x.is_finite() || !edge0.is_finite() || !edge1.is_finite() {
        return 0.0;
    }
    let t = ((x - edge0) / (edge1 - edge0).max(1e-6)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Exact Newton-Raphson CSS `cubic-bezier(x1, y1, x2, y2)`.
pub fn cubic_bezier(x1: f32, y1: f32, x2: f32, y2: f32, x: f32) -> f32 {
    if !x.is_finite() {
        return 1.0;
    }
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
        let u = if t.is_finite() { t.clamp(0.0, 1.0) } else { 1.0 };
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
    /// Extra initial velocity (units/sec) carried over from the previous
    /// track on retarget, beyond what the easing curve itself starts with.
    /// Applied as vel_carry * duration * t*(1-t)^2, which is 0 at both ends
    /// and has slope 1 at t=0, so retargeting mid-flight no longer snaps
    /// the velocity to the new curve's starting slope.
    pub vel_carry: f32,
}

impl AnimTrack {
    pub fn settled(val: f32, now: Instant) -> Self {
        let val = if val.is_finite() { val } else { 0.0 };
        Self {
            from: val,
            to: val,
            started_at: now,
            duration_sec: 0.0,
            kind: EaseKind::NyxSpring,
            vel_carry: 0.0,
        }
    }

    /// Current velocity in units/sec (numeric derivative of sample()).
    pub fn velocity(&self, now: Instant) -> f32 {
        if !self.is_active(now) {
            return 0.0;
        }
        let d = std::time::Duration::from_micros(500);
        let ahead = self.sample(now + d);
        let behind = self.sample(now.checked_sub(d).unwrap_or(now));
        let v = (ahead - behind) / 0.001;
        if v.is_finite() { v } else { 0.0 }
    }

    pub fn set_target(&mut self, target: f32, duration_sec: f32, kind: EaseKind, now: Instant) {
        if !target.is_finite() {
            // A NaN/inf target would poison sample() forever; settle at the
            // current (sanitized) value instead.
            let cur = self.sample(now);
            *self = Self::settled(cur, now);
            return;
        }
        let cur = self.sample(now);
        if (target - self.to).abs() < 1e-4 && self.is_active(now) {
            return;
        }
        if (cur - target).abs() < 1e-4 {
            self.from = target;
            self.to = target;
            self.duration_sec = 0.0;
            self.started_at = now;
            self.vel_carry = 0.0;
            return;
        }
        // Preserve current velocity across the retarget: the new curve
        // starts with slope (target-cur)*ease'(0)/duration, so carry the
        // difference as extra initial velocity (see vel_carry).
        let v_old = self.velocity(now);
        let duration = if duration_sec.is_finite() {
            duration_sec.max(0.001)
        } else {
            0.3
        };
        let dist = target - cur;
        let ease_slope0 = (kind.eval(0.001) - kind.eval(0.0)) / 0.001;
        let v_ease = dist * ease_slope0 / duration;
        // Cap the carry so its peak extra displacement (max of t*(1-t)^2
        // is 4/27 at t=1/3) stays within 60% of the travel distance;
        // momentum is preserved without wild overshoot on short retargets.
        let max_carry = 0.6 * dist.abs() / (duration * (4.0 / 27.0));
        let carry = (v_old - v_ease).clamp(-max_carry, max_carry);
        self.from = cur;
        self.to = target;
        self.started_at = now;
        self.duration_sec = duration;
        self.kind = kind;
        self.vel_carry = if carry.is_finite() { carry } else { 0.0 };
    }

    #[inline]
    pub fn raw_t(&self, now: Instant) -> f32 {
        if !self.duration_sec.is_finite() || self.duration_sec <= 0.0001 {
            return 1.0;
        }
        (now.saturating_duration_since(self.started_at).as_secs_f32() / self.duration_sec)
            .clamp(0.0, 1.0)
    }

    #[inline]
    pub fn sample(&self, now: Instant) -> f32 {
        // Never hand NaN/inf to layout: fall back to whichever endpoint
        // is finite (0 if neither is).
        let from = if self.from.is_finite() { self.from } else { 0.0 };
        let to = if self.to.is_finite() { self.to } else { from };
        let raw = self.raw_t(now);
        if raw >= 1.0 {
            return to;
        }
        let carry = if self.vel_carry.is_finite() {
            self.vel_carry * self.duration_sec * raw * (1.0 - raw).powi(2)
        } else {
            0.0
        };
        let v = lerp(from, to, self.kind.eval(raw)) + carry;
        if v.is_finite() { v } else { to }
    }

    #[inline]
    pub fn is_active(&self, now: Instant) -> bool {
        // Non-finite state reports inactive so the render loop can idle
        // instead of redrawing forever on a poisoned track.
        self.from.is_finite()
            && self.to.is_finite()
            && self.duration_sec.is_finite()
            && self.duration_sec > 0.0001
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
        let val = if val.is_finite() { val } else { 0.0 };
        self.pos = val;
        self.vel = 0.0;
        self.target = val;
    }

    pub fn set_target(&mut self, target: f32) {
        // Ignore non-finite targets: one NaN scroll offset must not
        // poison the spring (and the redraw loop) permanently.
        if target.is_finite() {
            self.target = target;
        }
    }

    /// Repair non-finite state in place; returns false if it had to
    /// reset to a settled spring (caller should stop animating).
    fn sanitize(&mut self) -> bool {
        if !self.target.is_finite() {
            self.target = if self.pos.is_finite() { self.pos } else { 0.0 };
        }
        if !self.pos.is_finite() {
            self.pos = self.target;
            self.vel = 0.0;
            return false;
        }
        if !self.vel.is_finite() {
            self.vel = 0.0;
        }
        true
    }

    pub fn step(&mut self, dt: f32, params: SpringParams, eps_pos: f32, eps_vel: f32) -> bool {
        if !self.sanitize() {
            return false;
        }
        let eps_pos = if eps_pos.is_finite() { eps_pos.abs() } else { 1e-3 };
        let eps_vel = if eps_vel.is_finite() { eps_vel.abs() } else { 1e-3 };
        let settled = |s: &Self| {
            (s.pos - s.target).abs() <= eps_pos && s.vel.abs() <= eps_vel
        };
        if settled(self) {
            self.pos = self.target;
            self.vel = 0.0;
            return false;
        }
        if !dt.is_finite() || dt <= 0.0 {
            // No time passed (or a broken clock): still animating, but
            // do not integrate garbage.
            return true;
        }
        // Integrate the real elapsed time in <=4ms sub-steps instead of
        // clamping dt to 64ms: a dropped frame / hitch used to make the
        // animation run in slow motion because the excess time was
        // discarded. Cap total simulated time at 250ms (a spring has
        // effectively settled by then) so a long stall cannot cause a
        // sub-step spiral; 250ms / 4ms = 63 sub-steps worst case.
        let mut remaining = dt.min(0.25);
        let mass = if params.mass.is_finite() { params.mass.max(0.01) } else { 1.0 };
        let stiffness = if params.stiffness.is_finite() {
            params.stiffness.max(0.0)
        } else {
            100.0
        };
        let damping = if params.damping.is_finite() {
            params.damping.max(0.0)
        } else {
            20.0
        };
        let inv_m = 1.0 / mass;
        const MAX_SUBSTEP: f32 = 0.004;
        while remaining > 1e-6 {
            let h = remaining.min(MAX_SUBSTEP);
            let force = -stiffness * (self.pos - self.target) - damping * self.vel;
            self.vel += force * inv_m * h;
            self.pos += self.vel * h;
            remaining -= h;
            if !self.pos.is_finite() || !self.vel.is_finite() {
                // Numerical blow-up: snap to target and stop rather
                // than feeding NaN into layout / redraw-forever.
                self.pos = self.target;
                self.vel = 0.0;
                return false;
            }
        }
        if settled(self) {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn anim_track_sanitizes_nan_and_inf() {
        let now = Instant::now();
        let mut tr = AnimTrack::settled(0.5, now);
        tr.set_target(f32::NAN, 0.3, EaseKind::EaseOut, now);
        assert!(tr.sample(now).is_finite());
        assert!(!tr.is_active(now));

        tr.set_target(f32::INFINITY, 0.3, EaseKind::EaseOut, now);
        assert!(tr.sample(now).is_finite());
        assert!(!tr.is_active(now));
    }

    #[test]
    fn anim_track_retarget_stays_continuous() {
        let t0 = Instant::now();
        let mut tr = AnimTrack::settled(0.0, t0);
        tr.set_target(100.0, 0.4, EaseKind::EaseOut, t0);
        let t1 = t0 + std::time::Duration::from_millis(120);
        let mid_before = tr.sample(t1);
        tr.set_target(20.0, 0.35, EaseKind::EaseOut, t1);
        let mid_after = tr.sample(t1);
        assert!((mid_before - mid_after).abs() < 0.5);
    }

    #[test]
    fn spring1d_sanitizes_nan_target() {
        let mut sp = Spring1D::settled(10.0);
        sp.set_target(f32::NAN);
        assert_eq!(sp.target, 10.0);
        sp.pos = f32::NAN;
        assert!(!sp.step(0.016, SPRING_PAGE_SCROLL, 0.01, 0.01));
        assert!(sp.pos.is_finite());
    }
}
