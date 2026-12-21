use super::*;

// Reuse the paths at all scales and when the user reorders the tabs.
pub(super) struct Symbols {
    home: ID2D1PathGeometry,
    gauge: ID2D1PathGeometry,
    sun: ID2D1PathGeometry,
    cloud: ID2D1PathGeometry,
    gear: ID2D1PathGeometry,
    bell: ID2D1PathGeometry,
    wifi: ID2D1PathGeometry,
}

impl Symbols {
    pub(super) unsafe fn new(factory: &ID2D1Factory) -> Result<Self> {
        let p = Vector2::new;
        let path = |draw: &dyn Fn(&ID2D1GeometrySink)| -> Result<_> {
            let g = factory.CreatePathGeometry()?;
            let s = g.Open()?;
            draw(&s);
            s.Close()?;
            Ok(g)
        };
        let arc = |x, y, r| D2D1_ARC_SEGMENT {
            point: p(x, y),
            size: D2D_SIZE_F {
                width: r,
                height: r,
            },
            sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
            ..Default::default()
        };
        let curve = |a, b, c| D2D1_BEZIER_SEGMENT {
            point1: a,
            point2: b,
            point3: c,
        };
        let home = path(&|s| {
            s.BeginFigure(p(-7., -1.5), D2D1_FIGURE_BEGIN_HOLLOW);
            s.AddLine(p(-0.95, -6.98));
            s.AddBezier(&curve(p(-0.3, -7.56), p(0.3, -7.56), p(0.95, -6.98)));
            s.AddLine(p(7., -1.5));
            s.AddLine(p(7., 5.8));
            s.AddArc(&arc(5.8, 7., 1.2));
            s.AddLine(p(2.45, 7.));
            s.AddLine(p(2.45, 0.8));
            s.AddLine(p(-2.45, 0.8));
            s.AddLine(p(-2.45, 7.));
            s.AddLine(p(-5.8, 7.));
            s.AddArc(&arc(-7., 5.8, 1.2));
            s.EndFigure(D2D1_FIGURE_END_CLOSED);
        })?;
        let gauge = path(&|s| {
            s.BeginFigure(p(-7.75, 4.8), D2D1_FIGURE_BEGIN_HOLLOW);
            s.AddLine(p(-7.75, 2.));
            s.AddArc(&arc(7.75, 2., 7.75));
            s.AddLine(p(7.75, 4.8));
            s.EndFigure(D2D1_FIGURE_END_CLOSED);
        })?;
        // The crescent leaves real negative space above the cloud, including on the moving marker.
        let sun = path(&|s| {
            s.BeginFigure(p(-5.45, 0.35), D2D1_FIGURE_BEGIN_FILLED);
            s.AddArc(&D2D1_ARC_SEGMENT {
                arcSize: D2D1_ARC_SIZE_LARGE,
                ..arc(0.45, -3.98, 3.55)
            });
            s.AddBezier(&curve(p(-2., -3.5), p(-2.8, -1.9), p(-3.5, -0.7)));
            s.EndFigure(D2D1_FIGURE_END_CLOSED);
        })?;
        let cloud = path(&|s| {
            s.BeginFigure(p(-2., 6.65), D2D1_FIGURE_BEGIN_HOLLOW);
            s.AddBezier(&curve(p(-6.1, 6.65), p(-6.4, 1.1), p(-2.35, 0.82)));
            s.AddBezier(&curve(p(-1.2, -3.9), p(5.5, -3.05), p(5.65, 1.7)));
            s.AddBezier(&curve(p(9.7, 1.9), p(9.4, 6.65), p(5.9, 6.65)));
            s.EndFigure(D2D1_FIGURE_END_CLOSED);
        })?;
        let gear = path(&|s| {
            s.BeginFigure(p(5.3, -1.18), D2D1_FIGURE_BEGIN_FILLED);
            for i in 0..8 {
                let (sin, cos) = (i as f32 * std::f32::consts::FRAC_PI_4).sin_cos();
                for (u, v) in [(5.3, -1.18), (7.3, -1.18), (7.3, 1.18), (5.3, 1.18)] {
                    s.AddLine(p(u * cos - v * sin, u * sin + v * cos));
                }
            }
            s.EndFigure(D2D1_FIGURE_END_CLOSED);
            s.BeginFigure(p(-2.7, 0.), D2D1_FIGURE_BEGIN_FILLED);
            s.AddArc(&arc(2.7, 0., 2.7));
            s.AddArc(&arc(-2.7, 0., 2.7));
            s.EndFigure(D2D1_FIGURE_END_CLOSED);
        })?;
        let bell = path(&|s| {
            s.BeginFigure(p(-6.25, 3.25), D2D1_FIGURE_BEGIN_FILLED);
            s.AddBezier(&curve(p(-4.6, 0.7), p(-5.2, 0.1), p(-4.9, -2.)));
            s.AddArc(&arc(4.9, -2., 4.9));
            s.AddBezier(&curve(p(5.2, 0.1), p(4.6, 0.7), p(6.25, 3.25)));
            s.EndFigure(D2D1_FIGURE_END_CLOSED);
        })?;
        let wifi = path(&|s| {
            for r in [11.5, 8., 4.5] {
                let x = r * std::f32::consts::FRAC_1_SQRT_2;
                s.BeginFigure(p(-x, 5.65 - x), D2D1_FIGURE_BEGIN_HOLLOW);
                s.AddArc(&arc(x, 5.65 - x, r));
                s.EndFigure(D2D1_FIGURE_END_OPEN);
            }
        })?;
        Ok(Self {
            home,
            gauge,
            sun,
            cloud,
            gear,
            bell,
            wifi,
        })
    }
}

impl Renderer {
    pub(super) fn round_line(&self, a: (f32, f32), b: (f32, f32), ink: u32, width: f32) {
        unsafe {
            self.target.DrawLine(
                Vector2::new(a.0, a.1),
                Vector2::new(b.0, b.1),
                self.paint(ink, 1.),
                width,
                &self.audio_icons.round,
            );
        }
    }

    fn symbol(&self, g: &ID2D1PathGeometry, x: f32, y: f32, ink: u32, stroke: f32) {
        unsafe {
            let mut base = Matrix3x2::identity();
            self.target.GetTransform(&mut base);
            self.target
                .SetTransform(&(Matrix3x2::translation(x, y) * base));
            if stroke == 0. {
                self.target.FillGeometry(g, self.paint(ink, 1.), None);
            } else {
                self.target
                    .DrawGeometry(g, self.paint(ink, 1.), stroke, &self.audio_icons.round);
            }
            self.target.SetTransform(&base);
        }
    }

    pub(super) fn home_icon(&self, x: f32, y: f32, ink: u32) {
        self.symbol(&self.symbols.home, x, y, ink, 1.65);
    }

    pub(super) fn note(&self, x: f32, y: f32, ink: u32) {
        self.round_line((x - 3.25, y - 4.8), (x + 6., y - 6.65), ink, 2.35);
        for (dx, dy) in [(-3.25, 5.), (6., 3.15)] {
            self.round_line((x + dx, y + dy - 9.75), (x + dx, y + dy), ink, 1.7);
            unsafe {
                self.target.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: Vector2::new(x + dx - 1.98, y + dy),
                        radiusX: 2.85,
                        radiusY: 2.35,
                    },
                    self.paint(ink, 1.),
                );
            }
        }
    }

    pub(super) fn gauge_icon(&self, x: f32, y: f32, ink: u32) {
        self.symbol(&self.symbols.gauge, x, y, ink, 1.55);
        for (dx, dy) in [(-4.9, -1.), (0., -3.4), (4.9, -1.)] {
            self.dot(x + dx, y + dy, 0.76, ink, 1.);
        }
        self.round_line((x - 0.6, y + 2.8), (x + 2.85, y - 1.9), ink, 1.65);
    }

    pub(super) fn switches(&self, x: f32, y: f32, ink: u32) {
        for sign in [-1., 1.] {
            let cy = y + 4.15 * sign;
            unsafe {
                self.target.DrawRoundedRectangle(
                    &rounded(rect(x - 7.35, cy - 2.88, 14.7, 5.76), 2.88),
                    self.paint(ink, 1.),
                    1.35,
                    None,
                );
            }
            self.dot(x + 4.1 * sign, cy, 1.48, ink, 1.);
        }
    }

    pub(super) fn weather_icon(&self, x: f32, y: f32, ink: u32) {
        self.symbol(&self.symbols.sun, x, y, ink, 0.);
        for (a, b) in [(-1., 0.), (-0.707, -0.707), (0., -1.), (0.707, -0.707)] {
            let pt = |d: f32| (x - 2.75 + a * d, y - 2. + b * d);
            self.round_line(pt(5.45), pt(6.85), ink, 1.38);
        }
        self.symbol(&self.symbols.cloud, x, y, ink, 1.52);
    }

    pub(super) fn gear(&self, x: f32, y: f32) {
        self.symbol(&self.symbols.gear, x, y, TEXT, 0.);
    }

    pub(super) fn bell(&self, x: f32, y: f32, ink: u32, active: bool) {
        self.symbol(&self.symbols.bell, x, y, ink, 1.52);
        if active {
            self.symbol(&self.symbols.bell, x, y, ink, 0.);
        }
        self.dot(x, y + 6.45, 1.26, ink, 1.);
    }

    pub(super) fn radio_icon(&self, action: Action, x: f32, y: f32, ink: u32) {
        if action == Action::Wifi {
            self.symbol(&self.symbols.wifi, x, y, ink, 1.74);
            self.dot(x, y + 5.65, 1.32, ink, 1.);
        } else {
            self.round_line((x, y - 8.), (x, y + 8.), ink, 1.72);
            for sign in [-1., 1.] {
                let corner = (x + 5.3, y + 4.12 * sign);
                self.round_line((x, y + 8. * sign), corner, ink, 1.72);
                self.round_line(corner, (x - 5.3, y - 4.12 * sign), ink, 1.72);
            }
        }
    }
}
