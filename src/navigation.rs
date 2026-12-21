//! Stable tab IDs live in the profile. Only this projection is allowed to pack hidden slots.
use crate::i18n::tr;
use crate::model::Tab;

pub const COUNT: usize = Tab::ALL.len();

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Mode {
    #[default]
    Auto,
    Show,
    Hide,
}

impl Mode {
    pub fn next(self) -> Self {
        match self {
            Self::Auto => Self::Show,
            Self::Show => Self::Hide,
            Self::Hide => Self::Auto,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => tr("Automático"),
            Self::Show => tr("Sempre mostrar"),
            Self::Hide => tr("Ocultar"),
        }
    }
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Modes(pub [Mode; COUNT]);

impl Modes {
    pub fn parse(value: &str) -> Option<Self> {
        let mut modes = Self::default();
        if value.len() != COUNT {
            return None;
        }
        for (out, b) in modes.0.iter_mut().zip(value.bytes()) {
            *out = match b {
                b'0' => Mode::Auto,
                b'1' => Mode::Show,
                b'2' => Mode::Hide,
                _ => return None,
            };
        }
        Some(modes)
    }
    pub fn encode(self) -> String {
        self.0
            .iter()
            .map(|m| match m {
                Mode::Auto => '0',
                Mode::Show => '1',
                Mode::Hide => '2',
            })
            .collect()
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Layout {
    pub order: [Tab; COUNT],
    count: usize,
}

pub fn valid_order(order: [Tab; COUNT]) -> [Tab; COUNT] {
    if Tab::ALL.iter().all(|t| order.contains(t)) {
        order
    } else {
        Tab::ALL
    }
}

impl Layout {
    pub fn new(saved: [Tab; COUNT], modes: Modes, codex: bool) -> Self {
        let saved = valid_order(saved);
        let mut order = saved;
        let mut count = 0;
        for t in saved {
            let show = match modes.0[t.index()] {
                Mode::Auto => t != Tab::Codex || codex,
                Mode::Show => true,
                Mode::Hide => false,
            };
            if show {
                let i = t.slot(order).index();
                order[count..=i].rotate_right(1);
                count += 1;
            }
        }
        // Keep a route back to Settings even after the last integration disappears.
        if count == 0 {
            let home = Tab::Home.slot(order).index();
            order.swap(0, home);
            count = 1;
        }
        Self { order, count }
    }
    pub fn tabs(&self) -> &[Tab] {
        &self.order[..self.count]
    }
    pub fn contains(&self, t: Tab) -> bool {
        self.tabs().contains(&t)
    }
    pub fn fallback(&self, t: Tab) -> Tab {
        if self.contains(t) {
            t
        } else if self.contains(Tab::Home) {
            Tab::Home
        } else {
            self.order[0]
        }
    }
    pub fn offset(&self) -> f32 {
        19. * (COUNT - self.count) as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn duplicate_ids_use_canonical_order_before_packing() {
        let layout = Layout::new([Tab::Music; COUNT], Modes::default(), false);
        assert_eq!(
            layout.tabs(),
            Tab::ALL
                .into_iter()
                .filter(|t| *t != Tab::Codex)
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn optional_tab_preserves_order_and_manual_choice() {
        let mut order = Tab::ALL;
        order.rotate_right(3);
        let mut modes = Modes::default();
        let absent = Layout::new(order, modes, false);
        assert!(!absent.contains(Tab::Codex));
        assert_eq!(absent.offset(), 19.);
        assert_eq!(
            absent.tabs(),
            order
                .into_iter()
                .filter(|t| *t != Tab::Codex)
                .collect::<Vec<_>>()
        );
        assert_eq!(Layout::new(order, modes, true).tabs(), order);
        modes.0[Tab::Codex.index()] = Mode::Show;
        assert!(Layout::new(order, modes, false).contains(Tab::Codex));
        modes.0[Tab::Codex.index()] = Mode::Hide;
        assert!(!Layout::new(order, modes, true).contains(Tab::Codex));
        assert_eq!(Modes::parse(&modes.encode()), Some(modes));
        assert_eq!(Modes::parse("0000003"), None);
        assert_eq!(Modes::parse("001"), None);
    }
    #[test]
    fn every_visibility_combination_is_reachable() {
        for mask in 0..1 << COUNT {
            let mut modes = Modes::default();
            for t in Tab::ALL {
                if mask & (1 << t.index()) != 0 {
                    modes.0[t.index()] = Mode::Hide;
                }
            }
            for codex in [true, false] {
                let layout = Layout::new(Tab::ALL, modes, codex);
                for t in Tab::ALL {
                    assert!(layout.contains(layout.fallback(t)));
                    assert_eq!(layout.order[t.slot(layout.order).index()], t);
                }
            }
        }
    }
}
