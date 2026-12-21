//! Open-Meteo, only for a user-selected city. No Windows location or IP lookup.
use crate::i18n::tr;
use std::{
    fmt::Write,
    sync::mpsc,
    time::{Duration, Instant},
};
use windows::{
    core::{h, w, Error, Result, PCWSTR},
    Data::Json::JsonObject,
    Win32::{
        Foundation::{E_FAIL, HWND},
        System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED},
        UI::WindowsAndMessaging::WM_APP,
    },
};

pub const READY: u32 = WM_APP + 57;
const TTL: Duration = Duration::from_secs(1800);
const RETRY: Duration = Duration::from_secs(300);

fn state(uf: &str) -> Option<&'static str> {
    Some(match uf {
        "AC" => "Acre",
        "AL" => "Alagoas",
        "AP" => "Amapá",
        "AM" => "Amazonas",
        "BA" => "Bahia",
        "CE" => "Ceará",
        "DF" => "Distrito Federal",
        "ES" => "Espírito Santo",
        "GO" => "Goiás",
        "MA" => "Maranhão",
        "MT" => "Mato Grosso",
        "MS" => "Mato Grosso do Sul",
        "MG" => "Minas Gerais",
        "PA" => "Pará",
        "PB" => "Paraíba",
        "PR" => "Paraná",
        "PE" => "Pernambuco",
        "PI" => "Piauí",
        "RJ" => "Rio de Janeiro",
        "RN" => "Rio Grande do Norte",
        "RS" => "Rio Grande do Sul",
        "RO" => "Rondônia",
        "RR" => "Roraima",
        "SC" => "Santa Catarina",
        "SP" => "São Paulo",
        "SE" => "Sergipe",
        "TO" => "Tocantins",
        _ => return None,
    })
}

pub fn city(raw: &str) -> Option<String> {
    let (name, uf) = raw
        .split_once(',')
        .map_or((raw, None), |(name, uf)| (name, Some(uf)));
    let name = name.trim();
    if raw.chars().any(char::is_control)
        || name.chars().count() > 64
        || name.chars().filter(|c| c.is_alphabetic()).count() < 2
        || !name
            .chars()
            .all(|c| c.is_alphabetic() || " -.’'".contains(c))
    {
        return None;
    }
    if let Some(uf) = uf {
        let uf = uf.trim().to_ascii_uppercase();
        state(&uf)?;
        Some(format!("{name}, {uf}"))
    } else {
        Some(name.into())
    }
}

fn json(host: PCWSTR, path: &str) -> Result<JsonObject> {
    JsonObject::Parse(&crate::http::text(host, path, 32768)?)
}

#[derive(Clone)]
struct Place {
    label: String,
    lat: f64,
    lon: f64,
}

fn resolve(name: &str) -> Result<Place> {
    let (name, uf) = name
        .split_once(", ")
        .map_or((name, None), |(n, u)| (n, Some(u)));
    let mut url = String::from("/v1/search?language=pt&count=30&countryCode=BR&name=");
    for b in name.bytes() {
        write!(url, "%{b:02X}").unwrap();
    }
    let root = json(w!("geocoding-api.open-meteo.com"), &url)?;
    select(&root, name, uf).ok_or_else(|| Error::new(E_FAIL, tr("Cidade não encontrada")))
}

// Open-Meteo also returns prefix matches. Never silently switch to a longer name.
fn key(text: &str) -> String {
    text.to_lowercase()
        .chars()
        .filter(|c| c.is_alphabetic())
        .map(|c| match c {
            'á' | 'à' | 'ã' | 'â' => 'a',
            'é' | 'ê' => 'e',
            'í' => 'i',
            'ó' | 'õ' | 'ô' => 'o',
            'ú' | 'ü' => 'u',
            'ç' => 'c',
            c => c,
        })
        .collect()
}

fn select(root: &JsonObject, query: &str, uf: Option<&str>) -> Option<Place> {
    let results = root.GetNamedArray(h!("results")).ok()?;
    let wanted = key(query);
    (0..results.Size().ok()?).find_map(|i| {
        let obj = results.GetObjectAt(i).ok()?;
        let name = obj.GetNamedString(h!("name")).ok()?.to_string_lossy();
        let region = obj.GetNamedString(h!("admin1")).ok()?.to_string_lossy();
        let lat = obj.GetNamedNumber(h!("latitude")).ok()?;
        let lon = obj.GetNamedNumber(h!("longitude")).ok()?;
        if obj.GetNamedString(h!("country_code")).ok()? != "BR"
            || !obj
                .GetNamedString(h!("feature_code"))
                .ok()?
                .to_string_lossy()
                .starts_with("PPL")
            || !(-90.0..=90.0).contains(&lat)
            || !(-180.0..=180.0).contains(&lon)
            || key(&name) != wanted
            || uf.is_some_and(|u| state(u).is_none_or(|s| key(s) != key(&region)))
            || name.is_empty()
            || region.is_empty()
            || name.len() > 128
            || region.len() > 128
            || name.chars().chain(region.chars()).any(char::is_control)
        {
            return None;
        }
        Some(Place {
            label: format!("{name}, {}", uf.unwrap_or(&region)),
            lat,
            lon,
        })
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Condition {
    Clear,
    MostlyClear,
    PartlyCloudy,
    Overcast,
    Fog,
    Drizzle,
    Rain,
    Snow,
    Showers,
    Thunderstorm,
    Unknown,
}

impl Condition {
    pub fn label(self) -> &'static str {
        match self {
            Self::Clear => tr("Limpo"),
            Self::MostlyClear => tr("Poucas nuvens"),
            Self::PartlyCloudy => tr("Nuvens"),
            Self::Overcast => tr("Nublado"),
            Self::Fog => tr("Névoa"),
            Self::Drizzle => tr("Garoa"),
            Self::Rain => tr("Chuva"),
            Self::Snow => tr("Neve"),
            Self::Showers => tr("Pancadas"),
            Self::Thunderstorm => tr("Trovoada"),
            Self::Unknown => "—",
        }
    }
}

fn condition(code: f64) -> Condition {
    use Condition::*;
    if code.fract() != 0. {
        return Unknown;
    }
    match code as i32 {
        0 => Clear,
        1 => MostlyClear,
        2 => PartlyCloudy,
        3 => Overcast,
        45 | 48 => Fog,
        51 | 53 | 55..=57 => Drizzle,
        61 | 63 | 65..=67 => Rain,
        71 | 73 | 75 | 77 | 85 | 86 => Snow,
        80..=82 => Showers,
        95 | 96 | 99 => Thunderstorm,
        _ => Unknown,
    }
}

pub(crate) struct Day {
    pub date: String,
    pub condition: Condition,
    pub low: String,
    pub high: String,
    pub range: [i32; 2],
}

impl Day {
    fn new(date: String, condition: Condition, min: i32, max: i32) -> Self {
        Self {
            date,
            condition,
            low: format!("{min}°"),
            high: format!("{max}°"),
            range: [min, max],
        }
    }
}

pub(crate) struct Forecast {
    place: Place,
    pub temperature: String,
    pub today_marker: Option<i32>,
    pub condition: Condition,
    pub days: Vec<Day>,
}

impl Forecast {
    pub fn scale(&self) -> impl Fn(i32) -> f32 {
        let low = self.days.iter().map(|d| d.range[0]).min().unwrap_or(0);
        let high = self.days.iter().map(|d| d.range[1]).max().unwrap_or(0);
        move |v| {
            if low == high {
                0.5
            } else {
                (v - low) as f32 / (high - low) as f32
            }
        }
    }
}

fn parse(place: Place, root: JsonObject) -> Result<Forecast> {
    let temp = |v: f64| {
        if (-100.0..=70.0).contains(&v) {
            Ok(v.round() as i32)
        } else {
            Err(Error::new(E_FAIL, tr("Temperatura inválida")))
        }
    };
    let now = root.GetNamedObject(h!("current"))?;
    let current = temp(now.GetNamedNumber(h!("temperature_2m"))?)?;
    let sky = condition(now.GetNamedNumber(h!("weather_code"))?);
    let daily = root.GetNamedObject(h!("daily"))?;
    let low = daily.GetNamedArray(h!("temperature_2m_min"))?;
    let high = daily.GetNamedArray(h!("temperature_2m_max"))?;
    let codes = daily.GetNamedArray(h!("weather_code"))?;
    let dates = daily.GetNamedArray(h!("time"))?;
    let mut today_marker = None;
    let mut days = Vec::new();
    for i in 0..3 {
        let min = temp(low.GetNumberAt(i)?)?;
        let max = temp(high.GetNumberAt(i)?)?;
        let date = dates.GetStringAt(i)?.to_string_lossy();
        if min > max
            || date.len() != 10
            || !date.bytes().enumerate().all(|(i, b)| match i {
                4 | 7 => b == b'-',
                _ => b.is_ascii_digit(),
            })
        {
            return Err(Error::new(E_FAIL, tr("Previsão inválida")));
        }
        if i == 0 && (min..=max).contains(&current) {
            if let Ok(time) = now.GetNamedString(h!("time")) {
                let time = time.to_string_lossy();
                if time
                    .split_once('T')
                    .is_some_and(|(day, clock)| day == date && !clock.is_empty())
                {
                    today_marker = Some(current);
                }
            }
        }
        days.push(Day::new(
            format!("{}/{}", &date[8..], &date[5..7]),
            condition(codes.GetNumberAt(i)?),
            min,
            max,
        ));
    }
    Ok(Forecast {
        place,
        temperature: format!("{current}°"),
        today_marker,
        condition: sky,
        days,
    })
}

fn fetch(name: &str, known: Option<Place>) -> Result<Forecast> {
    let place = match known {
        Some(p) => p,
        None => resolve(name)?,
    };
    let url = format!("/v1/forecast?latitude={:.4}&longitude={:.4}&current=temperature_2m,weather_code&daily=weather_code,temperature_2m_max,temperature_2m_min&forecast_days=3&timezone=auto", place.lat, place.lon);
    parse(place, json(w!("api.open-meteo.com"), &url)?)
}

#[derive(Default)]
pub struct Watch {
    city: String,
    rx: Option<mpsc::Receiver<Option<Forecast>>>,
    next: Option<Instant>,
    data: Option<Forecast>,
}

impl Watch {
    pub fn update(&mut self, hwnd: HWND, name: &str, visible: bool) -> bool {
        let mut changed = self.city != name;
        if changed {
            *self = Self::default();
            if let Some(name) = city(name) {
                self.city = name;
            }
        }
        if let Some(rx) = &self.rx {
            self.data = match rx.try_recv() {
                Ok(reply) => reply,
                Err(mpsc::TryRecvError::Disconnected) => None,
                Err(mpsc::TryRecvError::Empty) => return changed,
            };
            self.next = Some(Instant::now() + if self.data.is_some() { TTL } else { RETRY });
            self.rx = None;
            changed = true;
        }
        if !visible
            || hwnd.0.is_null()
            || self.city.is_empty()
            || self.next.is_some_and(|t| t > Instant::now())
        {
            return changed;
        }
        let known = self.data.take().map(|v| v.place);
        let name = self.city.clone();
        let (tx, rx) = mpsc::channel();
        let window = hwnd.0 as usize;
        let worker = std::thread::Builder::new()
            .name("ilha-clima".into())
            .spawn(move || {
                let result = unsafe {
                    if RoInitialize(RO_INIT_MULTITHREADED).is_ok() {
                        let reply = fetch(&name, known).ok();
                        RoUninitialize();
                        reply
                    } else {
                        None
                    }
                };
                if tx.send(result).is_ok() {
                    crate::system::wake(window, READY);
                }
            });
        if worker.is_ok() {
            self.rx = Some(rx);
        } else {
            self.next = Some(Instant::now() + RETRY);
        }
        true
    }

    pub fn forecast(&self) -> Option<&Forecast> {
        self.data.as_ref()
    }

    pub fn city_name(&self) -> &str {
        self.data
            .as_ref()
            .map_or(&self.city, |data| &data.place.label)
    }

    pub fn loading(&self) -> bool {
        !self.city.is_empty() && self.data.is_none() && (self.rx.is_some() || self.next.is_none())
    }

    pub fn summary(&self) -> Option<String> {
        if self.city.is_empty() {
            return None;
        }
        Some(match &self.data {
            Some(data) => format!("{} · {}", data.temperature, data.condition.label()),
            None if self.loading() => tr("Consultando…").into(),
            None => tr("Indisponível").into(),
        })
    }

    pub fn details(&self) -> Vec<(String, String)> {
        let Some(summary) = self.summary() else {
            return vec![];
        };
        let mut rows = vec![(self.city_name().into(), summary)];
        if let Some(data) = &self.data {
            rows.extend(data.days.iter().map(|day| {
                (
                    format!("{}  ·  {}", day.date, day.condition.label()),
                    tr_format!("Mín. {}   ·   Máx. {}", day.low, day.high),
                )
            }));
        }
        rows.push((
            "Open-Meteo  ·  GeoNames".into(),
            tr("Previsão e localização  ·  CC BY").into(),
        ));
        rows
    }

    pub fn demo() -> Self {
        Self::demo_sky(Condition::Overcast)
    }

    pub fn demo_sky(condition: Condition) -> Self {
        let place = Place {
            label: "Curitiba, PR".into(),
            lat: -25.43,
            lon: -49.27,
        };
        Self {
            city: place.label.clone(),
            next: Some(Instant::now() + TTL),
            data: Some(Forecast {
                place,
                temperature: "22°".into(),
                today_marker: Some(22),
                condition,
                days: vec![
                    Day::new("18/12".into(), Condition::Overcast, 16, 26),
                    Day::new("19/12".into(), Condition::Rain, 18, 24),
                    Day::new("20/12".into(), Condition::Clear, 15, 27),
                ],
            }),
            rx: None,
        }
    }

    pub fn demo_pending(loading: bool) -> Self {
        Self {
            city: "Curitiba, PR".into(),
            next: (!loading).then(|| Instant::now() + RETRY),
            ..Default::default()
        }
    }
}

pub fn probe() -> Result<()> {
    let data = fetch("Curitiba, PR", None)?;
    println!(
        "Open-Meteo · Curitiba, PR · condição atual e {} dias recebidos.",
        data.days.len()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_explicit_valid_cities_and_visible_forecasts_request_data() {
        assert_eq!(city(" São Paulo, sp ").as_deref(), Some("São Paulo, SP"));
        for invalid in ["A", "Centro, ZZ", "Rio&x=1", "Rio\n", "123", "A,b,c"] {
            assert!(city(invalid).is_none());
        }
        let hwnd = HWND::default();
        let mut watch = Watch::default();
        assert!(!watch.update(hwnd, "", true));
        watch.update(hwnd, "Belém", false);
        assert!(watch.rx.is_none());
        let mut demo = Watch::demo();
        assert!(!demo.update(hwnd, "Curitiba, PR", true));
        assert_eq!(demo.details().len(), 5);
        demo.update(hwnd, "", true);
        assert!(demo.summary().is_none());
    }
    #[test]
    fn forecast_panel_and_accessible_details_share_the_same_data() {
        let watch = Watch::demo();
        let rows = watch.details();
        assert_eq!(watch.city_name(), "Curitiba, PR");
        assert_eq!(watch.forecast().unwrap().days.len(), 3);
        assert_eq!(rows[0].1, "22° · Nublado");
        assert_eq!(rows[2].0, "19/12  ·  Chuva");
        assert_eq!(rows[2].1, "Mín. 18°   ·   Máx. 24°");
        assert_eq!(condition(10.), Condition::Unknown);
        assert_eq!(condition(1.5), Condition::Unknown);
        assert_eq!(condition(99.), Condition::Thunderstorm);
        assert_eq!(condition(2.), Condition::PartlyCloudy);
    }

    #[test]
    fn demo_sky_changes_only_the_current_condition() {
        let rows = Watch::demo().details();
        for condition in [Condition::Clear, Condition::Rain, Condition::Thunderstorm] {
            let demo = Watch::demo_sky(condition);
            assert!(demo.rx.is_none());
            assert_eq!(demo.forecast().unwrap().condition, condition);
            assert_eq!(
                demo.summary().unwrap(),
                format!("22° · {}", condition.label())
            );
            assert_eq!(demo.details()[1..], rows[1..]);
        }
    }

    #[test]
    fn daily_scale_compares_negative_and_equal_temperatures() {
        let mut f = Watch::demo().data.unwrap();
        f.days = vec![
            Day::new(String::new(), Condition::Rain, -12, -12),
            Day::new(String::new(), Condition::Rain, -6, 0),
        ];
        let scaled = f.scale();
        assert_eq!([-12, -6, 0].map(scaled), [0., 0.5, 1.]);
        f.days.pop();
        assert_eq!(f.scale()(-12), 0.5);
    }

    #[test]
    fn preview_states_use_no_network_and_never_display_a_stale_forecast() {
        for (loading, status) in [(true, "Consultando…"), (false, "Indisponível")] {
            let mut watch = Watch::demo_pending(loading);
            assert!(!watch.update(HWND::default(), "Curitiba, PR", true));
            assert_eq!(watch.loading(), loading);
            assert!(watch.rx.is_none());
            assert!(watch.forecast().is_none());
            assert_eq!(watch.details()[0].1, status);
        }
        let mut watch = Watch::demo();
        assert!(watch.update(HWND::default(), "São Paulo, SP", false));
        assert!(watch.forecast().is_none());
        assert_eq!(watch.city_name(), "São Paulo, SP");
    }

    #[test]
    fn geocoding_rejects_wrong_state_and_missing_values_are_not_zero() {
        // Share the JSON factory lifetime with the other WinRT tests.
        let places = JsonObject::Parse(h!(r#"{"results":[{"name":"Teste","admin1":"Paraná","country_code":"BR","latitude":-25,"longitude":-49,"feature_code":"PPLA"}]}"#)).unwrap();
        assert!(select(&places, "Teste", Some("SP")).is_none());
        assert!(select(&places, "Tes", Some("PR")).is_none());
        assert_eq!(key("São Paulo"), key("sao paulo"));
        let place = select(&places, "Teste", Some("PR")).unwrap();
        let current = JsonObject::Parse(h!(
            r#"{"current":{"temperature_2m":null,"weather_code":3}}"#
        ))
        .unwrap();
        assert!(parse(place.clone(), current).is_err());
        let forecast = JsonObject::Parse(h!(r#"{"current":{"temperature_2m":21.8,"weather_code":3},"daily":{"time":["2026-12-18","2026-12-19","2026-12-20"],"weather_code":[3,61,0],"temperature_2m_min":[16,18,15],"temperature_2m_max":[26,24,27]}}"#)).unwrap();
        let parsed = parse(place.clone(), forecast.clone()).unwrap();
        assert_eq!(parsed.today_marker, None);
        let now = forecast.GetNamedObject(h!("current")).unwrap();
        for (stamp, value, expected) in [
            ("2026-12-17T23:45", 22., None),
            ("2026-12-18T10:00", 29., None),
            ("2026-12-18T10:00", 22., Some(22)),
        ] {
            use windows::Data::Json::JsonValue;
            now.SetNamedValue(
                h!("time"),
                &JsonValue::CreateStringValue(&stamp.into()).unwrap(),
            )
            .unwrap();
            now.SetNamedValue(
                h!("temperature_2m"),
                &JsonValue::CreateNumberValue(value).unwrap(),
            )
            .unwrap();
            assert_eq!(
                parse(place.clone(), forecast.clone()).unwrap().today_marker,
                expected
            );
        }
        assert_eq!(parsed.temperature, "22°");
        assert_eq!(parsed.condition, Condition::Overcast);
        assert_eq!(parsed.days[1].date, "19/12");
        assert_eq!(parsed.days[1].condition, Condition::Rain);
        assert_eq!(parsed.days[1].low, "18°");
        assert_eq!(parsed.days[1].high, "24°");
    }
}
