# galerkin

An open-source thin-wire **method-of-moments** antenna solver in Rust. It uses
the **mixed-potential integral equation (MPIE)**, the formulation NEC-5 moved to,
with triangle basis functions and Galerkin testing, and supports free space, a
perfect ground plane, and real (lossy) ground by the **Sommerfeld** half-space
solution. It is written from the published literature, not from NEC source code.

Everything is pure Rust: `num-complex`, `rayon`, and `complex-bessel` (a Rust
port of Amos' complex Bessel functions). Matrix fill, LU, Sommerfeld tables and
frequency sweeps run on all cores.

It is wireant's **Galerkin** engine, and lives in wireant's repository under
`galerkin/` (it was developed separately as *wiremom* until wireant 0.12.3).
What it does, how it works, how it is validated, its speed, its limitations and
the references are in wireant's README, under
[The Galerkin engine](../README.md#the-galerkin-engine). This file covers the Rust
API.

## Usage

```rust
use num_complex::Complex64 as C;
use galerkin::{C0, Conductor, Ground, LoadKind, Model, RealGround, Surface, Wire};

let f = 14.2e6;
let lam = C0 / f;
let dipole = Wire::new([0.0, -0.24 * lam, 10.0], [0.0, 0.24 * lam, 10.0], 0.001, 40)
    .with_conductor(Conductor::Lossy { sigma: 5.8e7, mu_r: 1.0 });
let mut m = Model::new(vec![dipole], Ground::Real(RealGround::AVERAGE));
m.add_source(0, 20, C::new(1.0, 0.0));            // wire 0, centre node
m.add_load(0, 20, LoadKind::Series { r: 0.0, l: 1e-7, c: None });
let sol = m.solve(f)?;
println!("Z = {}, SWR {:.2}", sol.input_impedance(), sol.vswr(50.0));
println!("gain at 30° elevation: {:.2} dBi", sol.gain_dbi(60f64.to_radians(), 0.0));
let sweep = m.sweep(&[14.0e6, 14.1e6, 14.2e6, 14.3e6]);   // parallel

// a quarter-wave monopole fed against a 1 m square plate (the wire's start is a
// plate vertex, so it connects)
let mut m = Model::new(vec![Wire::new([0.0, 0.0, 0.0], [0.0, 0.0, 0.25 * lam], 0.002, 12)], Ground::Free);
m.surfaces.push(Surface::plate([-0.5, -0.5, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], 10, 10));
m.add_source(0, 0, C::new(1.0, 0.0));

// a feed line: source on a short "feed wire" (wire 1), 0.3 λ of 75 Ω line to the dipole
use galerkin::{Port, TwoPortKind};
let mut m = Model::new(vec![
    Wire::new([0.0, -0.24 * lam, 10.0], [0.0, 0.24 * lam, 10.0], 0.001, 40),
    Wire::new([0.0, 0.0, 30.0], [0.0, 0.0, 30.05], 0.001, 2),
], Ground::Free);
m.add_source(1, 1, C::new(1.0, 0.0));
m.add_network(Port { wire: 1, node: 1 }, Port { wire: 0, node: 20 }, TwoPortKind::line(75.0, Some(0.3 * lam)));
# Ok::<(), galerkin::Error>(())
```

Wires and nodes are 0-based. Node `0` is a wire's start and node `nseg` its end.
A source or load at a node sits in the *gap* there. At an interior node that is
one basis function; at a wire end that joins other wires it is the gap between
this wire and the junction.

## API notes

- **Kernel** (`Model::kernel`): `Kernel::Exact` (default) uses the tube kernel for
  segment pairs closer than a few radii; `Kernel::Reduced` is the classic thin-wire
  kernel, with NEC-2's limits (segments longer than about two diameters).
- **End caps** (`Model::end_caps`, default on): flat caps on free wire ends, as on a
  solid rod. Off leaves ends open, as NEC models them.
- **Sweeps** (`Model::sweep`) run in parallel and share Sommerfeld tables in frequency
  buckets `Model::ground_table_reuse` apart (default 0.04, i.e. 4%); 0 builds an exact
  table for every frequency. `TableCache` keeps tables between calls.
- **Warnings** (`Solution::warnings`) report wire ends that stop on the surface of
  lossy ground with nothing below them.
- **Plates:** `Surface::plate` meshes a parallelogram evenly; `Surface::plate_grid`
  takes the grid lines, so they can pass through the points where wires end (a wire
  end must be at a mesh vertex to connect).
- **Second ground** (`Model::second_ground`): `SecondGround::new(ground, boundary)`
  with `Boundary::Line` or `Boundary::Circle`; `fresnel = false` gives NEC-2's
  reflection-point behaviour.
- **Sloping ground** (`Model::slope`): `far_field`, `gain`, `segment_currents` and
  `current_elements` take and give world coordinates, while `Solution::mesh` stays in
  the ground's frame (`Solution::frame` holds the rotation).

  ```rust,ignore
  use galerkin::Slope;
  // 10° slope falling toward +x; wires stay as built, masts vertical
  m.slope = Some(Slope::new(10f64.to_radians(), 0.0));
  ```

- **Terrain** (`Model::terrain`): profiles of `[distance, height]` points along
  bearings, blended in between.

  ```rust,ignore
  use galerkin::{Profile, Terrain};
  // toward +x: level for 50 m, then down 100 m over the next 950 m (a hilltop);
  // toward -x: a 30 m ridge 300 m away; blended in between
  m.terrain = Some(Terrain { profiles: vec![
      Profile::new(0.0, vec![[0.0, 0.0], [50.0, 0.0], [1000.0, -100.0]]),
      Profile::new(std::f64::consts::PI, vec![[0.0, 0.0], [300.0, 30.0], [800.0, 30.0]]),
  ] });
  ```

## Tests and examples

From wireant's folder, `cargo test --release` runs these tests with wireant's own
(`-p galerkin` for these alone). Examples run with
`cargo run --release -p galerkin --example <name>`:

| Example | What it shows |
|---|---|
| `bench` | timings for a 3-element Yagi, free space and over ground |
| `accuracy` | the fast quadrature settings against full quadrature |
| `reuse` | blended sweep tables against exact ones |
| `lubench` | blocked against unblocked LU |
| `crosscheck` | tabulated ground couplings against direct Sommerfeld integration |
| `kernel_cost` | fill time and impedance of the reduced and exact kernels on two Yagis |
| `thick_dipole`, `stepped_dipole`, `end_caps` | thick wires, stepped radii and end caps against references |
| `hillside` | a dipole's pattern as the slope grows |
| `terrain` | terrain against level ground, the slope and the second ground's cliff |
| `cliffcheck` | the second ground's cliff against nec2c (needs nec2c pattern dumps) |
| `wireant_json` | an antenna from wireant's `get_antenna` JSON, with each kernel, cap setting and segment density |

The `python/` folder holds the frozen Python prototype the reference values came
from, and the reference tools ([python/README.md](python/README.md)). No Python is
needed to build, run or test.

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE) or
  <https://www.apache.org/licenses/LICENSE-2.0>)
- MIT license ([LICENSE-MIT](LICENSE-MIT) or <https://opensource.org/licenses/MIT>)

at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted
for inclusion in the work by you, as defined in the Apache-2.0 license, shall be
dual licensed as above, without any additional terms or conditions.
