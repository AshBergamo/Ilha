//! Private profile format and migration. Keep independent of rendering and shell startup.
use super::*;
use crate::i18n::tr;
use windows::Win32::Storage::FileSystem::{
    MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
};

#[derive(Clone, Default)]
pub(super) struct Settings {
    pub(super) read_only: bool,
    pub(super) display: displays::Mode,
    pub(super) destination: displays::Destination,
    pub(super) channel: crate::updates::Channel,
    pub(super) language: crate::i18n::Language,
    pub(super) profile: options::Profile,
    pub(super) modes: crate::navigation::Modes,
    pub(super) city: String,
    pub(super) pinned: bool,
    pub(super) rules: notifications::Rules,
    pub(super) alerts: notifications::Options,
    pub(super) quiet: bool,
    pub(super) extras: extras::Preferences,
    pub(super) hotkey: usize,
}

impl Settings {
    pub(super) fn path() -> std::path::PathBuf {
        std::env::var_os("LOCALAPPDATA")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(std::env::temp_dir)
            .join("IlhaPessoal")
            .join("settings-v14.txt")
    }

    pub(super) const MAX_BYTES: u64 = 1024 * 1024;

    fn load_from(path: &std::path::Path) -> std::io::Result<Self> {
        use std::io::{ErrorKind, Read};
        let older = (2..=13)
            .rev()
            .map(|n| path.with_file_name(format!("settings-v{n}.txt")));
        for candidate in std::iter::once(path.to_owned())
            .chain(older)
            .chain([path.with_file_name("settings.txt")])
        {
            let file = match std::fs::File::open(&candidate) {
                Ok(file) => file,
                Err(err) if err.kind() == ErrorKind::NotFound => continue,
                Err(err) => return Err(err),
            };
            let mut input = String::new();
            file.take(Self::MAX_BYTES + 1).read_to_string(&mut input)?;
            if input.len() as u64 > Self::MAX_BYTES || !input.contains('=') || input.contains('\0')
            {
                return Err(ErrorKind::InvalidData.into());
            }
            let settings = Self::parse(&input);
            // Older formats may omit fields. A partial current profile could drop mute rules.
            if (candidate == path
                || candidate
                    .file_name()
                    .is_some_and(|n| n == "settings-v13.txt"))
                && input.replace("\r\n", "\n").trim_end_matches('\n')
                    != settings.encode().trim_end_matches('\n')
            {
                return Err(ErrorKind::InvalidData.into());
            }
            return Ok(settings);
        }
        Ok(Self::default())
    }

    pub(super) fn load(path: &std::path::Path) -> Self {
        report(tr("Leitura das preferências"), Self::load_from(path)).unwrap_or_else(|| Self {
            read_only: true,
            extras: extras::Preferences {
                game: false,
                heat: false,
                bluetooth: false,
                volume: false,
                downloads: false,
                codex: false,
                ..Default::default()
            },
            ..Self::default()
        })
    }

    fn parse(input: &str) -> Self {
        let mut settings = Self::default();
        let mut capsule = None;
        for line in input.lines() {
            match line.split_once('=') {
                Some(("language", "en")) => settings.language = crate::i18n::Language::English,
                Some(("language", "pt-BR")) => {
                    settings.language = crate::i18n::Language::Portuguese
                }
                Some(("display", v)) => {
                    settings.display = match v {
                        "follow" => displays::Mode::Follow,
                        "all" => displays::Mode::All,
                        key => key.parse().map(displays::Mode::Fixed).unwrap_or_default(),
                    }
                }
                Some(("alerts_on", v)) => {
                    settings.destination = match v {
                        "island" => displays::Destination::Island,
                        "active" => displays::Destination::Active,
                        "primary" => displays::Destination::Primary,
                        _ => displays::Destination::Smart,
                    }
                }
                Some(("channel", "beta")) => settings.channel = crate::updates::Channel::Beta,
                Some(("channel", "off")) => settings.channel = crate::updates::Channel::Off,
                Some(("profile", v)) => {
                    settings.profile = match v {
                        "eco" => options::Profile::Eco,
                        "balanced" => options::Profile::Balanced,
                        "visual" => options::Profile::Visual,
                        _ => options::Profile::Auto,
                    }
                }
                Some(("tabs", v)) => {
                    settings.modes = crate::navigation::Modes::parse(v).unwrap_or_default()
                }
                Some(("pinned", v)) => settings.pinned = v == "true",
                Some(("city", v)) => settings.city = crate::weather::city(v).unwrap_or_default(),
                Some(("capsule", v)) => capsule = Some(extras::Capsule::parse(v)),
                Some(("extras", v)) => settings.extras = extras::Preferences::parse(v),
                Some(("notifications", v)) => settings.alerts.enabled = v == "true",
                Some(("whatsapp", v)) => settings.alerts.whatsapp = v == "true",
                Some(("codex", v)) => settings.alerts.codex = v == "true",
                Some(("new_apps", v)) => settings.alerts.new_apps = v == "true",
                Some((key @ ("allow" | "mute"), id)) => {
                    settings.rules.set(&mut settings.alerts, id, key == "allow")
                }
                Some(("preview", v)) => settings.alerts.preview = v == "true",
                Some(("quiet", value)) => settings.quiet = value == "true",
                Some(("hotkey", value)) => {
                    settings.hotkey = value
                        .parse::<usize>()
                        .ok()
                        .filter(|&i| i < HOTKEYS.len())
                        .unwrap_or(0)
                }
                _ => {}
            }
        }
        settings.extras.capsule = capsule.unwrap_or_default();
        settings
    }

    fn encode(&self) -> String {
        let mut data = format!(
                "quiet={}\nhotkey={}\nnotifications={}\nwhatsapp={}\ncodex={}\npreview={}\nnew_apps={}\n",
                self.quiet,
                self.hotkey,
                self.alerts.enabled,
                self.alerts.whatsapp,
                self.alerts.codex,
                self.alerts.preview,
                self.alerts.new_apps
        );
        data.push_str(&format!("pinned={}\n", self.pinned));
        if let Some(city) = crate::weather::city(&self.city) {
            data.push_str(&format!("city={city}\n"));
        }
        data.push_str(&format!("extras={}\n", self.extras.encode()));
        data.push_str(&format!("capsule={}\n", self.extras.capsule.encode()));
        match self.display {
            displays::Mode::Primary => (),
            displays::Mode::Fixed(key) => data.push_str(&format!("display={key}\n")),
            displays::Mode::Follow => data.push_str("display=follow\n"),
            displays::Mode::All => data.push_str("display=all\n"),
        }
        match self.destination {
            displays::Destination::Smart => (),
            displays::Destination::Island => data.push_str("alerts_on=island\n"),
            displays::Destination::Active => data.push_str("alerts_on=active\n"),
            displays::Destination::Primary => data.push_str("alerts_on=primary\n"),
        }
        match self.channel {
            crate::updates::Channel::Stable => (),
            crate::updates::Channel::Beta => data.push_str("channel=beta\n"),
            crate::updates::Channel::Off => data.push_str("channel=off\n"),
        }
        match self.language {
            crate::i18n::Language::Windows => (),
            crate::i18n::Language::English => data.push_str("language=en\n"),
            crate::i18n::Language::Portuguese => data.push_str("language=pt-BR\n"),
        }
        match self.profile {
            options::Profile::Auto => {}
            options::Profile::Eco => data.push_str("profile=eco\n"),
            options::Profile::Balanced => data.push_str("profile=balanced\n"),
            options::Profile::Visual => data.push_str("profile=visual\n"),
        }
        if self.modes != Default::default() {
            data.push_str(&format!("tabs={}\n", self.modes.encode()));
        }
        for (id, allow) in &self.rules.0 {
            data.push_str(if *allow { "allow=" } else { "mute=" });
            data.push_str(id);
            data.push('\n');
        }
        data
    }

    pub(super) fn save(&self) -> Result<()> {
        self.save_to(&Self::path())
    }

    pub(super) fn save_to(&self, path: &std::path::Path) -> Result<()> {
        if self.read_only {
            return Err(Error::new(
                E_FAIL,
                tr("Preferências protegidas após falha de leitura"),
            ));
        }
        Self::write_file(path, &self.encode())
    }

    pub(super) fn write_file(path: &std::path::Path, data: &str) -> Result<()> {
        use std::io::Write;
        let temp = path.with_extension(format!("{}.tmp", std::process::id()));
        std::fs::create_dir_all(path.parent().unwrap())?;
        if data.len() as u64 > Self::MAX_BYTES {
            return Err(Error::new(
                E_FAIL,
                tr("Preferências excedem o limite de tamanho"),
            ));
        }
        let mut file = std::fs::File::create_new(&temp)?;
        let result = (|| {
            file.write_all(data.as_bytes())?;
            drop(file);
            let wide =
                |p: &std::path::Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
            unsafe {
                MoveFileExW(
                    PCWSTR(wide(&temp).as_ptr()),
                    PCWSTR(wide(path).as_ptr()),
                    MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
                )
            }
        })();
        if result.is_err() {
            let _ = std::fs::remove_file(temp);
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn legacy_profile_preserves_controls_and_replaces_retired_material() {
        let settings = Settings::parse("quiet=true\nmaterial=refraction\nhotkey=2");
        assert!(settings.quiet);
        assert_eq!(settings.hotkey, 2);
        assert!(!settings.alerts.enabled && !settings.alerts.preview);
        let opts =
            Settings::parse("notifications=true\nwhatsapp=false\ncodex=true\npreview=true").alerts;
        assert!(opts.active() && !opts.whatsapp && opts.codex && opts.preview);
    }

    #[test]
    fn alert_preferences_survive_restart_in_an_isolated_profile() {
        let path =
            std::env::temp_dir().join(format!("ilha-avisos-{}-teste.txt", std::process::id()));
        assert!(!path.exists() && !path.with_extension("tmp").exists());
        let mut settings = Settings::parse("quiet=true\nhotkey=2");
        assert!(!settings.pinned);
        settings.pinned = true;
        settings.city = "Curitiba, PR".into();
        settings.extras.order.rotate_right(1);
        settings.modes.0[Tab::Timers.index()] = crate::navigation::Mode::Hide;
        settings.extras.capsule.order.rotate_left(2);
        settings.extras.capsule.temps = false;
        settings.extras.bars = 2;
        settings.display = displays::Mode::Fixed(909);
        settings.destination = displays::Destination::Active;
        settings.channel = crate::updates::Channel::Off;
        settings.profile = options::Profile::Eco;
        settings.language = crate::i18n::Language::English;
        settings.extras.clock = 1;
        settings.extras.accent = 4;
        settings.extras.bluetooth = false;
        settings.alerts.enabled = true;
        settings.save_to(&path).unwrap();
        settings.alerts.whatsapp = false;
        assert!(settings.alerts.new_apps);
        settings.alerts.new_apps = false;
        settings.rules.set(&mut settings.alerts, "sample.X", true);
        settings.rules.set(&mut settings.alerts, "sample!Y", false);
        settings.save_to(&path).unwrap();
        let loaded = Settings::load(&path);
        assert!(!loaded.read_only);
        std::fs::remove_file(path).unwrap();
        assert_eq!(loaded.alerts, settings.alerts);
        assert!(loaded.pinned);
        assert_eq!(loaded.city, settings.city);
        assert_eq!(loaded.rules, settings.rules);
        assert_eq!(loaded.extras, settings.extras);
        assert_eq!(loaded.modes, settings.modes);
        assert_eq!(loaded.display, settings.display);
        assert_eq!(loaded.destination, settings.destination);
        assert_eq!(loaded.channel, settings.channel);
        assert_eq!(loaded.profile, settings.profile);
        assert_eq!(loaded.language, settings.language);
        assert!(loaded.alerts.active() && loaded.quiet && loaded.hotkey == 2);
    }

    #[test]
    fn unreadable_current_settings_never_import_or_overwrite_an_older_profile() {
        let dir = std::env::temp_dir().join(format!("ilha-migration-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join("settings-v14.txt");
        assert!(!Settings::load(&path).read_only);
        std::fs::write(dir.join("settings-v12.txt"), b"pinned=true").unwrap();
        let prior = dir.join("settings-v13.txt");
        std::fs::write(&prior, b"pinned=true").unwrap();
        assert!(Settings::load(&path).read_only);
        let v13 = Settings::parse("pinned=true").encode();
        std::fs::write(&prior, &v13).unwrap();
        let migrated = Settings::load(&path);
        assert!(!migrated.read_only && migrated.pinned);
        assert_eq!(std::fs::read_to_string(prior).unwrap(), v13);
        assert!(Settings::load(&path).pinned);
        for data in [
            vec![0xff],
            b"notifications=true\npreview=true\n".to_vec(),
            b"unknown=x\n".to_vec(),
            vec![b'='; Settings::MAX_BYTES as usize + 1],
            vec![],
        ] {
            std::fs::write(&path, &data).unwrap();
            let settings = Settings::load(&path);
            assert!(settings.read_only && !settings.pinned);
            assert!(
                !settings.alerts.enabled && !settings.extras.downloads && !settings.extras.codex
            );
            assert!(settings.save_to(&path).is_err());
            assert_eq!(std::fs::read(&path).unwrap(), data);
        }
        let temp = path.with_extension(format!("{}.tmp", std::process::id()));
        std::fs::write(&temp, b"preservar").unwrap();
        assert!(Settings::default().save_to(&path).is_err());
        assert_eq!(std::fs::read(&temp).unwrap(), b"preservar");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
