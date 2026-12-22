// Apple iOS/macOS continuous-curvature Squircle geometry (cornerSmoothing = 0.60)
// Mathematically C1-continuous 3-segment corner construction (entry cubic shoulder -> true circular arc -> exit cubic shoulder).
// Automatically converges seamlessly to exact circular arcs for circles and capsule pills (`r -> min(w, h) * 0.5`).

use crate::physics::RectF;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_BEZIER_SEGMENT, D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_END_CLOSED, D2D_SIZE_F,
};
use windows::Win32::Graphics::Direct2D::{
    ID2D1Factory1, ID2D1PathGeometry, D2D1_ARC_SEGMENT, D2D1_ARC_SIZE_SMALL,
    D2D1_SWEEP_DIRECTION_CLOCKWISE,
};
use windows_numerics::Vector2;

/// Target Apple continuous corner smoothing (0.60 -> shoulder = 1.528665 * r).
const MAX_SMOOTHING: f32 = 0.528_665;

#[inline]
fn pt(x: f32, y: f32) -> Vector2 {
    Vector2 { X: x, Y: y }
}

/// Builds a mathematically C1-continuous Apple Squircle `ID2D1PathGeometry` for `rect` and `radius`.
/// Zero corner kinks; circles (`w == h == 2r`) and pills (`h == 2r`) render as exact circular arcs!
pub fn create_squircle_geometry(
    factory: &ID2D1Factory1,
    rect: RectF,
    radius: f32,
) -> windows::core::Result<ID2D1PathGeometry> {
    let geom = unsafe { factory.CreatePathGeometry()? };
    let sink = unsafe { geom.Open()? };

    let x0 = rect.x;
    let y0 = rect.y;
    let x1 = rect.x + rect.w;
    let y1 = rect.y + rect.h;
    let half_w = rect.w * 0.5;
    let half_h = rect.h * 0.5;
    // Degenerate input (negative/NaN size or radius from animation math)
    // must not panic in clamp() where min > max or a bound is NaN.
    let min_half = half_w.min(half_h).max(0.0);
    let min_half = if min_half.is_finite() { min_half } else { 0.0 };
    let radius = if radius.is_finite() { radius } else { 0.0 };
    let r = radius.clamp(0.0, min_half);

    if r < 0.5 {
        unsafe {
            sink.BeginFigure(pt(x0, y0), D2D1_FIGURE_BEGIN_FILLED);
            sink.AddLine(pt(x1, y0));
            sink.AddLine(pt(x1, y1));
            sink.AddLine(pt(x0, y1));
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            sink.Close()?;
        }
        return Ok(geom.into());
    }

    // Smoothly attenuate squircle shoulder extension as shape approaches a true circle or capsule pill.
    // When pill_ratio >= 0.80 (e.g. circular < button or pill buttons), use exact circular arcs!
    let pill_ratio = (r / min_half.max(0.001)).clamp(0.0, 1.0);
    let smooth_blend = (1.0 - ((pill_ratio - 0.45) / 0.35).clamp(0.0, 1.0)).clamp(0.0, 1.0);
    let p_target = r * (1.0 + MAX_SMOOTHING * smooth_blend);
    let p = p_target.min(min_half);
    let s_eff = ((p / r) - 1.0).max(0.0);

    let arc_size = D2D_SIZE_F {
        width: r,
        height: r,
    };

    // Exact circular rounded rectangle / circle / pill fast-path (guaranteed 0 kinks!)
    if s_eff < 0.03 {
        unsafe {
            sink.BeginFigure(pt(x0 + r, y0), D2D1_FIGURE_BEGIN_FILLED);
            sink.AddLine(pt(x1 - r, y0));
            sink.AddArc(&D2D1_ARC_SEGMENT {
                point: pt(x1, y0 + r),
                size: arc_size,
                rotationAngle: 0.0,
                sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                arcSize: D2D1_ARC_SIZE_SMALL,
            });
            sink.AddLine(pt(x1, y1 - r));
            sink.AddArc(&D2D1_ARC_SEGMENT {
                point: pt(x1 - r, y1),
                size: arc_size,
                rotationAngle: 0.0,
                sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                arcSize: D2D1_ARC_SIZE_SMALL,
            });
            sink.AddLine(pt(x0 + r, y1));
            sink.AddArc(&D2D1_ARC_SEGMENT {
                point: pt(x0, y1 - r),
                size: arc_size,
                rotationAngle: 0.0,
                sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                arcSize: D2D1_ARC_SIZE_SMALL,
            });
            sink.AddLine(pt(x0, y0 + r));
            sink.AddArc(&D2D1_ARC_SEGMENT {
                point: pt(x0 + r, y0),
                size: arc_size,
                rotationAngle: 0.0,
                sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                arcSize: D2D1_ARC_SIZE_SMALL,
            });
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            sink.Close()?;
        }
        return Ok(geom.into());
    }

    // True Apple/Figma C1-continuous Squircle:
    // Each corner consists of:
    //   1. Entry cubic Bezier tangent to straight edge at p and strictly tangent to the inner circular arc at angle phi
    //   2. True circular arc of radius r spanning [phi .. pi/2 - phi]
    //   3. Symmetric exit cubic Bezier strictly tangent to the arc at (pi/2 - phi) and to the next straight edge at p
    // All 4 tangent junctions per corner have mathematically identical slopes -> silky smooth, zero kinks!
    let phi = (s_eff * 0.56).clamp(0.02, 0.34); // ~17 deg at full 0.60 smoothing -> 56 deg central circular crest
    let (sin_phi, cos_phi) = phi.sin_cos();

    // Offsets from the corner vertex to the arc start point A (closer to first edge)
    // A_local = (r * (1 - sin_phi), r * (1 - cos_phi)) measured inward from corner vertex!
    let a_edge = r * (1.0 - sin_phi);
    let a_perp = r * (1.0 - cos_phi);

    // Compute C1 tangent handle lengths along the straight edge (L1) and along the arc tangent (L2)
    // Intersection of the straight edge y=0 with the arc tangent line at A is at distance:
    //   t_int = a_perp / sin_phi   -> x_int = a_edge + a_perp * cos_phi / sin_phi
    //   (note: a_perp / sin_phi = r * tan(phi/2)!)
    let t_corner = r * (phi * 0.5).tan();
    let d_shoulder = (p - (a_edge + t_corner * cos_phi)).max(0.0);
    let h1 = d_shoulder * 0.55 + t_corner * 0.45;
    let h2 = t_corner * 0.62;

    // Precompute local coordinates along the two axes from any corner vertex:
    // Entry Bezier (from (p, 0) to (a_edge, a_perp)):
    //   P0 = (p, 0)
    //   P1 = (p - h1, 0)
    //   P2 = (a_edge + h2 * cos_phi, a_perp - h2 * sin_phi)   <-- strictly tangent to arc at A!
    //   P3 = (a_edge, a_perp)
    let p1_u = p - h1;
    let p2_u = a_edge + h2 * cos_phi;
    let p2_v = (a_perp - h2 * sin_phi).max(0.0);

    unsafe {
        // Start on top edge after TL shoulder
        sink.BeginFigure(pt(x0 + p, y0), D2D1_FIGURE_BEGIN_FILLED);

        // ---- TOP EDGE -> TOP-RIGHT CORNER (vertex = (x1, y0)) ----
        sink.AddLine(pt(x1 - p, y0));
        sink.AddBezier(&D2D1_BEZIER_SEGMENT {
            point1: pt(x1 - p1_u, y0),
            point2: pt(x1 - p2_u, y0 + p2_v),
            point3: pt(x1 - a_edge, y0 + a_perp),
        });
        sink.AddArc(&D2D1_ARC_SEGMENT {
            point: pt(x1 - a_perp, y0 + a_edge),
            size: arc_size,
            rotationAngle: 0.0,
            sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
            arcSize: D2D1_ARC_SIZE_SMALL,
        });
        sink.AddBezier(&D2D1_BEZIER_SEGMENT {
            point1: pt(x1 - p2_v, y0 + p2_u),
            point2: pt(x1, y0 + p1_u),
            point3: pt(x1, y0 + p),
        });

        // ---- RIGHT EDGE -> BOTTOM-RIGHT CORNER (vertex = (x1, y1)) ----
        sink.AddLine(pt(x1, y1 - p));
        sink.AddBezier(&D2D1_BEZIER_SEGMENT {
            point1: pt(x1, y1 - p1_u),
            point2: pt(x1 - p2_v, y1 - p2_u),
            point3: pt(x1 - a_perp, y1 - a_edge),
        });
        sink.AddArc(&D2D1_ARC_SEGMENT {
            point: pt(x1 - a_edge, y1 - a_perp),
            size: arc_size,
            rotationAngle: 0.0,
            sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
            arcSize: D2D1_ARC_SIZE_SMALL,
        });
        sink.AddBezier(&D2D1_BEZIER_SEGMENT {
            point1: pt(x1 - p2_u, y1 - p2_v),
            point2: pt(x1 - p1_u, y1),
            point3: pt(x1 - p, y1),
        });

        // ---- BOTTOM EDGE -> BOTTOM-LEFT CORNER (vertex = (x0, y1)) ----
        sink.AddLine(pt(x0 + p, y1));
        sink.AddBezier(&D2D1_BEZIER_SEGMENT {
            point1: pt(x0 + p1_u, y1),
            point2: pt(x0 + p2_u, y1 - p2_v),
            point3: pt(x0 + a_edge, y1 - a_perp),
        });
        sink.AddArc(&D2D1_ARC_SEGMENT {
            point: pt(x0 + a_perp, y1 - a_edge),
            size: arc_size,
            rotationAngle: 0.0,
            sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
            arcSize: D2D1_ARC_SIZE_SMALL,
        });
        sink.AddBezier(&D2D1_BEZIER_SEGMENT {
            point1: pt(x0 + p2_v, y1 - p2_u),
            point2: pt(x0, y1 - p1_u),
            point3: pt(x0, y1 - p),
        });

        // ---- LEFT EDGE -> TOP-LEFT CORNER (vertex = (x0, y0)) ----
        sink.AddLine(pt(x0, y0 + p));
        sink.AddBezier(&D2D1_BEZIER_SEGMENT {
            point1: pt(x0, y0 + p1_u),
            point2: pt(x0 + p2_v, y0 + p2_u),
            point3: pt(x0 + a_perp, y0 + a_edge),
        });
        sink.AddArc(&D2D1_ARC_SEGMENT {
            point: pt(x0 + a_edge, y0 + a_perp),
            size: arc_size,
            rotationAngle: 0.0,
            sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
            arcSize: D2D1_ARC_SIZE_SMALL,
        });
        sink.AddBezier(&D2D1_BEZIER_SEGMENT {
            point1: pt(x0 + p2_u, y0 + p2_v),
            point2: pt(x0 + p1_u, y0),
            point3: pt(x0 + p, y0),
        });

        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
        sink.Close()?;
    }

    Ok(geom.into())
}
