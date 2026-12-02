//! Program settings kept between runs in a small `key=value` file:
//! ~/.config/wireant/settings.txt, %APPDATA%\wireant\settings.txt or
//! ~/Library/Application Support/wireant/settings.txt (`WIREANT_CONFIG_DIR` overrides the folder).
//! Engines read them from any thread through [`get`]; the Preferences dialog changes them with [`set`].

use crate::model::Engine;
use std::path::PathBuf;
use std::sync::{OnceLock, RwLock};

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    /// Folder last used to open or save an antenna.
    pub last_dir: Option<PathBuf>,
    /// Antenna file last opened or saved.
    pub last_file: Option<PathBuf>,
    /// Open `last_file` at start-up instead of a blank antenna.
    pub open_last: bool,
    /// After opening an antenna file (at start-up or later), go to the Calculate tab and calculate it.
    pub calc_on_open: bool,
    /// Engine chosen at start-up (None = Galerkin). `WIREANT_ENGINE` overrides it.
    pub default_engine: Option<Engine>,
    /// An external NEC program (NEC-4, NEC-5 or another NEC-2 build) the user has a copy of.
    pub nec_path: String,
    /// Its arguments; `{in}` and `{out}` become the input and output file names.
    pub nec_args: String,
    /// Type the input and output file names on its standard input, one per line,
    /// for programs that ask for them instead of taking arguments.
    pub nec_stdin: bool,
    /// How many copies may run at once in sweeps and the optimizer (0 = one per processor thread).
    pub nec_jobs: usize,
    /// The station's Maidenhead locator, for the great circle map.
    pub locator: String,
    /// Compass bearing of the model's +x axis on the great circle map.
    pub x_bearing: f64,
    /// The antenna's position for terrain from elevation data, as typed ("lat, lon" or a locator).
    pub site: String,
    /// Terrain profiles fetched all round, and how far out (km).
    pub terrain_bearings: usize,
    pub terrain_radius_km: f64,
    /// "light", "dark", or empty to follow the system.
    pub theme: String,
    /// Advanced mode: shows the engine choices, the external NEC program and the thread counts.
    /// Off, they are hidden and keep their defaults (Galerkin, every processor thread).
    pub advanced: bool,
}

pub const DEFAULT_NEC_ARGS: &str = "{in} {out}";

impl Default for Settings {
    fn default() -> Self {
        Settings { last_dir: None, last_file: None, open_last: false, calc_on_open: false, default_engine: None, nec_path: String::new(), nec_args: DEFAULT_NEC_ARGS.into(), nec_stdin: false, nec_jobs: 0, locator: String::new(), x_bearing: 0.0, site: String::new(), terrain_bearings: 36, terrain_radius_km: 5.0, theme: String::new(), advanced: false }
    }
}

pub fn engine_key(e: Engine) -> &'static str {
    match e {
        Engine::Galerkin => "galerkin",
        Engine::Mininec => "mininec",
        Engine::Nec2 => "nec2",
        Engine::External => "external",
    }
}

pub fn engine_from_key(s: &str) -> Option<Engine> {
    match s.trim().to_ascii_lowercase().as_str() {
        // "wiremom": the engine's name until 0.12.3, in older settings and scripts
        "galerkin" | "wiremom" => Some(Engine::Galerkin),
        "mininec" => Some(Engine::Mininec),
        "nec2" | "nec" | "nec-2" => Some(Engine::Nec2),
        "external" => Some(Engine::External),
        _ => None,
    }
}

impl Settings {
    pub fn parse(text: &str) -> Settings {
        let mut s = Settings::default();
        let mut saw_advanced = false;
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else { continue };
            match k.trim() {
                "last_dir" => s.last_dir = Some(PathBuf::from(v)).filter(|p| !p.as_os_str().is_empty()),
                "last_file" => s.last_file = Some(PathBuf::from(v)).filter(|p| !p.as_os_str().is_empty()),
                "startup" => s.open_last = v.trim() == "last",
                "calc_on_open" => s.calc_on_open = v.trim() == "1" || v.trim().eq_ignore_ascii_case("true"),
                "default_engine" => s.default_engine = engine_from_key(v),
                "nec_path" => s.nec_path = v.trim().to_string(),
                "nec_args" => s.nec_args = v.trim().to_string(),
                "nec_stdin" => s.nec_stdin = v.trim() == "1" || v.trim().eq_ignore_ascii_case("true"),
                "nec_jobs" => s.nec_jobs = v.trim().parse().unwrap_or(0),
                "locator" => s.locator = v.trim().to_string(),
                "x_bearing" => s.x_bearing = v.trim().parse().unwrap_or(0.0),
                "site" => s.site = v.trim().to_string(),
                "terrain_bearings" => s.terrain_bearings = v.trim().parse().ok().filter(|&n: &usize| (1..=360).contains(&n)).unwrap_or(36),
                "terrain_radius_km" => s.terrain_radius_km = v.trim().parse().ok().filter(|&r: &f64| r > 0.0 && r <= 30.0).unwrap_or(5.0),
                "theme" => s.theme = v.trim().to_ascii_lowercase(),
                "advanced" => {
                    saw_advanced = true;
                    s.advanced = v.trim() == "1" || v.trim().eq_ignore_ascii_case("true");
                }
                _ => {}
            }
        }
        // a settings file from before advanced mode: keep the engines on show for anyone who
        // chose another start-up engine or set up an external NEC program
        if !saw_advanced {
            s.advanced = s.default_engine.is_some_and(|e| e != Engine::Galerkin) || !s.nec_path.is_empty();
        }
        s
    }

    pub fn format(&self) -> String {
        let mut t = String::new();
        if let Some(d) = &self.last_dir {
            t += &format!("last_dir={}\n", d.display());
        }
        if let Some(f) = &self.last_file {
            t += &format!("last_file={}\n", f.display());
        }
        t += &format!("startup={}\n", if self.open_last { "last" } else { "blank" });
        t += &format!("calc_on_open={}\n", self.calc_on_open as u8);
        if let Some(e) = self.default_engine {
            t += &format!("default_engine={}\n", engine_key(e));
        }
        t += &format!("nec_path={}\nnec_args={}\nnec_stdin={}\nnec_jobs={}\n", self.nec_path, self.nec_args, self.nec_stdin as u8, self.nec_jobs);
        if !self.locator.is_empty() {
            t += &format!("locator={}\n", self.locator);
        }
        if self.x_bearing != 0.0 {
            t += &format!("x_bearing={}\n", self.x_bearing);
        }
        if !self.site.is_empty() {
            t += &format!("site={}\n", self.site);
        }
        t += &format!("terrain_bearings={}\nterrain_radius_km={}\n", self.terrain_bearings, self.terrain_radius_km);
        if !self.theme.is_empty() {
            t += &format!("theme={}\n", self.theme);
        }
        t += &format!("advanced={}\n", self.advanced as u8);
        t
    }

    /// The engine to start with: the chosen one in advanced mode, otherwise none (Galerkin).
    pub fn start_engine(&self) -> Option<Engine> {
        self.default_engine.filter(|_| self.advanced)
    }

    /// Whether an external NEC program has been set and exists.
    pub fn external_ready(&self) -> bool {
        !self.nec_path.trim().is_empty() && std::path::Path::new(self.nec_path.trim()).is_file()
    }
}

pub fn path() -> Option<PathBuf> {
    // ~/.config, %APPDATA%, ~/Library/Application Support
    let base = match std::env::var_os("WIREANT_CONFIG_DIR") {
        Some(d) => PathBuf::from(d),
        None => dirs::config_dir()?.join("wireant"),
    };
    Some(base.join("settings.txt"))
}

fn store() -> &'static RwLock<Settings> {
    static S: OnceLock<RwLock<Settings>> = OnceLock::new();
    S.get_or_init(|| {
        let s = path().and_then(|p| std::fs::read_to_string(p).ok()).map(|t| Settings::parse(&t)).unwrap_or_default();
        RwLock::new(s)
    })
}

pub fn get() -> Settings {
    store().read().map(|s| s.clone()).unwrap_or_default()
}

/// Changes the settings and writes the file.
pub fn set(f: impl FnOnce(&mut Settings)) {
    let text = {
        let Ok(mut s) = store().write() else { return };
        let before = s.clone();
        f(&mut s);
        if *s == before {
            return;
        }
        s.format()
    };
    if let Some(p) = path() {
        if let Some(parent) = p.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(p, text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let s = Settings {
            last_dir: Some(PathBuf::from("/home/x/Antennas")),
            last_file: Some(PathBuf::from("/home/x/Antennas/yagi 3el.maa")),
            open_last: true,
            calc_on_open: true,
            default_engine: Some(Engine::External),
            nec_path: "/opt/nec5/nec5 x".into(),
            nec_args: "-i {in} -o {out}".into(),
            nec_stdin: true,
            nec_jobs: 4,
            locator: "IO91wm".into(),
            x_bearing: 112.5,
            site: "53.1177, -4.1302".into(),
            terrain_bearings: 72,
            terrain_radius_km: 8.5,
            theme: "dark".into(),
            advanced: true,
        };
        assert_eq!(Settings::parse(&s.format()), s);
        // the old file held only last_dir
        let old = Settings::parse("last_dir=/tmp\n");
        assert_eq!(old.last_dir, Some(PathBuf::from("/tmp")));
        assert_eq!(old.nec_args, DEFAULT_NEC_ARGS);
        assert!(!old.open_last);
        assert!(!old.calc_on_open);
        assert!(!old.advanced);
        // older files that used the other engines turn advanced mode on; an explicit choice wins
        assert!(Settings::parse("default_engine=nec2\n").advanced);
        assert!(Settings::parse("nec_path=/opt/nec5/nec5\n").advanced);
        assert!(!Settings::parse("default_engine=galerkin\nnec_path=\n").advanced);
        assert!(!Settings::parse("default_engine=nec2\nadvanced=0\n").advanced);
    }
}
