// Colours of the flat "月相" style. Every surface is a shade of one hue taken from the cover,
// with a second hue kept for the play button and progress.

use crate::physics::lerp;
use windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F;

/// Hues in degrees and overall colourfulness (0..1) of a cover.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tone {
    pub hue: f32,
    pub pop_hue: f32,
    pub chroma: f32,
}

impl Default for Tone {
    /// Night violet, used without a cover.
    fn default() -> Self {
        Self { hue: 280.0, pop_hue: 325.0, chroma: 0.6 }
    }
}

impl Tone {
    /// Moves towards `to` by the shortest way around the colour wheel. Returns true while moving.
    pub fn approach(&mut self, to: Tone, step: f32) -> bool {
        let turn = |from: f32, to: f32| (to - from + 180.0).rem_euclid(360.0) - 180.0;
        let (dh, dp, dc) = (turn(self.hue, to.hue), turn(self.pop_hue, to.pop_hue), to.chroma - self.chroma);
        if dh.abs() < 0.3 && dp.abs() < 0.3 && dc.abs() < 0.004 {
            *self = to;
            return false;
        }
        self.hue = (self.hue + dh * step).rem_euclid(360.0);
        self.pop_hue = (self.pop_hue + dp * step).rem_euclid(360.0);
        self.chroma += dc * step;
        true
    }

    /// Reads the main hue of an RGBA image and the strongest hue well apart from it.
    pub fn from_rgba(w: u32, h: u32, rgba: &[u8]) -> Tone {
        const BINS: usize = 24;
        let mut bins = [(0.0f32, 0.0f32, 0.0f32); BINS];
        let mut total = 0.0;
        let mut seen = 0u32;
        let step = (w.min(h) / 48).max(1) as usize;
        for y in (0..h as usize).step_by(step) {
            for x in (0..w as usize).step_by(step) {
                let Some(px) = rgba.get((y * w as usize + x) * 4..).and_then(|p| p.get(..3)) else {
                    continue;
                };
                let [l, a, b] = oklab(px[0], px[1], px[2]);
                let c = a.hypot(b);
                total += c;
                seen += 1;
                if c < 0.025 || l < 0.14 {
                    continue;
                }
                let hue = b.atan2(a).to_degrees().rem_euclid(360.0);
                let bin = &mut bins[(hue / 360.0 * BINS as f32) as usize % BINS];
                let weight = c * c;
                bin.0 += weight;
                bin.1 += a * weight;
                bin.2 += b * weight;
            }
        }
        let around = |i: usize| [bins[(i + BINS - 1) % BINS], bins[i], bins[(i + 1) % BINS]];
        let weight = |i: usize| around(i).iter().map(|b| b.0).sum::<f32>();
        let hue = |i: usize| {
            let (a, b) = around(i).iter().fold((0.0, 0.0), |s, v| (s.0 + v.1, s.1 + v.2));
            b.atan2(a).to_degrees().rem_euclid(360.0)
        };
        let strongest = |ids: &mut dyn Iterator<Item = usize>| {
            ids.map(|i| (i, weight(i))).max_by(|a, b| a.1.total_cmp(&b.1))
        };
        let Some((main, main_w)) = strongest(&mut (0..BINS)).filter(|m| m.1 > 0.0) else {
            // A black and white cover: keep the default hues, nearly grey.
            return Tone { chroma: 0.16, ..Tone::default() };
        };
        let apart = |i: usize| i.abs_diff(main).min(BINS - i.abs_diff(main)) >= 4;
        let main_hue = hue(main);
        let pop_hue = strongest(&mut (0..BINS).filter(|&i| apart(i)))
            .filter(|p| p.1 > main_w * 0.05)
            .map_or((main_hue + 38.0) % 360.0, |p| hue(p.0));
        Tone {
            hue: main_hue,
            pop_hue,
            chroma: (total / seen.max(1) as f32 / 0.075).clamp(0.22, 1.0),
        }
    }
}

/// The surfaces and inks made from a tone, darkest to brightest in the dark theme.
#[derive(Clone, Copy)]
pub struct Shades {
    /// Page background.
    pub base: D2D1_COLOR_F,
    /// Playbar and song page.
    pub raised: D2D1_COLOR_F,
    /// Moon in shadow, menus.
    pub panel: D2D1_COLOR_F,
    /// Slider tracks and outlines.
    pub line: D2D1_COLOR_F,
    /// Lit side of the moon.
    pub lit: D2D1_COLOR_F,
    pub ink: D2D1_COLOR_F,
    pub dim: D2D1_COLOR_F,
    pub pop: D2D1_COLOR_F,
    /// Text and icons on top of `pop`.
    pub on_pop: D2D1_COLOR_F,
}

impl Shades {
    pub fn new(tone: Tone, light: bool) -> Self {
        let Tone { hue, pop_hue, chroma: k } = tone;
        let main = |l: f32, c: f32| oklch(l, c * k, hue);
        if light {
            Self {
                base: main(0.972, 0.012),
                raised: main(0.94, 0.024),
                panel: main(0.90, 0.038),
                line: main(0.84, 0.06),
                lit: main(0.67, 0.14),
                ink: main(0.25, 0.05),
                dim: main(0.46, 0.05),
                pop: oklch(0.42, 0.14 * k, pop_hue),
                on_pop: oklch(0.98, 0.01, pop_hue),
            }
        } else {
            Self {
                base: main(0.185, 0.04),
                raised: main(0.23, 0.052),
                panel: main(0.285, 0.066),
                line: main(0.37, 0.085),
                lit: main(0.86, 0.10),
                ink: main(0.965, 0.014),
                dim: main(0.76, 0.035),
                pop: oklch(0.84, 0.13 * k, pop_hue),
                on_pop: oklch(0.20, 0.05 * k, pop_hue),
            }
        }
    }
}

fn oklab(r: u8, g: u8, b: u8) -> [f32; 3] {
    let lin = |c: u8| {
        let c = c as f32 / 255.0;
        if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
    };
    let (r, g, b) = (lin(r), lin(g), lin(b));
    let l = (0.412_221_47 * r + 0.536_332_54 * g + 0.051_445_995 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    [
        0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
        1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
        0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
    ]
}

fn oklch(l: f32, c: f32, hue: f32) -> D2D1_COLOR_F {
    let (sin, cos) = hue.to_radians().sin_cos();
    let (a, b) = (c * cos, c * sin);
    let l_ = (l + 0.396_337_78 * a + 0.215_803_76 * b).powi(3);
    let m_ = (l - 0.105_561_35 * a - 0.063_854_17 * b).powi(3);
    let s_ = (l - 0.089_484_18 * a - 1.291_485_5 * b).powi(3);
    let gamma = |c: f32| {
        let c = c.clamp(0.0, 1.0);
        if c <= 0.003_130_8 { c * 12.92 } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 }
    };
    D2D1_COLOR_F {
        r: gamma(4.076_741_7 * l_ - 3.307_711_6 * m_ + 0.230_969_94 * s_),
        g: gamma(-1.268_438 * l_ + 2.609_757_4 * m_ - 0.341_319_4 * s_),
        b: gamma(-0.004_196_086_3 * l_ - 0.703_418_6 * m_ + 1.707_614_7 * s_),
        a: 1.0,
    }
}

pub fn with_alpha(mut color: D2D1_COLOR_F, a: f32) -> D2D1_COLOR_F {
    color.a = a;
    color
}

pub fn mix(a: D2D1_COLOR_F, b: D2D1_COLOR_F, t: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: lerp(a.r, b.r, t),
        g: lerp(a.g, b.g, t),
        b: lerp(a.b, b.b, t),
        a: lerp(a.a, b.a, t),
    }
}

pub fn to_u32(c: D2D1_COLOR_F) -> u32 {
    let ch = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u32;
    ch(c.r) << 16 | ch(c.g) << 8 | ch(c.b)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gpu::color_rgba;

    fn luminance(c: D2D1_COLOR_F) -> f32 {
        let lin = |c: f32| if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) };
        0.2126 * lin(c.r) + 0.7152 * lin(c.g) + 0.0722 * lin(c.b)
    }

    fn contrast(a: D2D1_COLOR_F, b: D2D1_COLOR_F) -> f32 {
        let (a, b) = (luminance(a), luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    fn solid(rgb: [u8; 3]) -> Vec<u8> {
        [rgb[0], rgb[1], rgb[2], 255].repeat(64 * 64)
    }

    #[test]
    fn text_is_readable_in_every_hue() {
        for light in [false, true] {
            for step in 0..72 {
                for chroma in [0.16, 0.6, 1.0] {
                    let hue = step as f32 * 5.0;
                    let s = Shades::new(Tone { hue, pop_hue: hue, chroma }, light);
                    let at = format!("light {light} hue {hue} chroma {chroma}");
                    assert!(contrast(s.ink, s.panel) >= 7.0, "ink, {at}");
                    assert!(contrast(s.dim, s.raised) >= 4.5, "dim, {at}: {}", contrast(s.dim, s.raised));
                    assert!(contrast(s.on_pop, s.pop) >= 4.5, "button, {at}: {}", contrast(s.on_pop, s.pop));
                    assert!(contrast(s.pop, s.raised) >= 4.5, "accent, {at}: {}", contrast(s.pop, s.raised));
                }
            }
        }
    }

    #[test]
    fn colour_conversion_round_trips() {
        for rgb in [[200u8, 40, 60], [20, 90, 200], [128, 128, 128]] {
            let [l, a, b] = oklab(rgb[0], rgb[1], rgb[2]);
            let c = oklch(l, a.hypot(b), b.atan2(a).to_degrees());
            assert_eq!(to_u32(c), color_u32(rgb), "{rgb:?}");
        }
    }

    fn color_u32(rgb: [u8; 3]) -> u32 {
        to_u32(color_rgba((rgb[0] as u32) << 16 | (rgb[1] as u32) << 8 | rgb[2] as u32, 1.0))
    }

    #[test]
    fn tone_follows_the_cover() {
        let green = Tone::from_rgba(64, 64, &solid([30, 160, 60]));
        assert!((130.0..165.0).contains(&green.hue), "{green:?}");
        assert!(Tone::from_rgba(64, 64, &solid([120, 120, 120])).chroma < 0.2);
        // Mostly blue with some red: red becomes the accent.
        let mut both = solid([20, 60, 200]);
        for px in both.chunks_exact_mut(4).take(700) {
            px[..3].copy_from_slice(&[220, 40, 40]);
        }
        let tone = Tone::from_rgba(64, 64, &both);
        assert!((250.0..275.0).contains(&tone.hue), "{tone:?}");
        assert!((15.0..40.0).contains(&tone.pop_hue), "{tone:?}");
        // Damaged data must not panic.
        Tone::from_rgba(64, 64, &[]);
    }

    #[test]
    fn tone_takes_the_short_way_round() {
        let mut t = Tone { hue: 350.0, pop_hue: 10.0, chroma: 0.5 };
        t.approach(Tone { hue: 10.0, pop_hue: 350.0, chroma: 0.5 }, 0.5);
        assert!(t.hue < 0.01 || t.hue > 359.99, "{t:?}");
    }
}
