//! The ground-plane builder: a fan of radials added under a source.

use crate::model::{Antenna, GroundKind, Wire};

/// What the "Add radials" dialog asks for.  Heights are above the ground (with the
/// antenna's "add height"), as the Geometry tab shows them over ground.
#[derive(Clone, Debug, PartialEq)]
pub struct RadialSpec {
    /// Which source the radials go under (index into `Antenna::sources`).
    pub source: usize,
    pub count: usize,
    /// Length of each radial along the wire (m).
    pub length: f64,
    /// The arc the radials fill (degrees); 360 = all the way round.
    pub arc_deg: f64,
    /// Azimuth of the first radial, degrees from +X toward +Y (as the patterns).
    pub start_deg: f64,
    /// Height of the radials where they meet (None = the source's height).
    pub height: Option<f64>,
    /// Height of the radials' far ends (None = no slope).
    pub slope_to: Option<f64>,
}

impl Default for RadialSpec {
    fn default() -> Self {
        RadialSpec { source: 0, count: 4, length: 5.0, arc_deg: 360.0, start_deg: 0.0, height: None, slope_to: None }
    }
}

/// The extra height wires get above the ground: "add height", when there is a ground.
pub fn height_offset(ant: &Antenna) -> f64 {
    if ant.ground.kind == GroundKind::Free { 0.0 } else { ant.ground.add_height }
}

/// Where a source sits (antenna coordinates), and whether that is a wire end.
pub fn source_point(ant: &Antenna, source: usize) -> Option<([f64; 3], bool)> {
    let s = ant.sources.get(source)?;
    let w = ant.wires.get(s.wire)?;
    let p = [0, 1, 2].map(|k| w.p1[k] + s.pos * (w.p2[k] - w.p1[k]));
    Some((p, s.pos <= 1e-9 || s.pos >= 1.0 - 1e-9))
}

/// The wires the spec describes: a joining wire first when the radials are not at the
/// source's height, then the radials.  An error says what is wrong with the spec.
pub fn radial_wires(ant: &Antenna, spec: &RadialSpec) -> Result<Vec<Wire>, String> {
    let (p, _) = source_point(ant, spec.source).ok_or("Add a source to the antenna first: the radials go under it.")?;
    if spec.count == 0 {
        return Err("The number of radials must be at least 1.".into());
    }
    if !(spec.length > 0.0) {
        return Err("The radials' length must be more than 0.".into());
    }
    if !(spec.arc_deg > 0.0 && spec.arc_deg <= 360.0) {
        return Err("The angle must be more than 0° and at most 360°.".into());
    }
    let dz = height_offset(ant);
    let hub = [p[0], p[1], spec.height.map_or(p[2], |h| h - dz)];
    let tip_z = spec.slope_to.map_or(hub[2], |h| h - dz);
    let drop = hub[2] - tip_z;
    if drop.abs() >= spec.length {
        return Err(format!("Radials {} m long can't slope {} m: make them longer or the slope smaller.", spec.length, drop.abs()));
    }
    let reach = (spec.length * spec.length - drop * drop).sqrt();
    // all the way round, n radials are 360/n apart; over a part of it, the first and last
    // lie on the arc's edges
    let full = spec.arc_deg >= 360.0 - 1e-9;
    let step = if full { 360.0 / spec.count as f64 } else if spec.count > 1 { spec.arc_deg / (spec.count - 1) as f64 } else { 0.0 };
    let r = ant.sources.get(spec.source).and_then(|s| ant.wires.get(s.wire)).map_or(0.001, |w| w.r.abs());
    let mut out = Vec::with_capacity(spec.count + 1);
    if (hub[2] - p[2]).abs() > 1e-6 {
        out.push(Wire::new(p, hub, r));
    }
    for i in 0..spec.count {
        let a = (spec.start_deg + step * i as f64).to_radians();
        let tip = [hub[0] + reach * a.cos(), hub[1] + reach * a.sin(), tip_z];
        out.push(Wire::new(hub, tip, r));
    }
    Ok(out)
}

/// Add the radials to the antenna; returns a line for the status bar.
pub fn add_radials(ant: &mut Antenna, spec: &RadialSpec) -> Result<String, String> {
    let (_, at_end) = source_point(ant, spec.source).ok_or("Add a source to the antenna first: the radials go under it.")?;
    let wires = radial_wires(ant, spec)?;
    let first = ant.wires.len() + 1;
    let joined = wires.len() > spec.count;
    ant.wires.extend(wires);
    let last = ant.wires.len();
    let mut msg = format!("Added {} radials{} as wires {first}–{last}", spec.count, if joined { " and a wire joining them to the source" } else { "" });
    if !at_end {
        msg += " — the source is not at a wire end, so they meet its wire mid-way without being joined to it";
    }
    Ok(msg)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Source;

    /// A 5 m vertical fed at its base, 2 m up, over real ground with 1 m "add height".
    fn vertical() -> Antenna {
        let mut a = Antenna::default();
        a.wires = vec![Wire::new([0.0, 0.0, 2.0], [0.0, 0.0, 7.0], 0.001)];
        a.sources = vec![Source { wire: 0, pos: 0.0, phase_deg: 0.0, volts: 1.0, current: false }];
        a.ground.kind = GroundKind::Real;
        a.ground.add_height = 1.0;
        a
    }

    fn close(a: [f64; 3], b: [f64; 3]) -> bool {
        (0..3).all(|k| (a[k] - b[k]).abs() < 1e-9)
    }

    #[test]
    fn four_radials_round_the_source() {
        let a = vertical();
        let w = radial_wires(&a, &RadialSpec { count: 4, length: 5.0, ..Default::default() }).unwrap();
        assert_eq!(w.len(), 4);
        for (i, w) in w.iter().enumerate() {
            assert!(close(w.p1, [0.0, 0.0, 2.0]));
            assert!((w.length() - 5.0).abs() < 1e-9);
            let az = w.p2[1].atan2(w.p2[0]).to_degrees().rem_euclid(360.0);
            assert!((az - 90.0 * i as f64).abs() < 1e-6);
        }
    }

    #[test]
    fn a_part_arc_puts_radials_on_both_edges() {
        let a = vertical();
        let w = radial_wires(&a, &RadialSpec { count: 3, arc_deg: 90.0, start_deg: 45.0, ..Default::default() }).unwrap();
        let az: Vec<f64> = w.iter().map(|w| w.p2[1].atan2(w.p2[0]).to_degrees()).collect();
        for (got, want) in az.iter().zip([45.0, 90.0, 135.0]) {
            assert!((got - want).abs() < 1e-6, "{az:?}");
        }
    }

    #[test]
    fn lower_radials_get_a_joining_wire_and_heights_are_above_ground() {
        let a = vertical();
        // on the ground: z = 0 - add height
        let w = radial_wires(&a, &RadialSpec { count: 2, height: Some(0.0), ..Default::default() }).unwrap();
        assert_eq!(w.len(), 3);
        assert!(close(w[0].p1, [0.0, 0.0, 2.0]) && close(w[0].p2, [0.0, 0.0, -1.0]));
        assert!(w[1..].iter().all(|w| w.p1[2] == -1.0 && w.p2[2] == -1.0));
    }

    #[test]
    fn sloping_radials_keep_their_length() {
        let a = vertical();
        let w = radial_wires(&a, &RadialSpec { count: 4, length: 5.0, slope_to: Some(0.0), ..Default::default() }).unwrap();
        assert_eq!(w.len(), 4);
        for w in &w {
            assert!((w.p1[2] - 2.0).abs() < 1e-9 && (w.p2[2] + 1.0).abs() < 1e-9);
            assert!((w.length() - 5.0).abs() < 1e-9);
        }
        assert!(radial_wires(&a, &RadialSpec { length: 2.0, slope_to: Some(0.0), ..Default::default() }).is_err());
    }

    #[test]
    fn no_source_is_an_error() {
        let mut a = vertical();
        a.sources.clear();
        assert!(add_radials(&mut a, &RadialSpec::default()).is_err());
        assert_eq!(a.wires.len(), 1);
    }
}
