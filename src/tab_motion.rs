use crate::{
    app::TAB_RESIZE,
    model::{Glide, Tab, View},
    render,
};

pub const CENTERS: [f32; Tab::ALL.len()] = [136.0, 174.0, 212.0, 250.0, 288.0, 326.0, 364.0];
const HALF_WIDTH: f32 = 17.;
pub const TRAVEL: f32 = 0.160;
pub const INTERACTIVE: f32 = 0.5;
const LOW: f32 = 0.33;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Page {
    pub slot: Tab,
    pub alpha: f32,
}

#[derive(Clone, Copy)]
pub struct TabMotion {
    center: Glide,
    stretch: f32,
    target: Tab,
    from: Page,
    elapsed: f32,
    exit: f32,
}

impl TabMotion {
    pub fn new(slot: Tab) -> Self {
        let from = Page { slot, alpha: 1. };
        Self {
            center: Glide::at(CENTERS[slot.index()]),
            stretch: 0.,
            target: slot,
            from,
            elapsed: TRAVEL,
            exit: 0.,
        }
    }

    pub fn moving(&self) -> bool {
        self.elapsed < TRAVEL
    }

    pub fn crosses_milestone(&self, dt: f32) -> bool {
        let next = self.elapsed + dt;
        (self.elapsed < TRAVEL * INTERACTIVE && next >= TRAVEL * INTERACTIVE) || next >= TRAVEL
    }

    pub fn progress(&self) -> f32 {
        self.elapsed / TRAVEL
    }

    // The marker keeps travelling between input events. The page must restart
    // at the last presented frame, never an unseen intermediate destination.
    pub fn redirect(&mut self, dt: f32, tab: Tab, order: [Tab; Tab::ALL.len()], height: f32) {
        self.center.advance(dt);
        self.select(tab.slot(order));
        let min = body_height(tab);
        if height < min {
            // Invert the shell's ease-out so the incoming content clears the bottom.
            let end = render::size(View::Panel, tab).1;
            let progress = 1. - ((end - min) / (end - height)).cbrt();
            self.exit = self.exit.max(progress * TAB_RESIZE.as_secs_f32());
        }
    }

    pub fn fit(&self, height: f32, order: [Tab; Tab::ALL.len()]) -> f32 {
        height.max(body_height(order[self.page().slot.index()]))
    }

    pub fn select(&mut self, slot: Tab) {
        if self.target == slot {
            return;
        }
        self.from = self.page();
        self.exit = 0.004 + 0.059 * (self.from.alpha - LOW) / (1. - LOW);
        self.stretch = self.extension();
        let to = CENTERS[slot.index()];
        let d = to - self.center.value();
        let v = self.center.speed();
        let mut duration = 0.100 + (TRAVEL - 0.100) * (d.abs() / 38.).min(1.);
        if v * d > 0. {
            // Allow a short braking distance on a fast, same-direction redirect.
            duration = duration.min((3. * d / v).max(0.070));
        }
        self.center.redirect(to, duration);
        self.elapsed = 0.;
        self.target = slot;
    }

    pub fn advance(&mut self, dt: f32) {
        self.elapsed = (self.elapsed + dt).min(TRAVEL);
        self.center.advance(dt);
    }

    fn extension(&self) -> f32 {
        let t = self.center.progress();
        let x = self.center.value();
        let range = (self.center.target - self.center.from).abs();
        let swell = (2. - self.stretch) * 4. * t * (1. - t) * (range / 38.).min(1.);
        (self.stretch * (1. - t) + swell)
            .min(x - CENTERS[0])
            .min(CENTERS[CENTERS.len() - 1] - x)
    }

    pub fn edges(&self) -> [f32; 2] {
        let x = self.center.value();
        let half = HALF_WIDTH + self.extension();
        [x - half, x + half]
    }

    // Draw just one page. A redirect starts at the last presentation, even if it was mid-exit.
    pub fn page(&self) -> Page {
        let Page { slot, alpha } = self.from;
        let t = self.elapsed;
        let smooth = |p: f32| p * p * (3. - 2. * p);
        if slot == self.target {
            return Page {
                slot,
                alpha: 1. - (1. - alpha) * (1. - t / 0.080).max(0.).powi(2),
            };
        }
        if t < self.exit {
            return Page {
                slot,
                alpha: alpha + (LOW - alpha) * smooth(t / self.exit),
            };
        }
        let remaining = (1. - (t - self.exit) / 0.085).max(0.);
        Page {
            slot: self.target,
            alpha: 1. - (1. - LOW) * remaining * remaining,
        }
    }
}

// Lowest body ink + 6 DIP of clearance. The charts footer has a separate reveal.
fn body_height(tab: Tab) -> f32 {
    match tab {
        Tab::Music => 175.,
        Tab::Performance => 184.,
        Tab::Weather => 173.,
        Tab::Codex => 162.,
        _ => 160.,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn selection_restarts_from_visible_edges_and_pages() {
        for dest in Tab::ALL {
            for progress in [0.3, 0.5, 0.7] {
                for redirect in Tab::ALL {
                    let mut m = TabMotion::new(Tab::Home);
                    m.select(dest);
                    m.advance(TRAVEL * progress);
                    let before = m.edges();
                    let visible = m.page();
                    m.select(redirect);
                    assert_eq!(m.edges(), before);
                    let redirect_from = m.page();
                    assert_eq!(visible.slot, redirect_from.slot);
                    assert!((visible.alpha - redirect_from.alpha).abs() < 0.0001);
                    let goal = CENTERS[redirect.index()];
                    let mut last = f32::MAX;
                    for _ in 0..24 {
                        m.advance(1. / 120.);
                        let [l, r] = m.edges();
                        assert!(l >= 119. && r <= 381. && (33.999..=38.001).contains(&(r - l)));
                        let d = ((l + r) * 0.5 - goal).abs();
                        assert!(d <= last + 0.001);
                        last = d;
                        let p = m.page();
                        assert!(p.slot == visible.slot || p.slot == redirect);
                        assert!((LOW - 0.0001..=1.0001).contains(&p.alpha));
                        if p.slot != redirect {
                            assert!(p.alpha <= visible.alpha + 0.0001);
                        }
                    }
                    assert_eq!(m.edges(), [goal - 17., goal + 17.]);
                    assert!(!m.moving());
                    assert_eq!(
                        m.page(),
                        Page {
                            slot: redirect,
                            alpha: 1.,
                        }
                    );
                }
            }
        }
    }

    #[test]
    fn taps_before_and_after_swap_do_not_resurrect_a_third_page() {
        for ms in [0., 16.7, 61., 63., 66.7, 130.] {
            let mut m = TabMotion::new(Tab::Home);
            m.select(Tab::System);
            m.advance(ms / 1000.);
            let shown = m.page();
            m.select(Tab::Timers);
            m.select(Tab::Music);
            for _ in 0..30 {
                let page = m.page();
                assert!(page.slot == shown.slot || page.slot == Tab::Music);
                m.advance(0.007);
            }
            assert_eq!(m.page().slot, Tab::Music);
        }
    }

    #[test]
    fn redirect_at_crossed_center_settles_width_without_snapping() {
        let mut m = TabMotion::new(Tab::Home);
        m.select(Tab::Weather);
        m.advance(TRAVEL / 2.);
        m.select(Tab::Performance);
        assert_eq!(m.edges(), [231., 269.]);
        m.advance(0.016);
        assert!(m.edges()[0] > 231. && m.edges()[0] < 232.);
        m.advance(TRAVEL);
        assert_eq!(m.edges(), [233., 267.]);
    }

    #[test]
    fn rapid_taps_keep_the_marker_moving_and_clear_the_bottom_edge() {
        let mut order = Tab::ALL;
        order.swap(2, 4);
        for hz in [30., 60., 120.] {
            let dt = 1. / hz;
            let mut m = TabMotion::new(Tab::Performance.slot(order));
            let mut size = render::size(View::Panel, Tab::Performance);
            m.redirect(0., Tab::System, order, size.1);
            m.advance(0.05);
            for to in [Tab::Home, Tab::System, Tab::Music, Tab::Home] {
                let visible = m.page();
                let before = m.edges();
                size.1 = m.fit(160., order);
                m.redirect(dt, to, order, size.1);
                assert_eq!(m.page().slot, visible.slot);
                assert_ne!(m.edges(), before);
                assert!(size.1 >= 184.);
            }
            m.advance(TRAVEL);
            assert_eq!(m.fit(174., order), 174.);
            assert_eq!(m.page().slot, Tab::Home);
        }
    }

    #[test]
    fn a_return_only_restores_the_body_already_on_screen() {
        let mut m = TabMotion::new(Tab::Music);
        m.select(Tab::Weather);
        m.advance(0.055);
        let visible = m.page();
        m.select(Tab::Music);
        assert_eq!(m.page().slot, Tab::Music);
        assert!((m.page().alpha - visible.alpha).abs() < 0.0001);
        m.advance(1. / 60.);
        assert!(m.page().alpha > 0.59);
        m.select(Tab::System);
        m.advance(0.005);
        assert_eq!(m.page().slot, Tab::Music);
        m.advance(TRAVEL);
        assert_eq!(m.page().slot, Tab::System);
    }

    #[test]
    fn hold_a_tall_destination_until_the_shell_is_ready() {
        for to in Tab::ALL {
            let mut m = TabMotion::new(Tab::System);
            m.select(Tab::Home);
            m.advance(0.061);
            let size = render::size(View::Panel, Tab::System);
            m.redirect(0., to, Tab::ALL, size.1);
            for ms in 1..=93 {
                m.advance(0.001);
                let progress = ms as f32 / TAB_RESIZE.as_millis() as f32;
                let h = crate::app::tab_resize_pose(size, to, progress).1;
                assert!(h >= body_height(m.page().slot));
            }
            assert_eq!(m.page().slot, to);
            assert!(m.page().alpha > 0.7);
        }
    }

    #[test]
    fn resize_needs_no_extra_paints_except_input_and_completion() {
        for (hz, input, finish) in [(30., 3, 5), (60., 5, 10), (120., 10, 20)] {
            let mut m = TabMotion::new(Tab::Home);
            m.select(Tab::System);
            let dt = 1. / hz;
            for i in 1..=finish {
                assert_eq!(m.crosses_milestone(dt), i == input || i == finish);
                m.advance(dt);
            }
            assert!(!m.moving());
        }
    }

    #[test]
    fn long_jump_dilates_once_and_keeps_compatible_velocity() {
        let mut m = TabMotion::new(Tab::Home);
        m.select(Tab::Weather);
        m.advance(0.056);
        let v = m.center.speed();
        m.select(Tab::Performance);
        assert!(v > 1500. && (m.center.speed() - v).abs() < 0.01);
        m.advance(TRAVEL);
        m.select(Tab::Home);
        m.advance(TRAVEL / 2.);
        let [l, r] = m.edges();
        assert!((r - l - 38.).abs() < 0.001);
        m.advance(0.4);
        assert_eq!(m.edges(), [119., 153.]);
    }
}
