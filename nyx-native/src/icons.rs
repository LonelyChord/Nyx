// Crisp DPI-independent Direct2D vector icons for Nyx Native.
// Zero SVG XML parsing overhead, pixel-sharp stroke/fill geometry at any scale factor.

#![allow(dead_code)]

use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_BEZIER_SEGMENT, D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_BEGIN_HOLLOW,
    D2D1_FIGURE_END_CLOSED, D2D1_FIGURE_END_OPEN, D2D_RECT_F,
};
use windows::Win32::Graphics::Direct2D::{
    ID2D1Brush, ID2D1DeviceContext, ID2D1Factory1, ID2D1StrokeStyle, D2D1_ARC_SEGMENT,
    D2D1_ARC_SIZE_LARGE, D2D1_ARC_SIZE_SMALL, D2D1_CAP_STYLE_ROUND, D2D1_ELLIPSE,
    D2D1_LINE_JOIN_ROUND, D2D1_ROUNDED_RECT, D2D1_STROKE_STYLE_PROPERTIES1,
    D2D1_SWEEP_DIRECTION_CLOCKWISE, D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE,
};
use windows_numerics::Vector2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    BrandLogo,
    Home,
    Discover,
    Search,
    Albums,
    Songs,
    Spotify,
    AppleMusic,
    Recent,
    Settings,
    Heart,
    HeartFilled,
    Play,
    Pause,
    Prev,
    Next,
    Shuffle,
    Repeat,
    RepeatOne,
    Lyrics,
    Queue,
    VolumeHigh,
    VolumeLow,
    VolumeMute,
    Expand,
    Down,
    Up,
    Back,
    Plus,
    More,
    Radio,
    Headphones,
    Speaker,
    Waveform,
    Moon,
    MiniPlayer,
    Sidebar,
    WinMin,
    WinMax,
    WinClose,
}

#[inline]
fn pt(x: f32, y: f32) -> Vector2 {
    Vector2 { X: x, Y: y }
}

pub fn create_round_stroke_style(factory: &ID2D1Factory1) -> windows::core::Result<ID2D1StrokeStyle> {
    let props = D2D1_STROKE_STYLE_PROPERTIES1 {
        startCap: D2D1_CAP_STYLE_ROUND,
        endCap: D2D1_CAP_STYLE_ROUND,
        dashCap: D2D1_CAP_STYLE_ROUND,
        lineJoin: D2D1_LINE_JOIN_ROUND,
        miterLimit: 4.0,
        ..Default::default()
    };
    unsafe { factory.CreateStrokeStyle(&props, None).map(Into::into) }
}

/// Draws `icon` centered at `(cx, cy)` inside a square box of `size` DIPs.
pub fn draw_icon(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    stroke_style: &ID2D1StrokeStyle,
    icon: Icon,
    cx: f32,
    cy: f32,
    size: f32,
    brush: &ID2D1Brush,
) {
    let s = size / 24.0;
    let ox = cx - size * 0.5;
    let oy = cy - size * 0.5;
    let p = |x: f32, y: f32| pt(ox + x * s, oy + y * s);
    let sw = (1.85 * s).max(1.1);

    unsafe {
        match icon {
            Icon::BrandLogo => {
                // Crescent + music bar emblem matching Nyx logo
                dc.DrawEllipse(
                    &D2D1_ELLIPSE {
                        point: pt(cx, cy),
                        radiusX: 9.5 * s,
                        radiusY: 9.5 * s,
                    },
                    brush,
                    1.8 * s,
                    Some(stroke_style),
                );
                let bars = [(8.5, 13.5, 17.0), (12.0, 9.0, 17.0), (15.5, 11.5, 17.0)];
                for (bx, y0, y1) in bars {
                    dc.DrawLine(p(bx, y0), p(bx, y1), brush, 2.0 * s, Some(stroke_style));
                }
            }
            Icon::Home => {
                if let Ok(g) = factory.CreatePathGeometry() {
                    if let Ok(sink) = g.Open() {
                        sink.BeginFigure(p(4.0, 11.0), D2D1_FIGURE_BEGIN_HOLLOW);
                        sink.AddLine(p(12.0, 4.2));
                        sink.AddLine(p(20.0, 11.0));
                        sink.EndFigure(D2D1_FIGURE_END_OPEN);
                        sink.BeginFigure(p(6.0, 10.0), D2D1_FIGURE_BEGIN_HOLLOW);
                        sink.AddLine(p(6.0, 19.5));
                        sink.AddLine(p(18.0, 19.5));
                        sink.AddLine(p(18.0, 10.0));
                        sink.EndFigure(D2D1_FIGURE_END_OPEN);
                        let _ = sink.Close();
                        dc.DrawGeometry(&g, brush, sw, Some(stroke_style));
                    }
                }
            }
            Icon::Discover => {
                for &(rx, ry) in &[(4.5, 4.5), (13.5, 4.5), (4.5, 13.5), (13.5, 13.5)] {
                    dc.DrawRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: D2D_RECT_F {
                                left: ox + rx * s,
                                top: oy + ry * s,
                                right: ox + (rx + 6.0) * s,
                                bottom: oy + (ry + 6.0) * s,
                            },
                            radiusX: 1.8 * s,
                            radiusY: 1.8 * s,
                        },
                        brush,
                        sw,
                        Some(stroke_style),
                    );
                }
            }
            Icon::Search => {
                dc.DrawEllipse(
                    &D2D1_ELLIPSE {
                        point: p(10.5, 10.5),
                        radiusX: 6.2 * s,
                        radiusY: 6.2 * s,
                    },
                    brush,
                    sw,
                    Some(stroke_style),
                );
                dc.DrawLine(p(15.2, 15.2), p(20.0, 20.0), brush, sw, Some(stroke_style));
            }
            Icon::Albums => {
                dc.DrawRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: ox + 4.0 * s,
                            top: oy + 4.0 * s,
                            right: ox + 20.0 * s,
                            bottom: oy + 20.0 * s,
                        },
                        radiusX: 3.0 * s,
                        radiusY: 3.0 * s,
                    },
                    brush,
                    sw,
                    Some(stroke_style),
                );
                dc.DrawEllipse(
                    &D2D1_ELLIPSE {
                        point: p(12.0, 12.0),
                        radiusX: 3.5 * s,
                        radiusY: 3.5 * s,
                    },
                    brush,
                    sw * 0.9,
                    Some(stroke_style),
                );
            }
            Icon::Songs => {
                dc.DrawLine(p(9.5, 17.5), p(9.5, 6.0), brush, sw, Some(stroke_style));
                dc.DrawLine(p(18.5, 15.5), p(18.5, 4.5), brush, sw, Some(stroke_style));
                dc.DrawLine(p(9.5, 6.0), p(18.5, 4.5), brush, sw * 1.15, Some(stroke_style));
                dc.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: p(7.5, 17.8),
                        radiusX: 2.5 * s,
                        radiusY: 2.1 * s,
                    },
                    brush,
                );
                dc.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: p(16.5, 15.8),
                        radiusX: 2.5 * s,
                        radiusY: 2.1 * s,
                    },
                    brush,
                );
            }
            Icon::AppleMusic => {
                dc.DrawRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: ox + 2.8 * s,
                            top: oy + 2.8 * s,
                            right: ox + 21.2 * s,
                            bottom: oy + 21.2 * s,
                        },
                        radiusX: 5.4 * s,
                        radiusY: 5.4 * s,
                    },
                    brush,
                    sw,
                    Some(stroke_style),
                );
                dc.DrawLine(p(9.8, 15.4), p(9.8, 8.4), brush, sw * 0.9, Some(stroke_style));
                dc.DrawLine(p(15.8, 14.2), p(15.8, 7.2), brush, sw * 0.9, Some(stroke_style));
                dc.DrawLine(p(9.8, 8.4), p(15.8, 7.2), brush, sw, Some(stroke_style));
                for c in [p(8.4, 15.6), p(14.4, 14.4)] {
                    dc.FillEllipse(
                        &D2D1_ELLIPSE { point: c, radiusX: 1.9 * s, radiusY: 1.6 * s },
                        brush,
                    );
                }
            }
            Icon::Spotify => {
                dc.DrawEllipse(
                    &D2D1_ELLIPSE {
                        point: p(12.0, 12.0),
                        radiusX: 9.5 * s,
                        radiusY: 9.5 * s,
                    },
                    brush,
                    sw,
                    Some(stroke_style),
                );
                if let Ok(g) = factory.CreatePathGeometry() {
                    if let Ok(sink) = g.Open() {
                        for (x0, y0, x1, y1, top) in [
                            (6.6, 9.3, 17.6, 10.5, 6.6),
                            (7.3, 12.6, 16.4, 13.6, 10.4),
                            (8.0, 15.7, 15.2, 16.4, 14.0),
                        ] {
                            sink.BeginFigure(p(x0, y0), D2D1_FIGURE_BEGIN_HOLLOW);
                            sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                                point1: p(x0 + 3.4, top + 1.2),
                                point2: p(x1 - 3.4, top + 1.6),
                                point3: p(x1, y1),
                            });
                            sink.EndFigure(D2D1_FIGURE_END_OPEN);
                        }
                        let _ = sink.Close();
                        dc.DrawGeometry(&g, brush, sw, Some(stroke_style));
                    }
                }
            }
            Icon::Recent => {
                dc.DrawEllipse(
                    &D2D1_ELLIPSE {
                        point: p(12.0, 12.0),
                        radiusX: 8.0 * s,
                        radiusY: 8.0 * s,
                    },
                    brush,
                    sw,
                    Some(stroke_style),
                );
                dc.DrawLine(p(12.0, 7.5), p(12.0, 12.2), brush, sw, Some(stroke_style));
                dc.DrawLine(p(12.0, 12.2), p(15.6, 14.4), brush, sw, Some(stroke_style));
            }
            Icon::Settings => {
                for &y in &[7.0, 12.0, 17.0] {
                    dc.DrawLine(p(4.0, y), p(20.0, y), brush, sw * 0.9, Some(stroke_style));
                }
                for &(kx, ky) in &[(9.0, 7.0), (15.5, 12.0), (10.5, 17.0)] {
                    dc.FillEllipse(
                        &D2D1_ELLIPSE {
                            point: p(kx, ky),
                            radiusX: 2.1 * s,
                            radiusY: 2.1 * s,
                        },
                        brush,
                    );
                }
            }
            Icon::Heart | Icon::HeartFilled => {
                if let Ok(g) = factory.CreatePathGeometry() {
                    if let Ok(sink) = g.Open() {
                        sink.BeginFigure(
                            p(12.0, 19.6),
                            if icon == Icon::HeartFilled {
                                D2D1_FIGURE_BEGIN_FILLED
                            } else {
                                D2D1_FIGURE_BEGIN_HOLLOW
                            },
                        );
                        sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                            point1: p(4.5, 14.6),
                            point2: p(3.5, 9.2),
                            point3: p(6.8, 6.4),
                        });
                        sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                            point1: p(9.0, 4.6),
                            point2: p(11.3, 5.7),
                            point3: p(12.0, 7.7),
                        });
                        sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                            point1: p(12.7, 5.7),
                            point2: p(15.0, 4.6),
                            point3: p(17.2, 6.4),
                        });
                        sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                            point1: p(20.5, 9.2),
                            point2: p(19.5, 14.6),
                            point3: p(12.0, 19.6),
                        });
                        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                        let _ = sink.Close();
                        if icon == Icon::HeartFilled {
                            dc.FillGeometry(&g, brush, None);
                        } else {
                            dc.DrawGeometry(&g, brush, sw, Some(stroke_style));
                        }
                    }
                }
            }
            Icon::Play => {
                if let Ok(g) = factory.CreatePathGeometry() {
                    if let Ok(sink) = g.Open() {
                        sink.BeginFigure(p(7.2, 5.2), D2D1_FIGURE_BEGIN_FILLED);
                        sink.AddLine(p(19.4, 12.0));
                        sink.AddLine(p(7.2, 18.8));
                        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                        let _ = sink.Close();
                        dc.FillGeometry(&g, brush, None);
                    }
                }
            }
            Icon::Pause => {
                for &rx in &[6.2, 13.8] {
                    dc.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: D2D_RECT_F {
                                left: ox + rx * s,
                                top: oy + 5.0 * s,
                                right: ox + (rx + 4.0) * s,
                                bottom: oy + 19.0 * s,
                            },
                            radiusX: 1.3 * s,
                            radiusY: 1.3 * s,
                        },
                        brush,
                    );
                }
            }
            Icon::Prev => {
                if let Ok(g) = factory.CreatePathGeometry() {
                    if let Ok(sink) = g.Open() {
                        sink.BeginFigure(p(12.0, 12.0), D2D1_FIGURE_BEGIN_FILLED);
                        sink.AddLine(p(20.2, 6.6));
                        sink.AddLine(p(20.2, 17.4));
                        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                        sink.BeginFigure(p(3.8, 12.0), D2D1_FIGURE_BEGIN_FILLED);
                        sink.AddLine(p(12.0, 6.6));
                        sink.AddLine(p(12.0, 17.4));
                        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                        let _ = sink.Close();
                        dc.FillGeometry(&g, brush, None);
                    }
                }
            }
            Icon::Next => {
                if let Ok(g) = factory.CreatePathGeometry() {
                    if let Ok(sink) = g.Open() {
                        sink.BeginFigure(p(12.0, 12.0), D2D1_FIGURE_BEGIN_FILLED);
                        sink.AddLine(p(3.8, 6.6));
                        sink.AddLine(p(3.8, 17.4));
                        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                        sink.BeginFigure(p(20.2, 12.0), D2D1_FIGURE_BEGIN_FILLED);
                        sink.AddLine(p(12.0, 6.6));
                        sink.AddLine(p(12.0, 17.4));
                        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                        let _ = sink.Close();
                        dc.FillGeometry(&g, brush, None);
                    }
                }
            }
            Icon::Shuffle => {
                dc.DrawLine(p(4.0, 7.5), p(9.0, 7.5), brush, sw, Some(stroke_style));
                dc.DrawLine(p(9.0, 7.5), p(15.0, 16.5), brush, sw, Some(stroke_style));
                dc.DrawLine(p(15.0, 16.5), p(19.5, 16.5), brush, sw, Some(stroke_style));
                dc.DrawLine(p(4.0, 16.5), p(9.0, 16.5), brush, sw, Some(stroke_style));
                dc.DrawLine(p(9.0, 16.5), p(15.0, 7.5), brush, sw, Some(stroke_style));
                dc.DrawLine(p(15.0, 7.5), p(19.5, 7.5), brush, sw, Some(stroke_style));
                // Arrowheads
                dc.DrawLine(p(17.5, 5.5), p(19.8, 7.5), brush, sw, Some(stroke_style));
                dc.DrawLine(p(17.5, 9.5), p(19.8, 7.5), brush, sw, Some(stroke_style));
                dc.DrawLine(p(17.5, 14.5), p(19.8, 16.5), brush, sw, Some(stroke_style));
                dc.DrawLine(p(17.5, 18.5), p(19.8, 16.5), brush, sw, Some(stroke_style));
            }
            Icon::Repeat | Icon::RepeatOne => {
                dc.DrawRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: ox + 4.5 * s,
                            top: oy + 6.5 * s,
                            right: ox + 19.5 * s,
                            bottom: oy + 17.5 * s,
                        },
                        radiusX: 3.5 * s,
                        radiusY: 3.5 * s,
                    },
                    brush,
                    sw,
                    Some(stroke_style),
                );
                dc.DrawLine(p(16.5, 4.4), p(19.2, 6.5), brush, sw, Some(stroke_style));
                dc.DrawLine(p(16.5, 8.6), p(19.2, 6.5), brush, sw, Some(stroke_style));
                if icon == Icon::RepeatOne {
                    dc.DrawLine(p(12.0, 9.5), p(12.0, 14.5), brush, sw * 1.1, Some(stroke_style));
                }
            }
            Icon::Lyrics => {
                dc.DrawRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: ox + 4.0 * s,
                            top: oy + 4.5 * s,
                            right: ox + 20.0 * s,
                            bottom: oy + 18.5 * s,
                        },
                        radiusX: 3.5 * s,
                        radiusY: 3.5 * s,
                    },
                    brush,
                    sw,
                    Some(stroke_style),
                );
                dc.DrawLine(p(8.0, 9.8), p(16.0, 9.8), brush, sw * 0.9, Some(stroke_style));
                dc.DrawLine(p(8.0, 13.5), p(13.5, 13.5), brush, sw * 0.9, Some(stroke_style));
            }
            Icon::Queue => {
                for &y in &[7.0, 12.0, 17.0] {
                    dc.DrawLine(p(5.0, y), p(19.0, y), brush, sw, Some(stroke_style));
                }
            }
            Icon::VolumeHigh | Icon::VolumeLow | Icon::VolumeMute => {
                if let Ok(g) = factory.CreatePathGeometry() {
                    if let Ok(sink) = g.Open() {
                        sink.BeginFigure(p(4.0, 9.5), D2D1_FIGURE_BEGIN_FILLED);
                        sink.AddLine(p(8.2, 9.5));
                        sink.AddLine(p(13.0, 5.5));
                        sink.AddLine(p(13.0, 18.5));
                        sink.AddLine(p(8.2, 14.5));
                        sink.AddLine(p(4.0, 14.5));
                        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                        let _ = sink.Close();
                        dc.FillGeometry(&g, brush, None);
                    }
                }
                if icon == Icon::VolumeMute {
                    dc.DrawLine(p(16.0, 9.2), p(20.4, 14.8), brush, sw, Some(stroke_style));
                    dc.DrawLine(p(20.4, 9.2), p(16.0, 14.8), brush, sw, Some(stroke_style));
                } else {
                    if let Ok(g) = factory.CreatePathGeometry() {
                        if let Ok(sink) = g.Open() {
                            sink.BeginFigure(p(16.0, 9.2), D2D1_FIGURE_BEGIN_HOLLOW);
                            sink.AddArc(&D2D1_ARC_SEGMENT {
                                point: p(16.0, 14.8),
                                size: windows::Win32::Graphics::Direct2D::Common::D2D_SIZE_F {
                                    width: 3.4 * s,
                                    height: 3.4 * s,
                                },
                                rotationAngle: 0.0,
                                sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                                arcSize: D2D1_ARC_SIZE_SMALL,
                            });
                            sink.EndFigure(D2D1_FIGURE_END_OPEN);
                            if icon == Icon::VolumeHigh {
                                sink.BeginFigure(p(18.6, 6.8), D2D1_FIGURE_BEGIN_HOLLOW);
                                sink.AddArc(&D2D1_ARC_SEGMENT {
                                    point: p(18.6, 17.2),
                                    size: windows::Win32::Graphics::Direct2D::Common::D2D_SIZE_F {
                                        width: 6.2 * s,
                                        height: 6.2 * s,
                                    },
                                    rotationAngle: 0.0,
                                    sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                                    arcSize: D2D1_ARC_SIZE_SMALL,
                                });
                                sink.EndFigure(D2D1_FIGURE_END_OPEN);
                            }
                            let _ = sink.Close();
                            dc.DrawGeometry(&g, brush, sw * 0.9, Some(stroke_style));
                        }
                    }
                }
            }
            Icon::Expand => {
                dc.DrawLine(p(14.0, 5.5), p(18.5, 5.5), brush, sw, Some(stroke_style));
                dc.DrawLine(p(18.5, 5.5), p(18.5, 10.0), brush, sw, Some(stroke_style));
                dc.DrawLine(p(18.5, 5.5), p(13.5, 10.5), brush, sw, Some(stroke_style));
                dc.DrawLine(p(10.0, 18.5), p(5.5, 18.5), brush, sw, Some(stroke_style));
                dc.DrawLine(p(5.5, 18.5), p(5.5, 14.0), brush, sw, Some(stroke_style));
                dc.DrawLine(p(5.5, 18.5), p(10.5, 13.5), brush, sw, Some(stroke_style));
            }
            Icon::Down => {
                dc.DrawLine(p(6.5, 9.5), p(12.0, 15.0), brush, sw, Some(stroke_style));
                dc.DrawLine(p(12.0, 15.0), p(17.5, 9.5), brush, sw, Some(stroke_style));
            }
            Icon::Up => {
                dc.DrawLine(p(6.5, 14.5), p(12.0, 9.0), brush, sw, Some(stroke_style));
                dc.DrawLine(p(12.0, 9.0), p(17.5, 14.5), brush, sw, Some(stroke_style));
            }
            Icon::Back => {
                dc.DrawLine(p(14.5, 6.5), p(9.0, 12.0), brush, sw, Some(stroke_style));
                dc.DrawLine(p(9.0, 12.0), p(14.5, 17.5), brush, sw, Some(stroke_style));
            }
            Icon::Plus => {
                dc.DrawLine(p(12.0, 6.0), p(12.0, 18.0), brush, sw, Some(stroke_style));
                dc.DrawLine(p(6.0, 12.0), p(18.0, 12.0), brush, sw, Some(stroke_style));
            }
            Icon::More => {
                for &mx in &[6.5, 12.0, 17.5] {
                    dc.FillEllipse(
                        &D2D1_ELLIPSE {
                            point: p(mx, 12.0),
                            radiusX: 1.55 * s,
                            radiusY: 1.55 * s,
                        },
                        brush,
                    );
                }
            }
            Icon::Radio => {
                dc.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: p(12.0, 12.0),
                        radiusX: 2.0 * s,
                        radiusY: 2.0 * s,
                    },
                    brush,
                );
                dc.DrawEllipse(
                    &D2D1_ELLIPSE {
                        point: p(12.0, 12.0),
                        radiusX: 5.5 * s,
                        radiusY: 5.5 * s,
                    },
                    brush,
                    sw * 0.85,
                    Some(stroke_style),
                );
                dc.DrawEllipse(
                    &D2D1_ELLIPSE {
                        point: p(12.0, 12.0),
                        radiusX: 9.0 * s,
                        radiusY: 9.0 * s,
                    },
                    brush,
                    sw * 0.75,
                    Some(stroke_style),
                );
            }
            Icon::Headphones => {
                if let Ok(g) = factory.CreatePathGeometry() {
                    if let Ok(sink) = g.Open() {
                        sink.BeginFigure(p(5.0, 14.0), D2D1_FIGURE_BEGIN_HOLLOW);
                        sink.AddArc(&D2D1_ARC_SEGMENT {
                            point: p(19.0, 14.0),
                            size: windows::Win32::Graphics::Direct2D::Common::D2D_SIZE_F {
                                width: 7.0 * s,
                                height: 7.5 * s,
                            },
                            rotationAngle: 0.0,
                            sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                            arcSize: D2D1_ARC_SIZE_SMALL,
                        });
                        sink.EndFigure(D2D1_FIGURE_END_OPEN);
                        let _ = sink.Close();
                        dc.DrawGeometry(&g, brush, sw, Some(stroke_style));
                    }
                }
                for &rx in &[4.2, 16.8] {
                    dc.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: D2D_RECT_F {
                                left: ox + rx * s,
                                top: oy + 12.5 * s,
                                right: ox + (rx + 3.0) * s,
                                bottom: oy + 18.8 * s,
                            },
                            radiusX: 1.4 * s,
                            radiusY: 1.4 * s,
                        },
                        brush,
                    );
                }
            }
            Icon::Speaker => {
                dc.DrawRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: ox + 5.5 * s,
                            top: oy + 3.5 * s,
                            right: ox + 18.5 * s,
                            bottom: oy + 20.5 * s,
                        },
                        radiusX: 2.5 * s,
                        radiusY: 2.5 * s,
                    },
                    brush,
                    sw,
                    Some(stroke_style),
                );
                dc.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: p(12.0, 8.0),
                        radiusX: 1.3 * s,
                        radiusY: 1.3 * s,
                    },
                    brush,
                );
                dc.DrawEllipse(
                    &D2D1_ELLIPSE {
                        point: p(12.0, 14.8),
                        radiusX: 3.1 * s,
                        radiusY: 3.1 * s,
                    },
                    brush,
                    sw * 0.9,
                    Some(stroke_style),
                );
            }
            Icon::Waveform => {
                let hs = [(5.0, 9.0, 15.0), (8.5, 6.0, 18.0), (12.0, 4.0, 20.0), (15.5, 7.0, 17.0), (19.0, 9.5, 14.5)];
                for (x, y0, y1) in hs {
                    dc.DrawLine(p(x, y0), p(x, y1), brush, sw, Some(stroke_style));
                }
            }
            Icon::Moon => {
                if let Ok(g) = factory.CreatePathGeometry() {
                    if let Ok(sink) = g.Open() {
                        let arc = |to, r: f32, sweep, size| D2D1_ARC_SEGMENT {
                            point: to,
                            size: windows::Win32::Graphics::Direct2D::Common::D2D_SIZE_F {
                                width: r * s,
                                height: r * s,
                            },
                            rotationAngle: 0.0,
                            sweepDirection: sweep,
                            arcSize: size,
                        };
                        sink.BeginFigure(p(20.4, 12.9), D2D1_FIGURE_BEGIN_HOLLOW);
                        sink.AddArc(&arc(
                            p(11.1, 3.6),
                            8.5,
                            D2D1_SWEEP_DIRECTION_CLOCKWISE,
                            D2D1_ARC_SIZE_LARGE,
                        ));
                        sink.AddArc(&arc(
                            p(20.4, 12.9),
                            6.8,
                            D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE,
                            D2D1_ARC_SIZE_SMALL,
                        ));
                        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                        let _ = sink.Close();
                        dc.DrawGeometry(&g, brush, sw, Some(stroke_style));
                    }
                }
            }
            Icon::Sidebar => {
                dc.DrawRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: ox + 3.5 * s,
                            top: oy + 5.0 * s,
                            right: ox + 20.5 * s,
                            bottom: oy + 19.0 * s,
                        },
                        radiusX: 2.8 * s,
                        radiusY: 2.8 * s,
                    },
                    brush,
                    sw,
                    Some(stroke_style),
                );
                dc.DrawLine(p(9.4, 5.4), p(9.4, 18.6), brush, sw, Some(stroke_style));
            }
            Icon::MiniPlayer => {
                let rr = |l: f32, t: f32, r: f32, b: f32, rad: f32| D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: ox + l * s,
                        top: oy + t * s,
                        right: ox + r * s,
                        bottom: oy + b * s,
                    },
                    radiusX: rad * s,
                    radiusY: rad * s,
                };
                dc.DrawRoundedRectangle(&rr(3.5, 5.0, 20.5, 19.0, 2.6), brush, sw, Some(stroke_style));
                dc.FillRoundedRectangle(&rr(11.8, 11.6, 17.6, 16.1, 1.2), brush);
            }
            Icon::WinMin => {
                dc.DrawLine(p(6.0, 12.0), p(18.0, 12.0), brush, sw * 0.9, Some(stroke_style));
            }
            Icon::WinMax => {
                dc.DrawRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: ox + 6.5 * s,
                            top: oy + 6.5 * s,
                            right: ox + 17.5 * s,
                            bottom: oy + 17.5 * s,
                        },
                        radiusX: 1.6 * s,
                        radiusY: 1.6 * s,
                    },
                    brush,
                    sw * 0.9,
                    Some(stroke_style),
                );
            }
            Icon::WinClose => {
                dc.DrawLine(p(6.8, 6.8), p(17.2, 17.2), brush, sw * 0.95, Some(stroke_style));
                dc.DrawLine(p(17.2, 6.8), p(6.8, 17.2), brush, sw * 0.95, Some(stroke_style));
            }
        }
    }
}
