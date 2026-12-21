use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};
use windows::{
    core::Result,
    Win32::NetworkManagement::{IpHelper::*, Ndis::IfOperStatusUp},
};

const SAMPLES: usize = 30;
type Counters = Vec<(u64, [u64; 2])>;

fn physical(row: &MIB_IF_ROW2) -> bool {
    // MIB_IF_ROW2 flags. VPN/filter counters would count the same bytes twice.
    const HARDWARE: u8 = 1;
    const FILTER: u8 = 1 << 1;
    const DISCONNECTED: u8 = 1 << 4;
    const ENDPOINT: u8 = 1 << 7;
    let flags = row.InterfaceAndOperStatusFlags._bitfield;
    row.OperStatus == IfOperStatusUp
        && !matches!(row.Type, IF_TYPE_SOFTWARE_LOOPBACK | IF_TYPE_TUNNEL)
        && flags & (HARDWARE | FILTER | DISCONNECTED | ENDPOINT) == HARDWARE
}

fn counters() -> Result<Counters> {
    unsafe {
        let mut table = std::ptr::null_mut();
        GetIfTable2(&mut table).ok()?;
        // Windows allocates NumEntries rows inline, despite Table's [T; 1] binding.
        let rows = std::slice::from_raw_parts(
            std::ptr::addr_of!((*table).Table).cast::<MIB_IF_ROW2>(),
            (*table).NumEntries as usize,
        );
        let values = rows
            .iter()
            .filter(|r| physical(r))
            .map(|r| (r.InterfaceLuid.Value, [r.InOctets, r.OutOctets]))
            .collect();
        FreeMibTable(table.cast());
        Ok(values)
    }
}

#[derive(Default)]
pub struct Traffic {
    previous: Option<(Instant, Counters)>,
    // Receive and transmit bytes per second. None breaks the line at a missing sample.
    pub history: VecDeque<Option<[f64; 2]>>,
}

impl Traffic {
    pub fn sample(&mut self) {
        let values = counters().unwrap_or_default();
        self.record(Instant::now(), values);
    }

    pub fn current(&self) -> Option<[f64; 2]> {
        self.history.back().copied().flatten()
    }

    fn record(&mut self, now: Instant, values: Counters) {
        let mut rates = None;
        if let Some((before, last)) = &self.previous {
            let elapsed = now.saturating_duration_since(*before);
            if elapsed < Duration::from_millis(500) {
                return;
            }
            if elapsed >= Duration::from_secs(2) {
                // Discard the old time axis on resume instead of inventing traffic.
                self.history.clear();
            } else {
                for (id, bytes) in &values {
                    let Some((_, old)) = last.iter().find(|(key, _)| key == id) else {
                        continue;
                    };
                    if bytes[0] < old[0] || bytes[1] < old[1] {
                        continue;
                    }
                    let total = rates.get_or_insert([0.; 2]);
                    for i in 0..2 {
                        total[i] += (bytes[i] - old[i]) as f64 / elapsed.as_secs_f64();
                    }
                }
            }
        }
        self.previous = Some((now, values));
        if self.history.len() == SAMPLES {
            self.history.pop_front();
        }
        self.history.push_back(rates);
    }

    pub fn demo() -> Self {
        let history = (0..SAMPLES)
            .map(|i| {
                let t = i as f64;
                Some([
                    6_200_000. + 2_800_000. * (0.8 * t).sin() + 900_000. * (2.1 * t).cos(),
                    360_000. + 200_000. * (0.53 * t).cos(),
                ])
            })
            .collect();
        Self {
            previous: None,
            history,
        }
    }
}

pub fn format_rate(bytes: f64) -> String {
    if bytes < 1_000. {
        return format!("{bytes:.0} B/s");
    }
    let (scale, unit) = if bytes >= 1e9 {
        (1e9, "GB/s")
    } else if bytes >= 1e6 {
        (1e6, "MB/s")
    } else {
        (1e3, "kB/s")
    };
    format!("{:.1} {unit}", bytes / scale)
        .replace('.', if crate::i18n::english() { "." } else { "," })
}

pub fn probe() -> Result<()> {
    let mut monitor = Traffic::default();
    let mut elapsed = Duration::ZERO;
    for i in 0..=2 {
        if i > 0 {
            std::thread::sleep(Duration::from_secs(1));
        }
        let start = Instant::now();
        let values = counters()?;
        elapsed += start.elapsed();
        let count = values.len();
        monitor.record(Instant::now(), values);
        if let Some([down, up]) = monitor.current() {
            println!(
                "Rede · {count} interfaces · ↓ {} · ↑ {}",
                format_rate(down),
                format_rate(up)
            );
        } else {
            println!("Rede · {count} interfaces · sem par de amostras");
        }
    }
    println!(
        "Rede · três consultas em {:.3} ms",
        elapsed.as_secs_f64() * 1e3
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hardware_filter_excludes_virtual_and_disconnected_links() {
        let mut row = MIB_IF_ROW2 {
            Type: MIB_IF_TYPE_ETHERNET,
            OperStatus: IfOperStatusUp,
            ..Default::default()
        };
        for flags in [0, 3, 17, 129] {
            row.InterfaceAndOperStatusFlags._bitfield = flags;
            assert!(!physical(&row));
        }
        row.InterfaceAndOperStatusFlags._bitfield = 5;
        assert!(physical(&row));
        row.Type = IF_TYPE_TUNNEL;
        assert!(!physical(&row));
    }

    #[test]
    fn traffic_uses_elapsed_time_and_surviving_interfaces_without_spikes() {
        let t = Instant::now();
        let mut m = Traffic::default();
        m.record(t, vec![(1, [800, 500]), (2, [80, 90])]);
        assert_eq!(m.current(), None);
        let t = t + Duration::from_millis(1250);
        m.record(t, vec![(2, [580, 340]), (1, [1550, 750])]);
        assert_eq!(m.current(), Some([1000., 400.]));
        m.record(
            t + Duration::from_secs(1),
            vec![(2, [580, 340]), (3, [999999, 88888])],
        );
        assert_eq!(m.current(), Some([0., 0.]));
        m.record(t + Duration::from_secs(2), vec![(3, [1, 1])]);
        assert_eq!(m.current(), None);
        m.record(t + Duration::from_secs(3), vec![]);
        m.record(t + Duration::from_secs(4), vec![(3, [88888, 99999])]);
        assert_eq!(m.current(), None);
        for second in 5..=40 {
            m.record(t + Duration::from_secs(second), vec![(3, [88888, 99999])]);
        }
        assert_eq!(m.history.len(), SAMPLES);
        m.record(t + Duration::from_secs(90), vec![(3, [999999, 888888])]);
        assert_eq!(m.history.len(), 1);
        assert_eq!(m.current(), None);
        assert_eq!(format_rate(1_200_000.), "1,2 MB/s");
    }
}
