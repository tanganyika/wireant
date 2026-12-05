//! Ferrite cores: the complex permeability of the common mixes against frequency, and
//! toroid and sleeve geometry, for chokes on ferrite and wound transformers.
//!
//! A winding of N turns on a core with relative permeability μ = μ′ − jμ″ has the
//! impedance jωμ0 N² G μ = ωμ0 N² G (μ″ + jμ′), where G = h ln(OD/ID) / 2π is the
//! geometry factor of a core with a rectangular cross-section.  μ″ is the core loss: as
//! the frequency rises through a mix's ferrimagnetic resonance μ′ falls and the winding
//! becomes mostly resistive, which is what makes #31 and #43 good chokes at HF.
//!
//! The tables are Fair-Rite's published complex permeability (μ′, μ″ by an HP4284A and
//! E4991A at B < 10 gauss), resampled 12 points a decade from 10 kHz with
//! log-frequency interpolation.  At high power, a core heats and its permeability
//! changes; these are small-signal values.

use num_complex::Complex64 as C;
use serde::{Deserialize, Serialize};

const MU0: f64 = 4e-7 * std::f64::consts::PI;

/// A ferrite mix (Fair-Rite's material numbers, as Amidon's FT cores use them).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mix {
    #[serde(rename = "31")]
    M31,
    #[serde(rename = "43")]
    M43,
    #[serde(rename = "52")]
    M52,
    #[serde(rename = "61")]
    M61,
    #[serde(rename = "73")]
    M73,
    #[serde(rename = "77")]
    M77,
}

impl Mix {
    pub const ALL: [Mix; 6] = [Mix::M31, Mix::M43, Mix::M52, Mix::M61, Mix::M73, Mix::M77];

    pub fn number(self) -> u32 {
        match self {
            Mix::M31 => 31,
            Mix::M43 => 43,
            Mix::M52 => 52,
            Mix::M61 => 61,
            Mix::M73 => 73,
            Mix::M77 => 77,
        }
    }

    pub fn from_number(n: u32) -> Option<Mix> {
        Mix::ALL.into_iter().find(|m| m.number() == n)
    }

    /// What the mix is used for.
    pub fn hint(self) -> &'static str {
        match self {
            Mix::M31 => "#31: chokes from 1.8 to about 30 MHz, best on the low bands",
            Mix::M43 => "#43: chokes from about 3 to 50 MHz; the usual 49:1 and 9:1 core",
            Mix::M52 => "#52: chokes and transformers from about 10 to 100 MHz",
            Mix::M61 => "#61: low-loss transformers (μ 125) up to about 25 MHz; a poor choke below that",
            Mix::M73 => "#73: chokes on 160 and 80 m (μ 2500)",
            Mix::M77 => "#77: chokes on 160 and 80 m (μ 2000); lossy, not inductive, above 7 MHz",
        }
    }

    fn table(self) -> &'static [(f64, f64)] {
        match self {
            Mix::M31 => &M31,
            Mix::M43 => &M43,
            Mix::M52 => &M52,
            Mix::M61 => &M61,
            Mix::M73 => &M73,
            Mix::M77 => &M77,
        }
    }

    /// Complex relative permeability μ′ − jμ″ at `freq_hz`.
    pub fn mu(self, freq_hz: f64) -> C {
        let t = self.table();
        // index on the 12-a-decade grid from 10 kHz
        let x = ((freq_hz.max(1.0) / 1e4).log10() * 12.0).max(0.0);
        let i = (x.floor() as usize).min(t.len() - 2);
        let s = x - i as f64;
        let (a, b) = (t[i], t[i + 1]);
        let (re, im) = if s <= 1.0 {
            (a.0 + s * (b.0 - a.0), a.1 + s * (b.1 - a.1))
        } else {
            // past the table's end, well above the mix's resonance, both parts fall about
            // as 1/f
            let k = 10f64.powf(-(s - 1.0) / 12.0);
            (b.0 * k, b.1 * k)
        };
        C::new(re, -im.max(0.0))
    }

    /// Initial permeability (the table's first point, 10 kHz).
    pub fn mu_i(self) -> f64 {
        self.table()[0].0
    }
}

/// A ferrite core: `stack` identical toroids or sleeves, each `od` × `id` × `h` (m).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Core {
    pub mix: Mix,
    pub od: f64,
    pub id: f64,
    pub h: f64,
    /// Cores stacked on the same winding (their impedances add).
    pub stack: f64,
}

impl Default for Core {
    /// One FT240-31 (2.4 in toroid of #31).
    fn default() -> Self {
        let (_, od, id, h) = SIZES[5];
        Core { mix: Mix::M31, od, id, h, stack: 1.0 }
    }
}

/// Toroid and sleeve sizes: name, OD, ID, height or length (m).  FT sizes are Amidon's
/// names for Fair-Rite toroids; sleeves are typical slip-on beads for coax.
pub const SIZES: [(&str, f64, f64, f64); 9] = [
    ("FT37", 9.53e-3, 4.75e-3, 3.18e-3),
    ("FT50", 12.7e-3, 7.15e-3, 4.9e-3),
    ("FT82", 21.0e-3, 13.1e-3, 6.35e-3),
    ("FT114", 29.0e-3, 19.0e-3, 7.5e-3),
    ("FT140", 35.55e-3, 22.9e-3, 12.7e-3),
    ("FT240", 61.0e-3, 35.55e-3, 12.7e-3),
    ("FT290 (2.9 in)", 73.7e-3, 38.85e-3, 12.7e-3),
    ("Sleeve for RG-58", 14.3e-3, 6.35e-3, 28.6e-3),
    ("Sleeve for RG-213", 25.9e-3, 12.8e-3, 28.6e-3),
];

impl Core {
    /// The size's name if it is one of [`SIZES`] ("FT240"), else its dimensions in mm.
    pub fn size_name(&self) -> String {
        let same = |a: f64, b: f64| (a - b).abs() < 1e-5;
        SIZES
            .iter()
            .find(|s| same(s.1, self.od) && same(s.2, self.id) && same(s.3, self.h))
            .map(|s| s.0.split(" (").next().unwrap_or(s.0).to_string())
            .unwrap_or_else(|| format!("{} × {} × {} mm", crate::model::short(self.od * 1e3), crate::model::short(self.id * 1e3), crate::model::short(self.h * 1e3)))
    }

    /// "2× FT240-31".
    pub fn name(&self) -> String {
        let n = self.size_name();
        let sep = if n.starts_with("FT") { "-" } else { " #" };
        let stack = if self.stack != 1.0 { format!("{}× ", crate::model::short(self.stack)) } else { String::new() };
        format!("{stack}{n}{sep}{}", self.mix.number())
    }

    /// Geometry factor h ln(OD/ID)/2π of all the cores together (m).
    pub fn geometry(&self) -> f64 {
        if self.od > self.id && self.id > 0.0 && self.h > 0.0 { self.stack.max(0.0) * self.h * (self.od / self.id).ln() / (2.0 * std::f64::consts::PI) } else { 0.0 }
    }

    /// Inductance factor at low frequency (nH per turn²), as makers quote AL.
    pub fn al_nh(&self) -> f64 {
        MU0 * self.mix.mu_i() * self.geometry() * 1e9
    }

    /// Impedance of `turns` on the core at `freq_hz`: jωL with a complex inductance, so
    /// its real part is the core loss.
    pub fn winding_z(&self, turns: f64, freq_hz: f64) -> C {
        let w = 2.0 * std::f64::consts::PI * freq_hz;
        C::new(0.0, w * MU0 * turns * turns * self.geometry()) * self.mix.mu(freq_hz)
    }
}

/// A common-mode choke of coax (or a twisted pair) wound `turns` times through a ferrite
/// core, on the wire that stands for the outside of the shield.  The winding's
/// self-capacitance `c_pf` is across it: with the core's inductance it sets where the
/// choke resonates and blocks best.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FerriteChoke {
    pub core: Core,
    /// Times the cable passes through the core's hole (1 for a sleeve slipped on).
    pub turns: f64,
    /// Self-capacitance of the winding (pF).
    pub c_pf: f64,
}

impl Default for FerriteChoke {
    /// 7 turns of RG-58 on an FT240-31: a few kΩ from 3.5 to 21 MHz.
    fn default() -> Self {
        FerriteChoke { core: Core::default(), turns: 7.0, c_pf: 3.0 }
    }
}

impl FerriteChoke {
    pub fn impedance(&self, freq_hz: f64) -> C {
        let zl = self.core.winding_z(self.turns, freq_hz);
        let yc = C::new(0.0, 2.0 * std::f64::consts::PI * freq_hz * self.c_pf.max(0.0) * 1e-12);
        let y = if zl.norm() > 0.0 { 1.0 / zl + yc } else { C::new(1e20, 0.0) };
        if y.norm() == 0.0 { C::new(1e20, 0.0) } else { 1.0 / y }
    }

    /// "ferrite choke 7 t on FT240-31, 3 pF".
    pub fn describe(&self) -> String {
        format!("ferrite choke {} t on {}, {} pF", crate::model::short(self.turns), self.core.name(), crate::model::short(self.c_pf))
    }

    /// The frequency (MHz) where |Z| peaks, searched from 100 kHz to 1 GHz.
    pub fn peak_mhz(&self) -> f64 {
        let mut best = (0.0, 0.0);
        for i in 0..=400 {
            let f = 1e5 * 10f64.powf(i as f64 / 100.0);
            let z = self.impedance(f).norm();
            if z > best.1 {
                best = (f, z);
            }
        }
        best.0 * 1e-6
    }
}

include!("ferrite_tables.rs");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tables_match_the_data_sheets() {
        // initial permeabilities: 31 1500, 43 800, 52 250, 61 125, 73 2500, 77 2000 (±10 %)
        for (m, mu) in [(Mix::M31, 1500.0), (Mix::M43, 800.0), (Mix::M52, 250.0), (Mix::M61, 125.0), (Mix::M73, 2500.0), (Mix::M77, 2000.0)] {
            assert!((m.mu_i() / mu - 1.0).abs() < 0.1, "{m:?} {}", m.mu_i());
        }
        // points read from the CSVs: #43 at 10.19 MHz 292.6 − j340.0, #31 at 9.54 MHz 272 − j375
        let z = Mix::M43.mu(10.194e6);
        assert!((z.re - 292.6).abs() < 6.0 && (z.im + 340.0).abs() < 6.0, "{z}");
        let z = Mix::M31.mu(9.54e6);
        assert!((z.re - 272.0).abs() < 8.0 && (z.im + 375.3).abs() < 8.0, "{z}");
        // #61 stays low-loss through HF
        assert!(Mix::M61.mu(14e6).im.abs() < 5.0);
        // and beyond the tables, smoothly smaller
        for m in Mix::ALL {
            let (a, b) = (m.mu(900e6), m.mu(3e9));
            assert!(b.norm() < a.norm() && b.norm() > 0.0, "{m:?} {a} {b}");
        }
    }

    #[test]
    fn al_of_an_ft240_43() {
        // Amidon gives 1075 nH/t² for an FT240-43 (its corners are rounded: a few % less)
        let c = Core { mix: Mix::M43, ..Core::default() };
        assert!((c.al_nh() - 1075.0).abs() < 50.0, "{}", c.al_nh());
        assert_eq!(c.name(), "FT240-43");
        assert_eq!(Core { stack: 2.0, ..c }.name(), "2× FT240-43");
    }

    #[test]
    fn choke_on_31_blocks_through_hf() {
        // 7 turns on an FT240-31 (K9YC's design): a few kΩ, mostly resistive, 3.5 to 21 MHz
        let ch = FerriteChoke::default();
        for f in [3.5, 7.0, 14.0, 21.0] {
            let z = ch.impedance(f * 1e6);
            println!("{f} MHz: {z:.0} ({:.0} Ω)", z.norm());
            assert!(z.norm() > 1000.0 && z.re > 0.5 * z.norm(), "{f} MHz: {z}");
        }
        // two cores: about twice the impedance below resonance
        let two = FerriteChoke { core: Core { stack: 2.0, ..ch.core }, ..ch };
        let (a, b) = (ch.impedance(3.5e6).norm(), two.impedance(3.5e6).norm());
        assert!(b > 1.6 * a, "{a} {b}");
        println!("{}: peak {:.1} MHz", ch.describe(), ch.peak_mhz());
        assert!((3.0..20.0).contains(&ch.peak_mhz()));
    }
}
