use super::*;

// Local coordinates in DIP. Reuse the curves across controls and animation frames.
pub(super) struct AudioIcons {
    cone: ID2D1PathGeometry,
    waves: [ID2D1PathGeometry; 2],
    cradle: ID2D1PathGeometry,
    cut: ID2D1Geometry,
    pub(super) round: ID2D1StrokeStyle,
}

impl AudioIcons {
    pub(super) unsafe fn new(factory: &ID2D1Factory) -> Result<Self> {
        let p = Vector2::new;
        let cone = factory.CreatePathGeometry()?;
        let sink = cone.Open()?;
        let turn = |a, b| {
            sink.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT {
                point1: a,
                point2: b,
            })
        };
        sink.BeginFigure(p(-9.5, -2.), D2D1_FIGURE_BEGIN_FILLED);
        turn(p(-9.5, -3.5), p(-8., -3.5));
        sink.AddLine(p(-6.2, -3.5));
        turn(p(-5.6, -3.5), p(-5., -4.));
        sink.AddLine(p(-2.2, -6.4));
        turn(p(-0.5, -7.8), p(-0.5, -5.6));
        sink.AddLine(p(-0.5, 5.6));
        turn(p(-0.5, 7.8), p(-2.2, 6.4));
        sink.AddLine(p(-5., 4.));
        turn(p(-5.6, 3.5), p(-6.2, 3.5));
        sink.AddLine(p(-8., 3.5));
        turn(p(-9.5, 3.5), p(-9.5, 2.));
        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
        sink.Close()?;

        let curve = |a, b, c, d| -> Result<ID2D1PathGeometry> {
            let path = factory.CreatePathGeometry()?;
            let sink = path.Open()?;
            sink.BeginFigure(a, D2D1_FIGURE_BEGIN_HOLLOW);
            sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                point1: b,
                point2: c,
                point3: d,
            });
            sink.EndFigure(D2D1_FIGURE_END_OPEN);
            sink.Close()?;
            Ok(path)
        };
        // Leave the actual backdrop visible beside the mute slash.
        let cut = factory.CreatePathGeometry()?;
        let s = cut.Open()?;
        for a in [-1., 1.] {
            s.BeginFigure(p(-8.5 * a, -12. * a), D2D1_FIGURE_BEGIN_FILLED);
            s.AddLine(p(12. * a, -12. * a));
            s.AddLine(p(12. * a, 8.5 * a));
            s.EndFigure(D2D1_FIGURE_END_CLOSED);
        }
        s.Close()?;
        Ok(Self {
            cone,
            cut: cut.into(),
            waves: [
                curve(p(3., -3.5), p(4.9, -1.6), p(4.9, 1.6), p(3., 3.5))?,
                curve(p(6., -6.3), p(9.5, -2.8), p(9.5, 2.8), p(6., 6.3))?,
            ],
            cradle: curve(p(-7., -1.), p(-7., 8.), p(7., 8.), p(7., -1.))?,
            round: factory.CreateStrokeStyle(
                &D2D1_STROKE_STYLE_PROPERTIES {
                    startCap: D2D1_CAP_STYLE_ROUND,
                    endCap: D2D1_CAP_STYLE_ROUND,
                    lineJoin: D2D1_LINE_JOIN_ROUND,
                    ..Default::default()
                },
                None,
            )?,
        })
    }
}

impl Renderer {
    pub(super) fn speaker_level(&self, x: f32, y: f32, mute: f32, ink: u32, level: f32) {
        let icons = &self.audio_icons;
        let inner = phase(level, 0., 0.02);
        let outer = phase(level, 0.30, 0.52);
        unsafe {
            let mut base = Matrix3x2::identity();
            self.target.GetTransform(&mut base);
            self.target
                .SetTransform(&(Matrix3x2::translation(x, y) * base));
            self.target
                .FillGeometry(&icons.cone, self.paint(ink, 1.), None);
            for (path, opacity) in icons.waves.iter().zip([inner, outer]) {
                if opacity > 0. && mute < 1. {
                    self.target.DrawGeometry(
                        path,
                        self.paint(ink, opacity * (1. - mute)),
                        1.65,
                        &icons.round,
                    );
                }
            }
            if mute > 0. {
                for sign in [-1., 1.] {
                    self.target.DrawLine(
                        Vector2::new(5.5 - 2.95 * mute, -2.95 * mute * sign),
                        Vector2::new(5.5 + 2.95 * mute, 2.95 * mute * sign),
                        self.paint(ink, mute),
                        1.65,
                        &icons.round,
                    );
                }
            }
            self.target.SetTransform(&base);
        }
    }

    pub(super) fn microphone(&self, x: f32, y: f32, mute: f32, ink: u32) {
        let icons = &self.audio_icons;
        unsafe {
            let mut base = Matrix3x2::identity();
            self.target.GetTransform(&mut base);
            self.target
                .SetTransform(&(Matrix3x2::translation(x, y) * base));
            let body = |alpha| {
                self.fill(rect(-3.55, -9.1, 7.1, 11.6), 3.55, ink, alpha);
                self.target
                    .DrawGeometry(&icons.cradle, self.paint(ink, alpha), 1.7, &icons.round);
                self.fill(rect(-0.86, 5.5, 1.72, 4.3), 0.86, ink, alpha);
            };
            if mute < 1. {
                body(1. - mute);
            }
            if mute > 0. {
                self.with_mask(rect(-11., -11., 22., 22.), &icons.cut, || body(1.));
                let d = 7.75 * mute;
                self.target.DrawLine(
                    Vector2::new(-d, -d),
                    Vector2::new(d, d),
                    self.paint(ink, mute),
                    1.75,
                    &icons.round,
                );
            }
            self.target.SetTransform(&base);
        }
    }

    pub(super) fn route_icon(&self, action: Action, x: f32, y: f32, ink: u32) {
        let icons = &self.audio_icons;
        unsafe {
            let mut base = Matrix3x2::identity();
            self.target.GetTransform(&mut base);
            if action == Action::Output {
                self.target.SetTransform(
                    &(Matrix3x2::scale(1.19, 1.09) * Matrix3x2::translation(x + 5.95, y) * base),
                );
                self.target
                    .DrawGeometry(&icons.cone, self.paint(ink, 1.), 1.43, &icons.round);
            } else {
                self.target
                    .SetTransform(&(Matrix3x2::translation(x, y) * base));
                self.target.DrawRoundedRectangle(
                    &rounded(rect(-3., -8.35, 6., 9.85), 3.),
                    self.paint(ink, 1.),
                    1.55,
                    None,
                );
                self.round_line((0., 4.7), (0., 8.), ink, 1.55);
                self.round_line((-2.7, 8.), (2.7, 8.), ink, 1.55);
                self.target.SetTransform(
                    &(Matrix3x2::scale(0.92, 0.88) * Matrix3x2::translation(x, y) * base),
                );
                self.target
                    .DrawGeometry(&icons.cradle, self.paint(ink, 1.), 1.68, &icons.round);
            }
            self.target.SetTransform(&base);
        }
    }
}
