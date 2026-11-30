//! NEC engines: the bundled public-domain nec2c (compiled by build.rs), or an external NEC
//! program the user has a copy of (File → Preferences), run as a separate process.
//! Each calculation writes a NEC card deck, runs the program and reads its report.
//! Sweeps and optimizer trials run many processes at once on the rayon thread pool.

use crate::model::*;
use crate::mom::{self, CalcResult, FullResult, Gain, Patterns};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::OnceLock;
use std::time::Instant;

static NEC2C: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/nec2c"));

pub fn available() -> bool {
    !NEC2C.is_empty()
}

/// Whether an engine can run in this copy with the current settings.
pub fn engine_available(e: Engine) -> bool {
    match e {
        Engine::Nec2 => available(),
        Engine::External => crate::settings::get().external_ready(),
        Engine::Mininec | Engine::Galerkin => true,
    }
}

fn binary() -> Result<PathBuf, String> {
    static PATH: OnceLock<Result<PathBuf, String>> = OnceLock::new();
    PATH.get_or_init(|| {
        if NEC2C.is_empty() {
            return Err("The NEC-2 engine wasn't built into this copy of the program.".into());
        }
        // ~/.cache, %LOCALAPPDATA%, ~/Library/Caches
        let base = dirs::cache_dir().unwrap_or_else(std::env::temp_dir);
        let mut h: u64 = 1469598103934665603;
        for b in NEC2C.iter().step_by(97) {
            h = (h ^ *b as u64).wrapping_mul(1099511628211);
        }
        let dir = base.join("wireant");
        let path = dir.join(format!("nec2c-{:x}-{}{}", h, NEC2C.len(), std::env::consts::EXE_SUFFIX));
        if std::fs::metadata(&path).map(|m| m.len() as usize == NEC2C.len()).unwrap_or(false) {
            return Ok(path);
        }
        std::fs::create_dir_all(&dir).map_err(|e| format!("Can't prepare the NEC-2 engine: {e}"))?;
        let tmp = dir.join(format!("nec2c-{}.part", std::process::id()));
        std::fs::write(&tmp, NEC2C).map_err(|e| format!("Can't prepare the NEC-2 engine: {e}"))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755));
        }
        std::fs::rename(&tmp, &path).map_err(|e| format!("Can't prepare the NEC-2 engine: {e}"))?;
        Ok(path)
    })
    .clone()
}

/// One GW card: part of an original wire with equal segments.
#[derive(Clone, Debug)]
struct Piece {
    wire: usize,
    tag: usize,
    nseg: usize,
    a: [f64; 3],
    b: [f64; 3],
}

struct Layout {
    /// written for NEC-5, which places sources, loads and lines at nodes, not segment centres
    nec5: bool,
    pieces: Vec<Piece>,
    /// per original wire: indices into `pieces`
    by_wire: Vec<Vec<usize>>,
    total_segs: usize,
}

fn lerp(a: [f64; 3], b: [f64; 3], t: f64) -> [f64; 3] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

/// Same segmentation as the built-in solver, grouped into runs of equal segments (one GW each).
/// A feed or load nearer a segment boundary than a segment centre (where the built-in engines
/// put it, on the node) gets one more segment in its run, because NEC-2 and NEC-4 put sources
/// at segment centres: a centre feed on an even count then sits on the middle segment of an
/// odd one, rather than half a segment to one side.  NEC-5 puts them at nodes, as the
/// built-in engines do, so for it a feed nearer a segment centre gets the extra segment
/// instead, which puts a node there.
fn layout(ant: &Antenna, lambda: f64) -> Layout {
    layout_as(ant, lambda, ant.engine == Engine::External && external_is_nec5())
}

fn layout_as(ant: &Antenna, lambda: f64, nec5: bool) -> Layout {
    let dz = if ant.ground.kind != GroundKind::Free { ant.ground.add_height } else { 0.0 };
    let buried = buried_allowed(ant);
    let mut pieces = Vec::new();
    let mut by_wire = vec![Vec::new(); ant.wires.len()];
    let mut total = 0;
    for (wi, w) in ant.wires.iter().enumerate() {
        let p1 = [w.p1[0], w.p1[1], w.p1[2] + dz];
        let p2 = [w.p2[0], w.p2[1], w.p2[2] + dz];
        let len = w.length();
        if len <= 0.0 || w.r == 0.0 {
            continue;
        }
        // Automatic segmentation (seg < 0) is MMANA's taper: very short segments at the
        // wire ends.  NEC-2 is inaccurate with a feed on such a segment (the quarter-wave
        // vertical example came out 0.25 dB above what a lossless one can reach), so
        // NEC-2 gets uniform segments at the taper's long-segment density (the seg = 0
        // rule, lambda/DM2) instead.  Explicit counts are kept.
        let seg = if w.seg < 0 { 0 } else { w.seg };
        // The external program (NEC-4 / NEC-5) gets an explicit count as it is, as EZNEC
        // gives it: the even-count and no-shorter-than-the-diameter rules are for NEC-2's
        // thin-wire kernel, and on an EZNEC model with fine segmentation they cut the
        // counts by half or more (a 432 MHz LFA went from 2328 segments to 925, moving the
        // feed impedance by 10 + j15 ohms from what EZNEC gets with the same NEC-5).
        let lens = if ant.engine == Engine::External && seg > 0 {
            vec![len / seg as f64; seg as usize]
        } else {
            mom::wire_segment_lengths(len, lambda, seg, w.r, &ant.seg)
        };
        // group equal lengths
        let mut runs: Vec<(usize, f64)> = Vec::new();
        for l in lens {
            match runs.last_mut() {
                Some((n, ll)) if (*ll - l).abs() <= 1e-9 * l.max(1e-12) => *n += 1,
                _ => runs.push((1, l)),
            }
        }
        let feeds: Vec<f64> = ant
            .sources
            .iter()
            .filter(|s| s.wire == wi)
            .map(|s| s.pos)
            .chain(ant.loads.iter().filter(|l| l.wire == wi).map(|l| l.pos))
            .chain(ant.lines.iter().flat_map(|t| [(t.a_wire, t.a_pos), (t.b_wire, t.b_pos)]).filter(|e| e.0 == wi).map(|e| e.1))
            .filter(|p| *p > 1e-9 && *p < 1.0 - 1e-9)
            .collect();
        let mut s0 = 0.0;
        for run in runs.iter_mut() {
            let run_len = run.0 as f64 * run.1;
            for f in &feeds {
                let d = f * len;
                if d > s0 && d < s0 + run_len {
                    let k = (d - s0) / run.1;
                    // NEC-2/4: within a quarter segment of a boundary (a feed at 50.5% of a
                    // wire with an even count, as EZNEC files often have, counts as central);
                    // NEC-5, which feeds at nodes: within a quarter segment of a centre
                    let off = (k - k.round()).abs();
                    let bump = if nec5 { off > 0.25 } else { off < 0.25 && k.round() > 0.0 && k.round() < run.0 as f64 };
                    if bump {
                        run.0 += 1;
                        run.1 = run_len / run.0 as f64;
                    }
                }
            }
            s0 += run_len;
        }
        let mut s = 0.0;
        for (n, l) in runs {
            let t0 = s / len;
            s += n as f64 * l;
            let t1 = (s / len).min(1.0);
            let (a, b) = (lerp(p1, p2, t0), lerp(p1, p2, t1));
            // NEC-4/5 need a segment end where a wire goes through the ground surface
            let parts = match buried.then(|| surface_split(a, b, n)).flatten() {
                Some((na, nb, m)) => vec![(na, a, m), (nb, m, b)],
                None => vec![(n, a, b)],
            };
            for (n, a, b) in parts {
                let tag = pieces.len() + 1;
                by_wire[wi].push(pieces.len());
                pieces.push(Piece { wire: wi, tag, nseg: n, a, b });
                total += n;
            }
        }
    }
    Layout { nec5, pieces, by_wire, total_segs: total }
}

/// Wires may go into the ground: the external program (NEC-4 and later) over real
/// ground.  NEC-2 can't model them.
fn buried_allowed(ant: &Antenna) -> bool {
    ant.engine == Engine::External && ant.ground.kind == GroundKind::Real
}

/// Where a run of `n` equal segments from `a` to `b` crosses z = 0 (strictly inside):
/// the segment counts on each side, in proportion and at least one each (a single
/// segment becomes two), and the crossing point.  None when it doesn't cross.
fn surface_split(a: [f64; 3], b: [f64; 3], n: usize) -> Option<(usize, usize, [f64; 3])> {
    const EPS: f64 = 1e-6;
    if !((a[2] > EPS && b[2] < -EPS) || (a[2] < -EPS && b[2] > EPS)) {
        return None;
    }
    let t = a[2] / (a[2] - b[2]);
    let na = ((t * n as f64).round() as usize).clamp(1, n.saturating_sub(1).max(1));
    let mut m = lerp(a, b, t);
    m[2] = 0.0;
    Some((na, n.saturating_sub(na).max(1), m))
}

/// (tag, segment) of the segment whose centre is closest to `pos` along wire `wire`.
/// Where a source, load or line end at `pos` along `wire` goes in the deck: (tag, field).
/// For NEC-2 and NEC-4 the field is the segment (from 1) whose centre is nearest.  For NEC-5
/// it is the nearest node, the boundary at the end of segment n, with node 0 (a GW's
/// start) written -1 as NEC-5 reads it.  Nodes inside the wire come first; its two ends
/// only when it has no other.
fn locate(ant: &Antenna, lay: &Layout, wire: usize, pos: f64) -> Option<(usize, i64)> {
    let w = ant.wires.get(wire)?;
    let target = lerp(w.p1, w.p2, pos);
    let dz = if ant.ground.kind != GroundKind::Free { ant.ground.add_height } else { 0.0 };
    let target = [target[0], target[1], target[2] + dz];
    let dist = |c: [f64; 3]| (0..3).map(|i| (c[i] - target[i]).powi(2)).sum::<f64>();
    let list = lay.by_wire.get(wire)?;
    // candidates: (point, tag, field)
    let mut cands: Vec<([f64; 3], usize, i64)> = Vec::new();
    if lay.nec5 {
        // A wire end joined to another wire, or standing on the ground, is a node an object
        // can sit at too (EZNEC puts a base feed there, at z = 0); a free end isn't.
        let tol = 1e-6 * w.length().max(1.0);
        let joined = |pt: [f64; 3]| {
            (ant.ground.kind != GroundKind::Free && pt[2].abs() <= tol)
                || lay.pieces.iter().filter(|q| q.wire != wire).any(|q| [q.a, q.b].iter().any(|e| (0..3).all(|i| (e[i] - pt[i]).abs() <= tol)))
        };
        if let (Some(&f), Some(&l)) = (list.first(), list.last()) {
            let (first, last) = (&lay.pieces[f], &lay.pieces[l]);
            if joined(first.a) {
                cands.push((first.a, first.tag, -1));
            }
            if joined(last.b) {
                cands.push((last.b, last.tag, last.nseg as i64));
            }
        }
        for (j, &pi) in list.iter().enumerate() {
            let p = &lay.pieces[pi];
            // a piece's end inside the wire is a node of it too (the next piece starts there)
            let last = if j + 1 < list.len() { p.nseg } else { p.nseg - 1 };
            cands.extend((1..=last).map(|k| (lerp(p.a, p.b, k as f64 / p.nseg as f64), p.tag, k as i64)));
        }
        if cands.is_empty() {
            // a one-segment wire: only its ends
            for &pi in list {
                let p = &lay.pieces[pi];
                cands.push((p.a, p.tag, -1));
                cands.push((p.b, p.tag, p.nseg as i64));
            }
        }
    } else {
        for &pi in list {
            let p = &lay.pieces[pi];
            cands.extend((0..p.nseg).map(|k| (lerp(p.a, p.b, (k as f64 + 0.5) / p.nseg as f64), p.tag, k as i64 + 1)));
        }
    }
    cands.into_iter().map(|(c, t, f)| (dist(c), t, f)).min_by(|x, y| x.0.total_cmp(&y.0)).map(|b| (b.1, b.2))
}

fn num(x: f64) -> String {
    format!("{:.7E}", x)
}

/// The second ground medium as NEC-2 sees it: (RP mode 2 linear / 3 circular,
/// rotation in degrees).  NEC-2's linear cliff runs parallel to Y at x = CLT, so
/// for another bearing the structure is turned by -bearing (GM) and the pattern
/// back by +bearing.
fn second_medium(ant: &Antenna) -> Option<(u8, f64)> {
    let s = &ant.ground.second;
    (s.enabled && ant.ground.kind != GroundKind::Free).then(|| if s.circle { (3, 0.0) } else { (2, s.bearing_deg) })
}

/// Runs a deck with these RP cards; pattern azimuths in the antenna's own frame.
fn run_deck(ant: &Antenna, lay: &Layout, freq_mhz: f64, rps: &[String]) -> Result<Report, String> {
    let mut rep = parse(&run(&deck(ant, lay, freq_mhz, rps)?, ant.engine)?)?;
    // the cards asked for azimuths shifted by -rot, so this lands back on them
    if let Some((_, rot)) = second_medium(ant).filter(|s| s.1 != 0.0) {
        for p in rep.pattern.iter_mut() {
            p[1] += rot;
        }
    }
    Ok(rep)
}

fn deck(ant: &Antenna, lay: &Layout, freq_mhz: f64, rps: &[String]) -> Result<String, String> {
    if !ant.plates.is_empty() {
        // NEC patches only model closed surfaces (MFIE)
        return Err("Plates need the Galerkin engine: NEC's patches only model closed surfaces, not thin plates.".into());
    }
    if lay.pieces.is_empty() {
        return Err("There are no wires.".into());
    }
    if ant.sources.is_empty() {
        return Err("There is no source.".into());
    }
    let grounded = ant.ground.kind != GroundKind::Free;
    let buried = buried_allowed(ant);
    // over ground, ends a hair below z = 0 sit on the ground plane
    let zc = |z: f64| if grounded && z < 0.0 && (!buried || z > -1e-6) { 0.0 } else { z };
    let mut d = String::from("CM generated by wireant\nCE\n");
    for p in &lay.pieces {
        if buried && p.a[2].abs() <= 1e-6 && p.b[2].abs() <= 1e-6 {
            return Err(format!(
                "Wire {} lies in the ground surface, which NEC can't model. Put it a little into the soil (Z = -0.01 m, say) and join it to the rest with a short wire, or use the Galerkin engine, which does this itself.",
                p.wire + 1
            ));
        }
        if grounded && !buried && (p.a[2] < -1e-6 || p.b[2] < -1e-6) {
            return Err(format!("Antenna or part of antenna is under ground. Increase height! (wire {})", p.wire + 1));
        }
        let r = ant.wires[p.wire].r.abs();
        d += &format!(
            "GW {} {} {} {} {} {} {} {} {}\n",
            p.tag, p.nseg, num(p.a[0]), num(p.a[1]), num(zc(p.a[2])), num(p.b[0]), num(p.b[1]), num(zc(p.b[2])), num(r)
        );
    }
    let second = second_medium(ant);
    if let Some((_, rot)) = second.filter(|s| s.1 != 0.0) {
        d += &format!("GM 0 0 0 0 {} 0 0 0 0\n", num(-rot));
    }
    // GE -1 when wires go into the soil, GE 1 for a structure above ground (touching it
    // or not), as EZNEC writes them for NEC-4.2 and NEC-5.  EZNEC also gives those two a
    // second field of -1, so the external program gets it as well.
    let below = buried && lay.pieces.iter().any(|p| p.a[2] < -1e-6 || p.b[2] < -1e-6);
    let ge = if below { -1 } else if grounded { 1 } else { 0 };
    d += &if ant.engine == Engine::External { format!("GE {ge} -1\n") } else { format!("GE {ge}\n") };
    match ant.ground.kind {
        GroundKind::Free => {}
        GroundKind::Perfect => d += "GN 1\n",
        GroundKind::Real => d += &format!("GN 2 0 0 0 {} {}\n", num(ant.ground.eps_r), num(ant.ground.sigma_ms * 1e-3)),
    }
    if second.is_some() {
        let s = &ant.ground.second;
        d += &format!("GD 0 0 0 0 {} {} {} {}\n", num(s.eps_r), num(s.sigma_ms * 1e-3), num(s.distance.max(0.0)), num(s.drop.max(0.0)));
    }
    if let Some((sig, mu_r)) = ant.material.conduction(ant.user_rho, ant.user_mu) {
        // NEC has no permeability: the same skin-effect loss needs σ/μr
        d += &format!("LD 5 0 0 0 {}\n", num(sig / mu_r));
    }
    // insulated wires: distributed series inductance per metre (LD 2), same model as the built-in solver
    for p in &lay.pieces {
        let lp = ant.wires[p.wire].insulation_l_per_m();
        if lp > 0.0 {
            d += &format!("LD 2 {} 0 0 0 {} 0\n", p.tag, num(lp));
        }
    }
    for l in &ant.loads {
        let (tag, seg) = locate(ant, lay, l.wire, l.pos).ok_or_else(|| format!("Load on wire {} has no place to sit.", l.wire + 1))?;
        let z = l.impedance(freq_mhz * 1e6);
        if lay.nec5 {
            d += &format!("LD 4 {} {} 0 {} {}\n", tag, seg, num(z.re), num(z.im));
        } else {
            d += &format!("LD 4 {} {} {} {} {}\n", tag, seg, seg, num(z.re), num(z.im));
        }
    }
    // transmission lines: NEC-2 lines travel at c, so a velocity factor becomes a
    // longer electrical length; negative Z0 = reversed
    for t in &ant.lines {
        let (ta, sa) = locate(ant, lay, t.a_wire, t.a_pos).ok_or_else(|| format!("Transmission line end on wire {} has no place to sit.", t.a_wire + 1))?;
        let (tb, sb) = locate(ant, lay, t.b_wire, t.b_pos).ok_or_else(|| format!("Transmission line end on wire {} has no place to sit.", t.b_wire + 1))?;
        let at = |w: usize, f: f64| -> [f64; 3] {
            let w = &ant.wires[w];
            [0, 1, 2].map(|i| w.p1[i] + (w.p2[i] - w.p1[i]) * f)
        };
        let len = if t.length > 0.0 {
            t.length
        } else {
            let (p, q) = (at(t.a_wire, t.a_pos), at(t.b_wire, t.b_pos));
            (0..3).map(|i| (p[i] - q[i]).powi(2)).sum::<f64>().sqrt()
        };
        let (_, ya, yb) = t.part_admittances(freq_mhz * 1e6);
        if let Some((y11, y12, y22)) = t.network(freq_mhz * 1e6) {
            // a lumped series part or a transformer as an admittance-matrix network
            d += &format!("NT {} {} {} {} {} {} {} {} {} {}\n", ta, sa, tb, sb, num(y11.re), num(y11.im), num(y12.re), num(y12.im), num(y22.re), num(y22.im));
            continue;
        }
        let z0 = if t.reversed { -t.z0.abs() } else { t.z0.abs() };
        d += &format!("TL {} {} {} {} {} {} {} {} {} {}\n", ta, sa, tb, sb, num(z0), num(len / t.vf.max(1e-6)), num(ya.re), num(ya.im), num(yb.re), num(yb.im));
    }
    for s in &ant.sources {
        let (tag, seg) = locate(ant, lay, s.wire, s.pos).ok_or_else(|| format!("Source on wire {} has no place to sit.", s.wire + 1))?;
        let v = num_complex::Complex64::from_polar(s.volts, s.phase_deg.to_radians());
        d += &format!("EX 0 {} {} 0 {} {}\n", tag, seg, num(v.re), num(v.im));
    }
    d += &format!("FR 0 1 0 0 {} 0\n", num(freq_mhz));
    if rps.is_empty() {
        d += "XQ\n";
    }
    for rp in rps {
        match second {
            // cliff mode, and the azimuths in the rotated frame
            Some((mode, rot)) => {
                let mut t: Vec<String> = rp.split_whitespace().map(String::from).collect();
                t[1] = mode.to_string();
                if rot != 0.0 {
                    let phis: f64 = t[6].parse().unwrap_or(0.0);
                    t[6] = num(phis - rot);
                }
                d += &t.join(" ");
            }
            None => d += rp,
        }
        d += "\n";
    }
    d += "EN\n";
    Ok(d)
}

fn run(deck: &str, engine: Engine) -> Result<String, String> {
    static N: AtomicU64 = AtomicU64::new(0);
    let dir = std::env::temp_dir().join(format!("wireant-nec-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let res = std::fs::write(dir.join("in.nec"), deck)
        .map_err(|e| e.to_string())
        .and_then(|_| if engine == Engine::External { run_external(&dir, deck, true) } else { run_nec2c(&dir) });
    let _ = std::fs::remove_dir_all(&dir);
    res
}

fn no_window(cmd: &mut std::process::Command) {
    #[cfg(windows)]
    {
        // don't flash a console window for each calculation
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let _ = cmd;
}

fn run_nec2c(dir: &std::path::Path) -> Result<String, String> {
    let bin = binary()?;
    // nec2c takes file names of at most 75 characters, so run it in the folder
    let mut cmd = std::process::Command::new(&bin);
    cmd.current_dir(dir).arg("-iin.nec").arg("-oout.txt").stdin(std::process::Stdio::null());
    no_window(&mut cmd);
    let res = cmd.output();
    let text = std::fs::read_to_string(dir.join("out.txt")).unwrap_or_default();
    let o = res.map_err(|e| format!("Couldn't start the NEC-2 engine: {e}"))?;
    if !o.status.success() || !text.contains(REPORT_MARK) {
        let msg = String::from_utf8_lossy(&o.stderr).trim().to_string();
        return Err(format!("NEC-2 stopped: {}", if msg.is_empty() { tail(&text) } else { msg }));
    }
    Ok(text)
}

const REPORT_MARK: &str = "ANTENNA INPUT PARAMETERS";

fn tail(text: &str) -> String {
    text.lines().rev().filter(|l| !l.trim().is_empty()).take(4).collect::<Vec<_>>().into_iter().rev().map(str::trim).collect::<Vec<_>>().join(" ")
}

/// Where the last external run's input, output and messages are kept, for checking
/// what the program made of the deck.
pub fn external_last_dir() -> PathBuf {
    dirs::cache_dir().unwrap_or_else(std::env::temp_dir).join("wireant").join("external-nec-last")
}

/// Limits how many copies of the external program run at once.
struct Slots {
    used: std::sync::Mutex<usize>,
    freed: std::sync::Condvar,
}

struct Slot(&'static Slots);

impl Drop for Slot {
    fn drop(&mut self) {
        if let Ok(mut n) = self.0.used.lock() {
            *n -= 1;
        }
        self.0.freed.notify_one();
    }
}

fn take_slot(limit: usize) -> Slot {
    static S: Slots = Slots { used: std::sync::Mutex::new(0), freed: std::sync::Condvar::new() };
    let mut n = S.used.lock().unwrap_or_else(|e| e.into_inner());
    while *n >= limit.max(1) {
        n = S.freed.wait(n).unwrap_or_else(|e| e.into_inner());
    }
    *n += 1;
    Slot(&S)
}

/// Whether the external program is NEC-5, which reads the second field of EX, LD 4, TL and
/// NT as a node rather than a segment.  Found once by running a small dipole deck through
/// it and reading which NEC its report says it is, then kept until the program, its
/// arguments or the file itself change.  A program that can't be asked counts as NEC-4.
pub fn external_is_nec5() -> bool {
    static CACHE: std::sync::Mutex<Option<(String, bool)>> = std::sync::Mutex::new(None);
    let s = crate::settings::get();
    let prog = s.nec_path.trim().to_string();
    let Ok(meta) = std::fs::metadata(&prog) else { return false };
    let stamp = meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_nanos()).unwrap_or(0);
    let key = format!("{prog}\n{}\n{}\n{}\n{stamp}", s.nec_args, s.nec_stdin, meta.len());
    let mut c = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((k, v)) = c.as_ref() {
        if *k == key {
            return *v;
        }
    }
    // valid in both dialects: segment 3 of 5, or node 3
    const PROBE: &str = "CM wireant: which NEC is this?\nCE\nGW 1 5 0 -0.25 0 0 0.25 0 0.001\nGE 0\nEX 0 1 3 0 1 0\nFR 0 1 0 0 299.8 0\nXQ\nEN\n";
    static N: AtomicU64 = AtomicU64::new(0);
    let dir = std::env::temp_dir().join(format!("wireant-probe-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
    let answer = std::fs::create_dir_all(&dir)
        .ok()
        .and_then(|_| std::fs::write(dir.join("in.nec"), PROBE).ok())
        .and_then(|_| run_external(&dir, PROBE, false).ok())
        .map(|report| is_nec5_report(&report));
    let _ = std::fs::remove_dir_all(&dir);
    match answer {
        Some(v) => {
            *c = Some((key, v));
            v
        }
        // not cached: the calculation itself will say what is wrong with the program
        None => false,
    }
}

/// A NEC-5 report names itself in its banner ("NUMERICAL ELECTROMAGNETICS CODE (NEC-5)").
fn is_nec5_report(text: &str) -> bool {
    text.lines().take(60).any(|l| l.contains("ELECTROMAGNETICS CODE") && l.contains("NEC-5"))
}

/// Runs the user's own NEC program (File → Preferences) in `dir` on in.nec.  The report is
/// taken from out.txt, any other file it wrote, or its standard output, whichever has one.
fn run_external(dir: &std::path::Path, deck: &str, keep_last: bool) -> Result<String, String> {
    use std::io::Write;
    use std::process::Stdio;
    let s = crate::settings::get();
    let prog = s.nec_path.trim();
    if prog.is_empty() {
        return Err("No external NEC program is set: choose it under File → Preferences.".into());
    }
    if !std::path::Path::new(prog).is_file() {
        return Err(format!("The external NEC program {prog} wasn't found: check File → Preferences."));
    }
    let args = if s.nec_args.trim().is_empty() && !s.nec_stdin { crate::settings::DEFAULT_NEC_ARGS } else { s.nec_args.as_str() };
    let _slot = take_slot(if s.nec_jobs == 0 { usize::MAX } else { s.nec_jobs });
    let mut cmd = std::process::Command::new(prog);
    cmd.current_dir(dir)
        .args(args.split_whitespace().map(|a| a.replace("{in}", "in.nec").replace("{out}", "out.txt")))
        .stdin(if s.nec_stdin { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    no_window(&mut cmd);
    let mut child = cmd.spawn().map_err(|e| format!("Couldn't start the external NEC program {prog}: {e}"))?;
    if let Some(mut si) = child.stdin.take() {
        // programs that ask for the file names read them here; it may not ask at all
        let _ = si.write_all(b"in.nec\nout.txt\n");
    }
    let o = child.wait_with_output().map_err(|e| format!("The external NEC program failed: {e}"))?;
    let stdout = String::from_utf8_lossy(&o.stdout).to_string();
    let stderr = String::from_utf8_lossy(&o.stderr).to_string();
    let out = std::fs::read_to_string(dir.join("out.txt")).unwrap_or_default();
    let report = if out.contains(REPORT_MARK) {
        Some(out.clone())
    } else {
        // some programs choose their own output name
        let mut other: Vec<PathBuf> = std::fs::read_dir(dir)
            .map(|rd| rd.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.is_file() && p.file_name().is_some_and(|n| n != "in.nec")).collect())
            .unwrap_or_default();
        other.sort();
        other
            .iter()
            .filter_map(|p| std::fs::read(p).ok())
            .map(|b| String::from_utf8_lossy(&b).to_string())
            .find(|t| t.contains(REPORT_MARK))
            .or_else(|| stdout.contains(REPORT_MARK).then(|| stdout.clone()))
    };
    // keep the last run so its input and output can be looked at (and sent on)
    let keep = external_last_dir();
    if keep_last && std::fs::create_dir_all(&keep).is_ok() {
        let _ = std::fs::write(keep.join("in.nec"), deck);
        let _ = std::fs::write(keep.join("out.txt"), report.as_deref().unwrap_or(&out));
        let _ = std::fs::write(keep.join("stdout.txt"), &stdout);
        let _ = std::fs::write(keep.join("stderr.txt"), &stderr);
    }
    report.ok_or_else(|| {
        let why = [tail(&stderr), tail(&stdout), tail(&out)].into_iter().find(|t| !t.is_empty()).unwrap_or_default();
        format!(
            "The external NEC program gave no report this program can read ({}{}). Its input, output and messages are kept in {}.",
            o.status,
            if why.is_empty() { String::new() } else { format!(": {why}") },
            keep.display()
        )
    })
}

/// All numbers on a line (handles fields that touch, like "1.0E+00-2.0E-01").
fn numbers(line: &str) -> Vec<f64> {
    let b = line.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c.is_ascii_digit() || ((c == b'-' || c == b'+' || c == b'.') && i + 1 < b.len() && (b[i + 1].is_ascii_digit() || b[i + 1] == b'.')) {
            let st = i;
            i += 1;
            while i < b.len() {
                let d = b[i];
                if d.is_ascii_digit() || d == b'.' {
                    i += 1;
                } else if (d == b'E' || d == b'e') && i + 1 < b.len() {
                    i += 1;
                    if b[i] == b'-' || b[i] == b'+' {
                        i += 1;
                    }
                } else {
                    break;
                }
            }
            if let Ok(v) = line[st..i].parse::<f64>() {
                out.push(v);
            }
        } else {
            i += 1;
        }
    }
    out
}

/// Rows of a report table that starts `skip` lines after a heading line.
fn table<'a>(text: &'a str, heading: &str, skip: usize) -> Vec<Vec<&'a str>> {
    let lines: Vec<&str> = text.lines().collect();
    let mut blocks = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        if lines[i].contains(heading) {
            let mut rows = Vec::new();
            let mut j = i + 1 + skip;
            while j < lines.len() && !lines[j].trim().is_empty() {
                rows.push(lines[j]);
                j += 1;
            }
            blocks.push(rows);
            i = j;
        } else {
            i += 1;
        }
    }
    blocks
}

struct Report {
    z: num_complex::Complex64,
    /// every source's impedance, in the order of the EX cards
    z_all: Vec<num_complex::Complex64>,
    seg_cur: Vec<f64>,
    /// the same currents as complex numbers (real, imaginary: the seventh and eighth fields)
    seg_cur_c: Vec<num_complex::Complex64>,
    /// (theta, phi, vert dB, hor dB, total dB)
    pattern: Vec<[f64; 5]>,
    /// POWER BUDGET: input power and the losses (W)
    p_in: f64,
    losses: Vec<(&'static str, f64)>,
}

/// The POWER BUDGET lines: NEC-2 has STRUCTURE LOSS (wires and loads) and NETWORK LOSS,
/// NEC-5 a WIRE LOSS that includes the loads.
fn power_budget(text: &str) -> (f64, Vec<(&'static str, f64)>) {
    let lines: Vec<&str> = text.lines().collect();
    let Some(i) = lines.iter().position(|l| l.contains("POWER BUDGET")) else { return (0.0, vec![]) };
    let (mut p_in, mut losses) = (0.0, vec![]);
    for l in lines.iter().skip(i + 1).take(10) {
        let Some((k, v)) = l.split_once('=') else { continue };
        let Some(&w) = numbers(v).first() else { continue };
        match k.trim().to_ascii_uppercase().as_str() {
            "INPUT POWER" => p_in = w,
            "STRUCTURE LOSS" | "WIRE LOSS" => losses.push(("Wires and loads", w)),
            "NETWORK LOSS" if w > 0.0 => losses.push(("Lines and networks", w)),
            _ => {}
        }
    }
    (p_in, losses)
}

fn parse(text: &str) -> Result<Report, String> {
    let inp = table(text, "ANTENNA INPUT PARAMETERS", 2);
    // the first line of figures: NEC-5 has a blank line more than NEC-2 above the headings
    let block = inp.first().ok_or("NEC gave no input impedance.")?;
    // counted from the end: NEC-5 adds a source-type column after the segment number
    // (TAG SEG [TYPE] V I Z Y POWER)
    let z_all: Vec<num_complex::Complex64> =
        block.iter().map(|r| numbers(r)).filter(|n| n.len() >= 11).map(|n| num_complex::Complex64::new(n[n.len() - 5], n[n.len() - 4])).collect();
    let z = *z_all.first().ok_or("NEC's input impedance couldn't be read.")?;
    // NEC-2: "CURRENTS AND LOCATION"; NEC-5: "Wire Currents" with a note on the lengths
    // above the headings. Both have the magnitude in the ninth field.
    let seg_cur = table(text, "CURRENTS AND LOCATION", 4)
        .into_iter()
        .chain(table(text, "- Wire Currents -", 5))
        .next()
        .map(|rows| rows.iter().map(|r| numbers(r)).filter(|v| v.len() >= 10).collect::<Vec<_>>())
        .unwrap_or_default();
    let seg_cur_c = seg_cur.iter().map(|v| num_complex::Complex64::new(v[6], v[7])).collect();
    let seg_cur = seg_cur.iter().map(|v| v[8]).collect();
    let mut pattern = Vec::new();
    for block in table(text, "RADIATION PATTERNS", 4) {
        for r in block {
            let v = numbers(r);
            if v.len() >= 5 {
                pattern.push([v[0], v[1], v[2], v[3], v[4]]);
            }
        }
    }
    let (p_in, losses) = power_budget(text);
    Ok(Report { z, z_all, seg_cur, seg_cur_c, pattern, p_in, losses })
}

fn lin(db: f64) -> f64 {
    if db <= -999.0 { 0.0 } else { 10f64.powf(db / 10.0) }
}

fn gain_of(p: &[f64; 5]) -> Gain {
    Gain { total: lin(p[4]), hor: lin(p[3]), ver: lin(p[2]) }
}

/// Front gain, its direction and the rear-range F/B from a list of (az, el, gain).
fn front_back(pts: &[(f64, f64, Gain)], ant: &Antenna, grounded: bool) -> (f64, f64, Gain, f64) {
    let (az, el, g) = pts
        .iter()
        .cloned()
        .fold((0.0, 0.0, Gain { total: -1.0, ..Default::default() }), |b, x| if x.2.total > b.2.total { x } else { b });
    let back_az = (az + 180.0) % 360.0;
    let ang = |a: f64, b: f64| {
        let d = (a - b).rem_euclid(360.0);
        d.min(360.0 - d)
    };
    let in_rear = |a: f64, e: f64| -> bool {
        if ant.fb_az <= 0.0 && ant.fb_el <= 0.0 {
            return ang(a, back_az) < 1.6 && (e - el).abs() < 1.6;
        }
        let el_ok = if grounded { e >= el.min(ant.fb_el) && e <= ant.fb_el.max(el) } else { (e - el).abs() <= ant.fb_el / 2.0 + 1e-9 };
        ang(a, back_az) <= ant.fb_az / 2.0 + 1e-9 && el_ok
    };
    let rear = pts.iter().filter(|p| in_rear(p.0, p.1)).map(|p| p.2.total).fold(0.0, f64::max);
    let fb = mom::db(g.total) - mom::db(rear);
    (az, el, g, fb)
}

fn grid_rp(grounded: bool) -> (String, Vec<f64>) {
    // theta from the zenith; 3° grid like the built-in 3D pattern
    let n_th = if grounded { 31 } else { 61 };
    (format!("RP 0 {} 120 1000 0 0 3 3", n_th), (0..n_th).map(|i| 90.0 - 3.0 * i as f64).collect())
}

fn result(ant: &Antenna, freq_mhz: f64, lay: &Layout, rep: &Report, need_far: bool, t_total: f64) -> (CalcResult, Vec<(f64, f64, Gain)>) {
    let grounded = ant.ground.kind != GroundKind::Free;
    let pts: Vec<(f64, f64, Gain)> = rep.pattern.iter().map(|p| (p[1].rem_euclid(360.0), 90.0 - p[0], gain_of(p))).collect();
    let (mut ga, mut fb, mut az, mut el, mut hp) = (f64::NAN, f64::NAN, 0.0, 0.0, true);
    if need_far && !pts.is_empty() {
        let (a, e, g, f) = front_back(&pts, ant, grounded);
        ga = mom::db(g.total);
        fb = f;
        az = a;
        el = e;
        hp = g.hor >= g.ver;
    }
    let r = CalcResult {
        freq_mhz,
        z: rep.z,
        swr: mom::swr(rep.z, ant.z0),
        eff: f64::NAN,
        ga_dbi: ga,
        fb_db: fb,
        az_max: az,
        el_max: el,
        horizontal_pol: hp,
        ground: ant.ground.kind,
        add_height: ant.ground.add_height,
        material: ant.material,
        threads: 1,
        n_unknowns: lay.total_segs,
        n_segs: lay.total_segs,
        t_total_ms: t_total,
        t_fill_ms: 0.0,
        t_solve_ms: t_total,
        t_far_ms: 0.0,
    };
    (r, pts)
}

/// NEC-2 cannot model current flowing from a wire into lossy ground: its impedance is
/// meaningless then (259 − j232 Ω for a quarter-wave vertical on average ground).
pub const NEC2_GROUND_CONNECTED: &str = "Wires connect to the real ground: NEC-2 cannot model a connection into lossy ground, so its impedance and gain are not reliable. Use perfect ground, raise the wires above the ground, or use the MININEC or Galerkin engine.";

/// Impedance (and, with `need_far`, gain and F/B from a 3° grid) at one frequency.
pub fn quick(ant: &Antenna, freq_mhz: f64, seg_freq_mhz: f64, need_far: bool) -> Result<CalcResult, String> {
    let t = Instant::now();
    let lay = layout(ant, 299.792458 / seg_freq_mhz);
    let grounded = ant.ground.kind != GroundKind::Free;
    let rps = if need_far { vec![grid_rp(grounded).0] } else { vec![] };
    let rep = run_deck(ant, &lay, freq_mhz, &rps)?;
    Ok(result(ant, freq_mhz, &lay, &rep, need_far, t.elapsed().as_secs_f64() * 1e3).0)
}

/// Every source's impedance (no pattern), for working out current sources.
pub fn source_impedances(ant: &Antenna, freq_mhz: f64, seg_freq_mhz: f64) -> Result<Vec<num_complex::Complex64>, String> {
    let lay = layout(ant, 299.792458 / seg_freq_mhz);
    Ok(run_deck(ant, &lay, freq_mhz, &[])?.z_all)
}

/// Full calculation for the Calculate tab: a 3° grid (3D pattern, maximum, F/B), then 1° cuts.
pub fn calculate(ant: &Antenna, prog: &crate::progress::Progress) -> Result<FullResult, String> {
    let t = Instant::now();
    // two runs: the 3° grid, then the 1° cuts
    prog.stage(if ant.engine == Engine::External { "Running the external NEC program" } else { "Running NEC-2" }, 2);
    let f = ant.freq_mhz;
    let lay = layout(ant, ant.lambda());
    let grounded = ant.ground.kind != GroundKind::Free;
    let (grid_card, grid_els) = grid_rp(grounded);
    let rep = run_deck(ant, &lay, f, &[grid_card])?;
    prog.tick();
    prog.check()?;
    let t1 = t.elapsed().as_secs_f64() * 1e3;
    let (mut res, pts) = result(ant, f, &lay, &rep, true, t1);
    // 1° cuts through the maximum
    let th_max = 90.0 - res.el_max;
    let az = res.az_max;
    let n_th = if grounded { 91 } else { 181 };
    let cards = vec![
        format!("RP 0 1 361 1000 {} 0 0 1", num(th_max)),
        format!("RP 0 {} 1 1000 0 {} 1 0", n_th, num(az)),
        format!("RP 0 {} 1 1000 0 {} 1 0", n_th, num((az + 180.0) % 360.0)),
    ];
    let t2 = Instant::now();
    let cut = run_deck(ant, &lay, f, &cards)?;
    prog.tick();
    let az_cut: Vec<(f64, Gain)> = cut.pattern.iter().take(361).map(|p| (p[1], gain_of(p))).collect();
    let front: Vec<&[f64; 5]> = cut.pattern.iter().skip(361).take(n_th).collect();
    let back: Vec<&[f64; 5]> = cut.pattern.iter().skip(361 + n_th).take(n_th).collect();
    // t: 0 = front horizon, 90 = zenith, 180 = back horizon, then below (free space)
    let mut el_cut = Vec::new();
    for i in 0..=360usize {
        let t = i as f64;
        let (row, th) = if t <= 90.0 {
            (&front, 90.0 - t)
        } else if t <= 270.0 {
            (&back, t - 90.0)
        } else {
            (&front, 450.0 - t)
        };
        if grounded && th > 90.0 {
            continue;
        }
        if let Some(p) = row.iter().find(|p| (p[0] - th).abs() < 0.01) {
            el_cut.push((t, gain_of(p)));
        }
    }
    // refine the maximum from the 1° cuts
    if let Some((a, g)) = az_cut.iter().cloned().fold(None, |b: Option<(f64, Gain)>, x| match b {
        Some(bb) if bb.1.total >= x.1.total => Some(bb),
        _ => Some(x),
    }) {
        if mom::db(g.total) > res.ga_dbi {
            res.ga_dbi = mom::db(g.total);
            res.az_max = a % 360.0;
        }
    }
    let n_az = 120;
    let mut grid = vec![vec![0.0; n_az]; grid_els.len()];
    for (a, e, g) in &pts {
        let i = grid_els.iter().position(|x| (x - e).abs() < 0.01);
        let j = ((a / 3.0).round() as usize) % n_az;
        if let Some(i) = i {
            grid[i][j] = g.total;
        }
    }
    let mut els = grid_els.clone();
    let mut grid_sorted: Vec<(f64, Vec<f64>)> = els.drain(..).zip(grid).collect();
    grid_sorted.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
    let (grid_els, grid): (Vec<f64>, Vec<Vec<f64>>) = grid_sorted.into_iter().unzip();
    res.t_far_ms = t2.elapsed().as_secs_f64() * 1e3;
    res.t_total_ms = t.elapsed().as_secs_f64() * 1e3;
    // segment currents for the 3D view
    let mut seg_currents = Vec::new();
    let mut centres = Vec::new();
    let mut k = 0;
    for p in &lay.pieces {
        for s in 0..p.nseg {
            let a = lerp(p.a, p.b, s as f64 / p.nseg as f64);
            let b = lerp(p.a, p.b, (s + 1) as f64 / p.nseg as f64);
            seg_currents.push((a, b, rep.seg_cur.get(k).cloned().unwrap_or(0.0)));
            let r = ant.wires.get(p.wire).map_or(1e-3, |w| w.r);
            centres.push((a, b, rep.seg_cur_c.get(k).cloned().unwrap_or_default(), r));
            k += 1;
        }
    }
    let near = crate::nearfield::Currents { filaments: crate::nearfield::from_centres(&centres), p_in: rep.p_in, plates_left_out: !ant.plates.is_empty() };
    // this program's mesher refuses wires in the ground, which NEC-4 and later model:
    // then the 3D view shows the deck's own segments
    let mesh = match mom::build_mesh(ant, ant.lambda()) {
        Ok(m) => m,
        Err(_) if buried_allowed(ant) && crate::gk::has_buried(ant) => deck_mesh(ant, &lay),
        Err(e) => return Err(e),
    };
    let mut warnings = mesh.warnings.clone();
    if ant.lines.iter().any(|t| t.loss_db > 0.0) {
        warnings.push("NEC transmission lines (TL cards) are lossless: line loss is ignored by this engine (the Galerkin engine includes it).".to_string());
    }
    // NEC-4 and later model wires into lossy ground; NEC-2 can't
    if ant.engine == Engine::Nec2 && crate::gk::touches_ground(ant) && !crate::gk::has_buried(ant) {
        warnings.push(NEC2_GROUND_CONNECTED.to_string());
    }
    if ant.engine == Engine::External {
        warnings.push("Calculated by the external NEC program (experimental).".to_string());
        if buried_allowed(ant) && crate::gk::has_buried(ant) {
            warnings.extend(junction_balance(&lay, &rep.seg_cur_c));
        }
    }
    if second_medium(ant).is_some() && ant.ground.second.fresnel {
        warnings.push("NEC takes the second ground at each ray's reflection point; the Fresnel-zone transition needs the Galerkin or MININEC engine.".to_string());
    }
    let patterns = Patterns {
        az_cut,
        el_cut_deg: res.el_max,
        el_cut,
        az_cut_deg: res.az_max,
        free_space: !grounded,
        cut_tilt: 0.0,
        slope: None,
        grid,
        grid_els,
        grid_step: 3.0,
    };
    let power = mom::PowerBudget::new(ant, &patterns, rep.p_in, &rep.losses, false);
    res.eff = power.radiated;
    Ok(FullResult { result: res.clone(), patterns, mesh, currents: vec![], warnings, seg_currents: Some(seg_currents), power, near })
}

/// The deck's segments as a mesh for the 3D view, one entry per original wire.
/// Kirchhoff's current law where wires meet at the ground surface or below it, from the
/// segment currents the external program printed.  At a join, the currents leaving it
/// along every wire add to zero; a deck that doesn't tell NEC-4 or NEC-5 the wires are
/// buried (GE 1 rather than GE -1, as wireant 0.12.2 wrote) can leave the join unmade,
/// and then they don't: in one such NEC-5 run a vertical carried 20 mA into its buried
/// stub, which carried 13 mA, and the radials 4 mA between them.  The currents are at
/// segment centres, half a segment from the join, so a small mismatch is normal; one
/// warning per join whose imbalance is more than a quarter of its largest current.
fn junction_balance(lay: &Layout, cur: &[num_complex::Complex64]) -> Vec<String> {
    let total: usize = lay.pieces.iter().map(|p| p.nseg).sum();
    if cur.len() < total {
        return vec![];
    }
    // (point, wire, current leaving the point along the wire)
    let mut ends: Vec<([f64; 3], usize, num_complex::Complex64)> = Vec::new();
    let mut k = 0;
    for p in &lay.pieces {
        if p.nseg > 0 {
            ends.push((p.a, p.wire, cur[k]));
            ends.push((p.b, p.wire, -cur[k + p.nseg - 1]));
        }
        k += p.nseg;
    }
    let tol = 1e-6;
    let same = |a: [f64; 3], b: [f64; 3]| (0..3).all(|i| (a[i] - b[i]).abs() <= tol * a[i].abs().max(b[i].abs()).max(1.0));
    let mut done = vec![false; ends.len()];
    let mut out = Vec::new();
    for i in 0..ends.len() {
        if done[i] || ends[i].0[2] > tol {
            continue;
        }
        let at: Vec<usize> = (i..ends.len()).filter(|&j| !done[j] && same(ends[i].0, ends[j].0)).collect();
        for &j in &at {
            done[j] = true;
        }
        if at.len() < 2 {
            continue;
        }
        let sum: num_complex::Complex64 = at.iter().map(|&j| ends[j].2).sum();
        let big = at.iter().map(|&j| ends[j].2.norm()).fold(0.0, f64::max);
        if big > 0.0 && sum.norm() > 0.25 * big {
            let mut wires: Vec<usize> = at.iter().map(|&j| ends[j].1 + 1).collect();
            wires.sort();
            wires.dedup();
            let place = if wires.len() > 4 {
                format!("wires {}, {} and {} others meet", wires[0], wires[1], wires.len() - 2)
            } else if wires.len() == 1 {
                format!("wire {} crosses the ground surface", wires[0])
            } else {
                let (last, rest) = wires.split_last().unwrap();
                format!("wires {} and {last} meet", rest.iter().map(|w| w.to_string()).collect::<Vec<_>>().join(", "))
            };
            let p = ends[i].0;
            out.push(format!(
                "NEC's currents don't balance where {place} ({:.3}, {:.3}, {:.3} m): {:.1} mA goes unaccounted for, against {:.1} mA in the largest. NEC may not have joined the wires there, so its results for this antenna can't be trusted.",
                p[0], p[1], p[2], sum.norm() * 1e3, big * 1e3
            ));
        }
    }
    out
}

fn deck_mesh(ant: &Antenna, lay: &Layout) -> mom::Mesh {
    let mut segs = Vec::new();
    let mut wire_segs = vec![(0, 0); ant.wires.len()];
    for (wi, list) in lay.by_wire.iter().enumerate() {
        let start = segs.len();
        for &pi in list {
            let p = &lay.pieces[pi];
            for k in 0..p.nseg {
                let a = lerp(p.a, p.b, k as f64 / p.nseg as f64);
                let b = lerp(p.a, p.b, (k + 1) as f64 / p.nseg as f64);
                segs.push(mom::Seg { a, b, r: ant.wires[wi].r.abs(), wire: wi });
            }
        }
        wire_segs[wi] = (start, segs.len() - start);
    }
    mom::Mesh { segs, bases: vec![], wire_gaps: vec![], wire_segs, warnings: vec![], image: false }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A vertical through the ground surface into a 1 m rod, with a buried radial: the
    /// external program (NEC-4/5) gets the wires below z = 0 as they are, with a segment
    /// end at the surface; NEC-2 still refuses them.
    #[test]
    fn external_gets_buried_wires() {
        let mut a = Antenna::example(3);
        a.ground.kind = GroundKind::Real;
        a.wires[0] = crate::model::Wire::new([0.0, 0.0, -1.0], [0.0, 0.0, 10.0], 0.005);
        a.wires[0].seg = 11;
        a.wires.push(crate::model::Wire::new([0.0, 0.0, -0.1], [5.0, 0.0, -0.1], 0.001));
        a.wires[1].seg = 20;
        // off a segment boundary, so the run keeps its 11 segments
        a.sources[0].pos = 0.14;
        a.engine = Engine::External;
        let lay = layout(&a, a.lambda());
        // the vertical splits at the surface: 1 segment below, 10 above
        let v: Vec<&Piece> = lay.by_wire[0].iter().map(|&i| &lay.pieces[i]).collect();
        assert_eq!(v.len(), 2);
        assert_eq!((v[0].nseg, v[1].nseg), (1, 10));
        assert!(v[0].b[2].abs() < 1e-12 && v[1].a[2].abs() < 1e-12);
        let d = deck(&a, &lay, a.freq_mhz, &[]).unwrap();
        assert!(d.contains("-1.0000000E0"), "rod bottom kept below ground:\n{d}");
        assert!(d.contains("-1.0000000E-1"), "radial depth kept:\n{d}");
        assert!(d.contains("GN 2"));
        // the 3D view's mesh comes from the deck: every wire has its segments
        let m = deck_mesh(&a, &lay);
        assert_eq!(m.wire_segs, vec![(0, 11), (11, 20)]);
        // a radial lying in the surface can't go to NEC
        let mut s = a.clone();
        s.wires[1].p1[2] = 0.0;
        s.wires[1].p2[2] = 0.0;
        let lay_s = layout(&s, s.lambda());
        assert!(deck(&s, &lay_s, s.freq_mhz, &[]).unwrap_err().contains("lies in the ground surface"));
        a.engine = Engine::Nec2;
        let lay = layout(&a, a.lambda());
        assert!(deck(&a, &lay, a.freq_mhz, &[]).unwrap_err().contains("under ground"));
    }

    /// GE as EZNEC writes it for NEC-4.2 and NEC-5: -1 with wires in the soil, 1 above
    /// ground (touching it or not), 0 in free space, each with a second field of -1 for the
    /// external program; the bundled NEC-2 and a saved .nec file get the flag alone.
    #[test]
    fn ge_flags_follow_eznec() {
        let mut a = Antenna::example(3);
        a.ground.kind = GroundKind::Real;
        a.wires[0] = crate::model::Wire::new([0.0, 0.0, 0.0], [0.0, 0.0, 5.3], 0.005);
        a.wires[0].seg = 22;
        a.sources[0].pos = 0.3;
        a.engine = Engine::External;
        let ge = |a: &Antenna| {
            let d = deck(a, &layout_as(a, a.lambda(), false), a.freq_mhz, &[]).unwrap();
            d.lines().find(|l| l.starts_with("GE")).unwrap().to_string()
        };
        assert_eq!(ge(&a), "GE 1 -1", "standing on the ground");
        assert!(crate::nec_file::write(&a).contains("\nGE 1\n"));
        let mut b = a.clone();
        b.wires.push(crate::model::Wire::new([0.0, 0.0, 0.0], [0.0, 0.0, -0.1], 0.005));
        b.wires.push(crate::model::Wire::new([0.0, 0.0, -0.1], [5.0, 0.0, -0.1], 0.001));
        assert_eq!(ge(&b), "GE -1 -1", "buried radial");
        assert!(crate::nec_file::write(&b).contains("\nGE -1\n"));
        let mut c = a.clone();
        c.ground.kind = GroundKind::Free;
        assert_eq!(ge(&c), "GE 0 -1");
        a.engine = Engine::Nec2;
        assert_eq!(ge(&a), "GE 1");
    }

    /// NEC-5: a feed at the base of a vertical joined at z = 0 to a stub and buried radials
    /// sits on node 0 of the vertical (written -1), the junction, as EZNEC puts it; a feed
    /// at the free top end can't go there and stays on the last interior node.
    #[test]
    fn nec5_feed_at_a_joined_end() {
        let mut a = Antenna::example(3);
        a.ground.kind = GroundKind::Real;
        a.wires[0] = crate::model::Wire::new([0.0, 0.0, 0.0], [0.0, 0.0, 5.3], 0.005);
        a.wires[0].seg = 44;
        a.wires.push(crate::model::Wire::new([0.0, 0.0, 0.0], [0.0, 0.0, -0.1], 0.005));
        a.wires[1].seg = 1;
        a.wires.push(crate::model::Wire::new([0.0, 0.0, -0.1], [5.0, 0.0, -0.1], 0.001));
        a.wires[2].seg = 20;
        a.engine = Engine::External;
        let l = layout_as(&a, a.lambda(), true);
        assert_eq!(locate(&a, &l, 0, 0.0), Some((1, -1)));
        assert!(deck(&a, &l, a.freq_mhz, &[]).unwrap().contains("EX 0 1 -1 0 "));
        // the join 0.12 m up stays where it was
        assert_eq!(locate(&a, &l, 0, 1.0 / 44.0), Some((1, 1)));
        // the free top end: the node below it
        assert_eq!(locate(&a, &l, 0, 1.0), Some((1, 43)));
        // the stub's ends are both joined
        assert_eq!(locate(&a, &l, 1, 0.9).map(|t| t.1), Some(1));
    }

    /// The current-balance check at buried joins: quiet when Kirchhoff's law holds (as in
    /// EZNEC's GE -1 run of the 32 x 5 m model through NEC-5), a warning at each join where
    /// it doesn't (as in the GE 1 run: 20 mA up the vertical, 13 mA the same way in the stub).
    #[test]
    fn buried_joins_balance() {
        use num_complex::Complex64 as C;
        let mut a = Antenna::example(3);
        a.ground.kind = GroundKind::Real;
        a.engine = Engine::External;
        a.wires = vec![crate::model::Wire::new([0.0, 0.0, 0.0], [0.0, 0.0, 5.3], 0.005), crate::model::Wire::new([0.0, 0.0, 0.0], [0.0, 0.0, -0.1], 0.005)];
        a.wires[0].seg = 22;
        a.wires[1].seg = 1;
        for k in 0..4 {
            let ang = k as f64 * std::f64::consts::FRAC_PI_2;
            let mut r = crate::model::Wire::new([0.0, 0.0, -0.1], [5.0 * ang.cos(), 5.0 * ang.sin(), -0.1], 0.001);
            r.seg = 20;
            a.wires.push(r);
        }
        let l = layout_as(&a, a.lambda(), true);
        let i0 = C::new(0.020, -0.016);
        let fill = |stub: C, radial: C| -> Vec<C> {
            l.pieces.iter().flat_map(|p| std::iter::repeat(match p.wire { 0 => i0, 1 => stub, _ => radial }).take(p.nseg)).collect()
        };
        // balanced: the stub carries the vertical's current down, the radials share it
        // (the 2% left over is the segment-centre offset seen in NEC-5's run)
        assert!(junction_balance(&l, &fill(-i0, -i0 * 0.98 / 4.0)).is_empty());
        // NEC didn't make the joins
        let w = junction_balance(&l, &fill(i0 * 0.65, -i0 * 0.2 / 4.0));
        assert_eq!(w.len(), 2, "{w:?}");
        assert!(w[0].contains("wires 1 and 2 meet (0.000, 0.000, 0.000 m)"), "{}", w[0]);
        assert!(w[1].contains("wires 2, 3 and 3 others meet"), "{}", w[1]);
        // too few currents (an unreadable report): no verdict
        assert!(junction_balance(&l, &[]).is_empty());
    }

    /// A single segment through the surface becomes two.
    #[test]
    fn surface_split_counts() {
        assert_eq!(surface_split([0.0, 0.0, -1.0], [0.0, 0.0, 1.0], 1).map(|s| (s.0, s.1)), Some((1, 1)));
        assert_eq!(surface_split([0.0, 0.0, -1.0], [0.0, 0.0, 3.0], 8).map(|s| (s.0, s.1)), Some((2, 6)));
        assert_eq!(surface_split([0.0, 0.0, 0.0], [0.0, 0.0, 3.0], 8), None);
        assert_eq!(surface_split([0.0, 0.0, -0.1], [5.0, 0.0, -0.1], 8), None);
    }

    /// The external NEC program gets explicit segment counts as they are, as EZNEC passes
    /// them, even below the wire diameter; NEC-2 still gets them capped and made even.
    #[test]
    fn external_keeps_explicit_counts() {
        let mut a = Antenna::default();
        a.wires.push(crate::model::Wire { p1: [-0.145, 0.0, 0.0], p2: [0.145, 0.0, 0.0], r: 0.00626, seg: 101, ..Default::default() });
        let count = |a: &Antenna| -> usize { let lay = layout(a, a.lambda()); lay.by_wire[0].iter().map(|&p| lay.pieces[p].nseg).sum() };
        a.engine = Engine::External;
        assert_eq!(count(&a), 101);
        a.engine = Engine::Nec2;
        assert!(count(&a) <= 24, "NEC-2 keeps segments at least a diameter long");
    }

    /// A centre feed lands on the middle segment of an odd run, including one at 50.5%
    /// (EZNEC files with an even count put it there), not half a segment to one side.
    #[test]
    fn centre_feeds_sit_on_the_middle_segment() {
        for pos in [0.5, 0.505, 0.495] {
            let mut a = Antenna::example(0);
            a.wires[0].seg = 24;
            a.sources[0].pos = pos;
            let lay = layout(&a, a.lambda());
            let n: usize = lay.by_wire[0].iter().map(|&p| lay.pieces[p].nseg).sum();
            assert_eq!(n % 2, 1, "pos {pos}: {n} segments");
            let (tag, seg) = locate(&a, &lay, 0, pos).unwrap();
            let p = lay.pieces.iter().find(|p| p.tag == tag).unwrap();
            let before: usize = lay.by_wire[0].iter().map(|&i| &lay.pieces[i]).take_while(|q| q.tag != tag).map(|q| q.nseg).sum();
            assert_eq!(before + seg as usize, (n + 1) / 2, "pos {pos}: segment {seg} of piece {} ({} segments)", p.tag, p.nseg);
        }
        // a feed well off a boundary is left where it is
        let mut a = Antenna::example(0);
        a.wires[0].seg = 24;
        a.sources[0].pos = 0.52;
        let lay = layout(&a, a.lambda());
        assert_eq!(lay.by_wire[0].iter().map(|&p| lay.pieces[p].nseg).sum::<usize>(), 24);
    }

    /// NEC-5 reads EX/LD 4/TL/NT's second field as a node (the end of segment n), so a
    /// NEC-5 deck puts each at the nearest node and keeps the built-in segmentation.  The
    /// buried-radial vertical sent for the NEC-5 check: fed at the end of segment 1 of 44,
    /// NEC-2/4 got 45 segments and segment 2, which NEC-5 read as node 2, 0.24 m up.
    #[test]
    fn nec5_sources_sit_on_nodes() {
        let mut a = Antenna::default();
        a.wires.push(crate::model::Wire { p1: [0.0, 0.0, 0.0], p2: [0.0, 0.0, 5.3], r: 0.005, seg: 44, ..Default::default() });
        a.sources.push(Source { wire: 0, pos: 1.0 / 44.0, ..Default::default() });
        a.engine = Engine::External;
        let segs = |l: &Layout| -> usize { l.by_wire[0].iter().map(|&p| l.pieces[p].nseg).sum() };
        let n4 = layout_as(&a, a.lambda(), false);
        assert_eq!((segs(&n4), locate(&a, &n4, 0, a.sources[0].pos)), (45, Some((1, 2))));
        let n5 = layout_as(&a, a.lambda(), true);
        assert_eq!((segs(&n5), locate(&a, &n5, 0, a.sources[0].pos)), (44, Some((1, 1))));
        assert!(deck(&a, &n5, a.freq_mhz, &[]).unwrap().contains("EX 0 1 1 0 "));
        // a centre feed: on the middle node, with a segment added to an odd count
        for (n, want) in [(21, (22, 11)), (24, (24, 12))] {
            let mut d = Antenna::example(0);
            d.wires[0].seg = n;
            d.sources[0].pos = 0.5;
            let l = layout_as(&d, d.lambda(), true);
            assert_eq!((segs(&l), locate(&d, &l, 0, 0.5).unwrap().1), (want.0, want.1 as i64), "{n} segments");
        }
    }

    /// NEC-5's node 0 (a wire's start) is written -1, and an LD 4 carries the node with a
    /// zero end code, as EZNEC writes them for NEC-5.
    #[test]
    fn nec5_node_zero_and_loads() {
        let mut a = Antenna::example(0);
        a.wires.push(crate::model::Wire { p1: [0.0, 1.0, 0.0], p2: [0.0, 1.0, 0.1], r: 0.001, seg: 1, ..Default::default() });
        a.loads.push(Load { wire: 1, pos: 0.2, kind: LoadKind::Rx { r: 50.0, x: 0.0 } });
        a.engine = Engine::External; // explicit segment counts as they are
        let l = layout_as(&a, a.lambda(), true);
        let tag = l.pieces[l.by_wire[1][0]].tag;
        assert_eq!(locate(&a, &l, 1, 0.2), Some((tag, -1)));
        assert!(deck(&a, &l, a.freq_mhz, &[]).unwrap().contains(&format!("LD 4 {tag} -1 0 5.0000000E1 0.0000000E0")));
        // NEC-2/4 keep the segment range
        let l = layout_as(&a, a.lambda(), false);
        let tag = l.pieces[l.by_wire[1][0]].tag;
        assert!(deck(&a, &l, a.freq_mhz, &[]).unwrap().contains(&format!("LD 4 {tag} 1 1 5.0000000E1")));
    }

    /// Lines and networks address both ends by node for NEC-5: a line from the middle of a
    /// 4-segment feed wire to 30% along a 20-segment dipole is TL 2 2 1 6, and the same
    /// ends carry an NT for a transformer.  (Checked against momwire's NEC-5 reader: the
    /// same impedance as Galerkin's within its convergence.)
    #[test]
    fn nec5_lines_end_on_nodes() {
        let mut a = Antenna::default();
        a.engine = Engine::External;
        a.wires.push(crate::model::Wire { p1: [-5.0, 0.0, 10.0], p2: [5.0, 0.0, 10.0], r: 0.001, seg: 20, ..Default::default() });
        a.wires.push(crate::model::Wire { p1: [0.0, -3.0, 10.0], p2: [0.0, -3.0, 10.4], r: 0.001, seg: 4, ..Default::default() });
        a.sources.push(Source { wire: 1, pos: 0.5, ..Default::default() });
        a.lines.push(TLine { a_wire: 1, a_pos: 0.5, b_wire: 0, b_pos: 0.3, z0: 300.0, length: 7.0, vf: 1.0, ..Default::default() });
        let l = layout_as(&a, a.lambda(), true);
        let d = deck(&a, &l, a.freq_mhz, &[]).unwrap();
        assert!(d.contains("TL 2 2 1 6 ") && d.contains("EX 0 2 2 0 "), "{d}");
        a.lines[0].transformer = Some(Transformer { ratio: 4.0, l_uh: 0.0, k: 1.0, q: 0.0 });
        let d = deck(&a, &l, a.freq_mhz, &[]).unwrap();
        assert!(d.contains("NT 2 2 1 6 "), "{d}");
        // NEC-2/4: segment centres, with a segment added where an end sat on a boundary
        let l = layout_as(&a, a.lambda(), false);
        assert!(deck(&a, &l, a.freq_mhz, &[]).unwrap().contains("NT 2 3 1 7 "));
    }

    #[test]
    fn tells_nec5_by_its_banner() {
        assert!(is_nec5_report(include_str!("testdata/nec5-dipole-free.out")));
        assert!(!is_nec5_report("                                *  NUMERICAL ELECTROMAGNETICS CODE (NEC-4.2)  *\n"));
        assert!(!is_nec5_report(" ANTENNA INPUT PARAMETERS\n"));
    }

    /// A real NEC-5 report (NEC5CL x13) for the free-space dipole deck, cut to the parts
    /// parse() reads, as Windows writes it.
    #[test]
    fn reads_nec5_report() {
        let text = include_str!("testdata/nec5-dipole-free.out").replace('\n', "\r\n");
        let r = parse(&text).unwrap();
        assert!((r.z.re - 72.107).abs() < 1e-3 && (r.z.im + 6.5389).abs() < 1e-4, "{}", r.z);
        assert_eq!(r.seg_cur.len(), 21);
        assert!((r.seg_cur[10] - 1.38029e-2).abs() < 1e-7);
        assert_eq!(r.pattern.len(), 18);
        assert_eq!(r.pattern[0], [0.0, 0.0, -999.99, 2.09, 2.09]);
        assert_eq!(r.p_in, 6.8776e-3);
        assert_eq!(r.losses, vec![("Wires and loads", 7.8885e-5)]);
    }

    #[test]
    fn nec2_power_budget() {
        let t = "   ---------- POWER BUDGET ---------\n   INPUT POWER   =  5.8937E-03 Watts\n   RADIATED POWER=  5.8271E-03 Watts\n   STRUCTURE LOSS=  6.6591E-05 Watts\n   NETWORK LOSS  =  1.0000E-04 Watts\n   EFFICIENCY    =   98.87 Percent\n";
        assert_eq!(power_budget(t), (5.8937e-3, vec![("Wires and loads", 6.6591e-5), ("Lines and networks", 1e-4)]));
    }

    /// NEC-5's input row has a source-type column (2 = current source, EX 4); NEC-2's hasn't.
    #[test]
    fn input_impedance_in_both_layouts() {
        let head = "  - - - ANTENNA INPUT PARAMETERS - - -\n  TAG\n  NO.\n";
        let nec5 = format!("{head}   2    11 2  7.1656E+01 -6.9194E+00  1.0000E+00  0.0000E+00  7.1656E+01 -6.9194E+00  1.3827E-02  1.3352E-03  3.5828E+01\n");
        let z = parse(&nec5).unwrap().z;
        assert!((z.re - 71.656).abs() < 1e-3 && (z.im + 6.9194).abs() < 1e-4);
        let nec2 = format!("{head}     1    11 1.0000E+00 0.0000E+00 1.3713E-02-7.7337E-05 7.2919E+01 4.1125E-01 1.3713E-02-7.7337E-05 6.8566E-03\n");
        let z = parse(&nec2).unwrap().z;
        assert!((z.re - 72.919).abs() < 1e-3 && (z.im - 0.41125).abs() < 1e-5);
    }
    #[test]
    fn nec_matches_builtin_roughly() {
        if !available() {
            return;
        }
        for i in 0..6 {
            let mut a = Antenna::example(i);
            a.engine = Engine::Mininec;
            let m = mom::calculate(&a).unwrap().result;
            a.engine = Engine::Nec2;
            let n = calculate(&a, &Default::default()).unwrap().result;
            println!("{}: MININEC Z={:.1} Ga={:.2} FB={:.1} | NEC-2 Z={:.1} Ga={:.2} FB={:.1} el={} ({:.0} ms)", a.name, m.z, m.ga_dbi, m.fb_db, n.z, n.ga_dbi, n.fb_db, n.el_max, n.t_total_ms);
            assert!((m.ga_dbi - n.ga_dbi).abs() < 1.5);
        }
    }
}

#[cfg(test)]
mod segmentation_test {
    use super::*;
    #[test]
    fn quarter_wave_vertical_gain_is_physical() {
        if !available() {
            return;
        }
        // lossless-limit 5.15 dBi; copper loss makes it a little less
        let mut a = Antenna::example(3);
        a.engine = Engine::Nec2;
        let r = calculate(&a, &Default::default()).unwrap().result;
        assert!(r.ga_dbi > 5.05 && r.ga_dbi < 5.16, "{}", r.ga_dbi);
    }
}

#[cfg(test)]
mod sweep_test {
    use super::*;
    #[test]
    fn nec_sweep_parallel() {
        if !available() {
            return;
        }
        let mut a = Antenna::example(2);
        a.engine = Engine::Nec2;
        for n in [1, 12] {
            let p = rayon::ThreadPoolBuilder::new().num_threads(n).build().unwrap();
            let r = p.install(|| mom::sweep(&a, 13.8, 14.5, 24, true)).unwrap();
            println!("NEC-2 sweep 24 freqs on {n} threads: {:.0} ms, first Z {:.1}", r.t_ms, r.points[0].z);
        }
    }
}

#[cfg(test)]
mod near_tests {
    use super::*;
    use crate::model::GroundKind;

    /// nec2c's own near fields (NE/NH cards) at points along a line, as |x|,|y|,|z| peak.
    fn nec_near(ant: &Antenna, p0: [f64; 3], d: [f64; 3], n: usize) -> (Vec<[f64; 3]>, Vec<[f64; 3]>) {
        let lay = layout(ant, ant.lambda());
        // one NE and one NH card per point (a card's counts make a grid, not a slanted line)
        let mut cards = vec![];
        for i in 0..n {
            let p = [p0[0] + d[0] * i as f64, p0[1] + d[1] * i as f64, p0[2] + d[2] * i as f64];
            cards.push(format!("NE 0 1 1 1 {} {} {} 0 0 0", num(p[0]), num(p[1]), num(p[2])));
            cards.push(format!("NH 0 1 1 1 {} {} {} 0 0 0", num(p[0]), num(p[1]), num(p[2])));
        }
        // NE/NH run with the cards after them, so finish with an RP
        cards.push("RP 0 1 1 1000 90 0 0 0".into());
        let out = run(&deck(ant, &lay, ant.freq_mhz, &cards).unwrap(), Engine::Nec2).unwrap();
        let grab = |head: &str| -> Vec<[f64; 3]> {
            table(&out, head, 3).into_iter().flatten().map(|r| numbers(r)).filter(|v| v.len() >= 9).map(|v| [v[3], v[5], v[7]]).collect()
        };
        (grab("NEAR ELECTRIC FIELDS"), grab("NEAR MAGNETIC FIELDS"))
    }

    fn compare(name: &str, ant: &Antenna, p0: [f64; 3], d: [f64; 3], n: usize, tol: f64) {
        let (ne, nh) = nec_near(ant, p0, d, n);
        assert_eq!(ne.len(), n, "{name}: NEC gave {} E points", ne.len());
        let pts: Vec<[f64; 3]> = (0..n).map(|i| [p0[0] + d[0] * i as f64, p0[1] + d[1] * i as f64, p0[2] + d[2] * i as f64]).collect();
        let mut nec_ant = ant.clone();
        nec_ant.engine = Engine::Nec2;
        let mut wm_ant = ant.clone();
        wm_ant.engine = Engine::Galerkin;
        let mut mn_ant = ant.clone();
        mn_ant.engine = Engine::Mininec;
        for (label, a) in [("nec2", &nec_ant), ("galerkin", &wm_ant), ("mininec", &mn_ant)] {
            let c = mom::calculate(a).unwrap();
            // NEC's deck drives 1 V; scale ours to the same input power
            let nec_pin = calculate(&nec_ant, &crate::progress::Progress::default()).unwrap().near.p_in;
            let s = (nec_pin / c.near.p_in).sqrt();
            let f = crate::nearfield::fields(&c.near, a, a.freq_mhz, &pts);
            let mut worst: f64 = 0.0;
            for (i, (e, h)) in f.iter().enumerate() {
                let em = (e.iter().map(|x| x.norm_sqr()).sum::<f64>()).sqrt() * s;
                let hm = (h.iter().map(|x| x.norm_sqr()).sum::<f64>()).sqrt() * s;
                let en = (ne[i].iter().map(|x| x * x).sum::<f64>()).sqrt();
                let hn = (nh[i].iter().map(|x| x * x).sum::<f64>()).sqrt();
                let de = 20.0 * (em / en).log10();
                let dh = 20.0 * (hm / hn).log10();
                println!("{name} {label} {:?}: E {em:.4e} vs {en:.4e} ({de:+.2} dB)  H {hm:.4e} vs {hn:.4e} ({dh:+.2} dB)", pts[i]);
                worst = worst.max(de.abs()).max(dh.abs());
            }
            // NEC-2's own currents test the field sum itself; the other engines' currents
            // differ a little from NEC-2's (thick elements, segmentation)
            let tol = if label == "nec2" { tol } else { tol.max(1.2) };
            assert!(worst < tol, "{name} {label}: worst {worst:.2} dB");
        }
    }

    #[test]
    fn near_fields_match_nec2() {
        if !available() {
            return;
        }
        // free-space dipole along y: points off its middle and past its end
        let a = Antenna::example(0);
        compare("dipole broadside", &a, [1.0, 0.0, 0.0], [1.0, 0.0, 0.0], 5, 0.1);
        compare("dipole end", &a, [0.5, 6.0, 0.5], [0.0, 1.0, 0.0], 5, 0.1);
        // Yagi over perfect ground, at head height around it
        let mut y = Antenna::example(2);
        y.ground.kind = GroundKind::Perfect;
        compare("yagi perfect", &y, [-6.0, -4.0, 2.0], [2.5, 2.0, 0.0], 6, 0.1);
    }

    #[test]
    fn near_fields_real_ground_vs_sommerfeld() {
        if !available() {
            return;
        }
        // how far the reflection coefficient approximation is from NEC-2's Sommerfeld
        let y = Antenna::example(2);
        compare("yagi real", &y, [-6.0, -4.0, 2.0], [2.5, 2.0, 0.0], 6, 0.6);
    }
}
