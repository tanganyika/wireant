# wireant

A program for Linux, Windows, macOS and Android for modelling antennas: impedance, SWR, gain, front-to-back,
radiation patterns (2D and 3D), frequency sweeps and an optimizer. It is written in Rust with
egui, and the heavy calculations run on every processor core.

Despite the name, wireant isn't limited to wire antennas. Wires are the building block, but a
model can also include:

- **conducting plates**: reflectors, ground screens and car-body panels, with monopoles fed
  against them;
- **transmission lines**: feed lines, phasing lines and stubs;
- **baluns, ununs and coax chokes**, modelled as real windings with their losses;
- **matching networks**: L networks, gamma matches and coax sections, designed for you and
  added to the model;
- **ground systems**: buried radials, ground rods and counterpoises, a second ground such as
  the sea or a cliff edge, sloping ground for hillside sites, and the terrain around a site (hills, ridges, valleys);
- **arrays**: stacked and bayed copies of an antenna, fed in phase.

Around the model it also gives antenna reports, great-circle maps and RF exposure maps.

It was built as an independent take on the classic MMANA-GAL basic workflow. It is **not**
affiliated with or endorsed by the MMANA-GAL authors (JE3HHT, DL1PBD, DL2KQ), and contains none of
their code or files. MMANA-GAL basic is freeware for private use from <http://www.gal-ana.de/basicmm/>.

## Features

- **Three engines, plus your own NEC** (choose under Calculate → Engine; see [Engines compared](#engines-compared))
  - **Galerkin** (default): built-in, multi-threaded, in-process
    ([galerkin/](galerkin/README.md); called wiremom up to 0.12.3). It uses MPIE with
    triangle currents and Galerkin testing, perfect or Sommerfeld real ground,
    wires in the ground, transmission lines and plates. Sweeps share Sommerfeld
    tables.
  - **MININEC-style** solver: the method MMANA uses. Real ground only affects the
    far field.
  - **NEC-2**: bundled public-domain `nec2c` with Sommerfeld-Norton real ground.
    Sweeps run many NEC-2 processes in parallel.
  - **External NEC** (experimental): your own licensed copy of NEC-4 or NEC-5, or
    another NEC program, as EZNEC does; see [Using your own NEC-4 or NEC-5](#using-your-own-nec-4-or-nec-5).
- **Files:** open and save MMANA `.maa`, NEC `.nec`
  (including 4nec2 `SY` symbols, helices, arcs, GM/GR/GX, `TL` lines and `SM`/`SC`
  plates), and EZNEC `.ez` (with its transmission lines, stubs, L networks,
  transformers and current sources).
- **Tabs:**
  - Geometry;
  - View:
    - click a wire to zoom in;
    - right-click a wire to edit it (length with the start, centre or end kept
      fixed, end points, radius, segments, insulation; joined wires follow);
    - scroll bars and right-drag move the view;
    - scale bar;
    - **Draw wires** mode:
      - *New wire*: drag to draw a wire; starting on a wire end joins it there.
        Release opens the wire editor so the exact length can be typed in.
      - *Adjust*: drag a wire end to change the length along the wire, or with
        Shift to move the end freely. Wire ends joined there follow. Drag a wire
        to move it.
      - Wires are drawn in the plane facing you (or a fixed XY, XZ or YZ
        plane) through the point the drag starts from, or through the origin.
        Ends snap to other wire ends and to a chosen grid.
      - A live readout shows the length and coordinates. Ctrl+drag rotates the
        view, and Undo (Ctrl+Z) reverses drawing changes;
  - Calculate: impedance, SWR, gain, F/B and the −3 dB beamwidths in the
    horizontal and vertical patterns;
  - Far field plots (movable gain marker);
  - 3D pattern (ARRL / dB / linear);
  - Frequency sweep;
  - Optimizer: changes wire lengths, positions or ends towards low SWR, jX near 0,
    high gain or high F/B. Wire ends joined to other wires or to the ground stay
    joined; click **Use optimized antenna** to keep the result.
- **Efficiency and power budget:** each calculation shows how much of the input
  power is radiated and how much is lost in the wires, loads, lines and the ground
  (Calculate tab, report and MCP), on every engine.
- **Modelling:** wire materials, voltage and current sources, lumped loads (R+jX, L/C/Q traps, series/parallel
  RLC), wire insulation (velocity factor), free / perfect / real ground, F/B rear
  range.
- **Transmission lines (Galerkin and NEC-2 engines):** feed lines, phasing lines and
  stubs between any two places on wires. Each has an impedance, length, velocity
  factor, loss and reversal.
- **Transformers and chokes:** baluns and ununs (49:1, 9:1, 4:1…) as coupled
  windings with primary inductance, leakage, core loss and a compensating
  capacitor, fed in at the source with one click (Galerkin and NEC-2 engines);
  air-wound coax chokes as a load on the coax shield, from turns and diameters;
  ferrite chokes (toroids or sleeves of #31, #43, #52, #61, #73, #77 mix) and
  transformer cores from the mixes' measured complex permeability, so their
  impedance and loss follow the frequency across a sweep.
- **Plates (Galerkin engine):** flat conducting plates (reflectors, ground screens,
  car-body panels) meshed into triangles. A wire ending on a plate connects to it,
  so a monopole can be fed against a plate.
- **Ground systems (Galerkin engine):** wires may run below z = 0 over real ground.
  Ground rods, buried radials and counterpoises are modelled in full, including
  the ground loss.
- **Second ground (all engines):** a different ground beyond a straight
  boundary at any bearing, or outside a circle, optionally lower (a cliff or
  bank), such as the sea next to a portable station or a salt marsh. As NEC-2's
  GD card, it changes the ground reflection in the patterns; the currents and
  impedance see the ground under the antenna. Galerkin and MININEC can share each
  ray's reflection between the grounds over its first Fresnel zone, which matters
  when the shore is close. NEC-2 (and the "reflection point" option) uses the
  ground where each ray reflects. The View tab draws the boundary in blue. Ground
  presets fill in typical εr and σ.
- **Sloping ground (Galerkin engine):** a hillside: the perfect or real ground
  tilted by a slope through the origin, falling toward any bearing. Wires keep
  their coordinates (masts stay vertical); radials lying on the slope and buried
  wires are measured against it. The patterns reach below the horizon downhill,
  where the takeoff angle drops by about the slope. The slope runs on for ever,
  so low-angle gain toward the valley is optimistic.
- **Terrain (Galerkin engine):** the ground's height along one or more bearings
  around the site, as HFTA: each slope reflects on its own, ridges cut low rays
  as knife edges, and the patterns show a hilltop's lower takeoff angle or a
  valley's lost low angles. Profiles are typed in, imported from text files
  (metres or feet), or fetched all round the site from map elevation data
  (**From elevation data…**: give the antenna's latitude and longitude; the AWS
  Terrain Tiles, built from SRTM and national surveys, are downloaded once and
  cached; after that, ticking Terrain on any antenna fills it in for your site). They are blended between bearings and drawn in the View tab. Terrain
  shapes the patterns only; the impedance sees the ground under the antenna.
- **Tools menu:**
  - **Resonance finder:** sweeps a range on all cores (31 points by default),
    finds every reactance zero, and refines each with a few extra solves. The
    bandwidth edges are found by solving too, so they're accurate even when the
    band is narrower than the point spacing. Large models take a while: about
    one second per solve at 1,350 unknowns, so about a minute for a search. For each resonance it shows
    the type (series or parallel), R, SWR, the SWR bandwidth against the
    reference impedance, the bandwidth once matched to its own resistance, and Q
    (f·|dZ/df| / 2R). Plots of SWR and R/jX are included. "Use frequency" sets
    the working frequency; "Match…" opens the match calculator with that
    impedance.
  - **Match calculator:** for an impedance (typed in, from the last
    calculation, or from a resonance) and a target (default 50 Ω):
    - every L network (L and C, series or shunt first), with values, marked as
      low-pass or high-pass;
    - a gamma match: rod length and series capacitor, from element and rod
      diameters and spacing (the ARRL Antenna Book transmission-line model;
      approximate, so check by modelling the rod);
    - coax sections: a Regier series section of a chosen impedance (75, 93,
      35 Ω, …), or a length of feeder to a real-impedance point plus a
      quarter-wave transformer, as electrical degrees and metres at a velocity
      factor;
    - **Add to the antenna** puts the chosen solution into the model: L-network
      parts on a line from a small feed wire, the gamma rod, strap and
      capacitor as wires (with the rod length and capacitor tuned by the model
      itself), or the coax sections as lines.
  - **Antenna report (PDF):** an A4 report of the antenna (settings, a picture
    as on the View tab with its viewing direction, wire numbers and current
    colours, loads, lines, plates, comment), the Calculate tab's latest result
    with its efficiency and power budget, notes and results history, the horizontal and vertical patterns, and the
    resonance finder's and match calculator's current results with their plots.
    The save dialog suggests the antenna file's name with `.pdf` in its folder,
    or `untitled.pdf` in the last folder used. The PDF is written directly, with
    vector plots and standard PDF fonts, so nothing else needs installing.
    Once saved, the report opens in the default PDF viewer.
  - **Stack / bay array:** turns the antenna into an array of copies of itself,
    stacked one above another and/or bayed side by side, all fed in phase. The
    spacings start from the antenna's −3 dB beamwidth (DL6WU), and wires such as
    a mast or cross boom can be shared between the copies. **Undo** brings the
    single antenna back.
  - **Great circle map:** lays the horizontal pattern over an azimuthal
    equidistant world map centred on your Maidenhead locator, with the short and
    long paths. Set or drag the antenna's bearing, or click a place on the map to
    point the beam there; hover to read the locator, bearing, distance and gain.
  - **RF exposure:** maps the E and H fields around the antenna against ICNIRP
    1998, ICNIRP 2020 or FCC general-population reference levels, from the PEP,
    mode and time on air. It shows the limit as 3D surfaces around the antenna
    (with 30 % and 10 % surfaces) or as a coloured slice through a plane, with how
    far the limit reaches. The antenna report includes exposure maps too.
  - **Engine comparison report (PDF):** with an external NEC program set,
    calculates the antenna with Galerkin and with that program and puts the two
    side by side: impedance, SWR, gain, F/B, efficiency, overlaid patterns and a
    21-point sweep.
- **Help** (Help menu, or F1 for the tab you are on): help pages built into the program.
  They are also in [docs/help](docs/help/README.md).
- **Preferences** (File → Preferences): whether to start with a blank antenna or the
  last one opened, whether to calculate antenna files as soon as they're opened,
  the engine used at start-up and the external
  NEC program. The last folder used for open/save is remembered too.
- **MCP server:** `wireant --mcp` lets AI assistants build, load, calculate,
  sweep and optimise antennas; see [Use from an AI assistant (MCP)](#use-from-an-ai-assistant-mcp).

## Use from an AI assistant (MCP)

`wireant --mcp` runs the program as a [Model Context Protocol](https://modelcontextprotocol.io)
server instead of opening a window. An MCP client such as Claude Code or Claude Desktop starts
it and talks to it over stdin/stdout (JSON-RPC, one message per line). The server keeps one
current antenna between calls.

Claude Code:

```bash
claude mcp add wireant -- /path/to/wireant --mcp
```

Other clients take the same command in their configuration, e.g. Claude Desktop's
`claude_desktop_config.json`:

```json
{ "mcpServers": { "wireant": { "command": "/path/to/wireant", "args": ["--mcp"] } } }
```

| Tool | What it does |
|---|---|
| `list_examples` | built-in example antennas and which engines are available |
| `new_antenna` | start from an example or an empty antenna |
| `open_file`, `save_file` | `.maa`, `.nec` and `.ez` files, as in the program |
| `get_antenna`, `set_antenna` | the whole antenna as JSON |
| `update_antenna` | change it with a JSON Merge Patch, e.g. `{"freq_mhz": 7.1, "ground": {"kind": "real"}}` |
| `set_wire`, `delete_wire` | change, add or remove one wire (sources and loads on a deleted wire go too) |
| `calculate` | impedance, SWR, gain and direction, F/B, efficiency and power budget (radiated, wires, loads, lines, ground); optional azimuth and elevation pattern cuts |
| `sweep` | R, X, SWR (and gain, F/B) over a frequency range |
| `optimize` | the optimizer: wire lengths, positions or ends against SWR, X, gain and F/B weights |
| `fetch_terrain` | fill the terrain with profiles all round from map elevation data, for a latitude and longitude (downloads, needs the network) |
| `report` | the PDF antenna report, as Tools → Antenna report: calculates, finds resonances and suggests matches itself; saved next to the antenna's file unless given a `path` |

`calculate`, `sweep`, `optimize` and `report` take an optional `engine` (`galerkin`, `mininec`, `nec2`,
or `external` once it is set up under Preferences),
and `calculate` and `report` an optional `freq_mhz`, for that call only. The server starts with the
Preferences start-up engine; `WIREANT_ENGINE` overrides it, as for the program. In the JSON, wires are numbered from 0; units are metres, MHz and ohms.

## Engines compared

| | **Galerkin** (default) | **NEC-2** (nec2c) | **MININEC** |
|---|---|---|---|
| **How it calculates** | Mixed-potential method: current shapes overlap between neighbouring segments and are tested the same way | Classic NEC-2 method: point-tested, with a three-term current shape on each segment | Pulse currents, the original MININEC approach used in MMANA |
| **Real ground in impedance and currents** | Yes (Sommerfeld) | Yes (Sommerfeld–Norton) | No: perfect ground for the currents, real ground only in the pattern |
| **Wires in or through the ground** (radials, ground rods) | Yes | No | No |
| **Wires ending on real ground** | Treated as if the ground were perfect (warned) | Not reliable (warned) | Same as Galerkin |
| **Transmission lines** | Yes, with loss | Yes, lossless only | No |
| **Transformers** (baluns, ununs) | Yes | Yes | No |
| **Plates** | Yes, flat plates | No (NEC-2 patches are only for closed surfaces) | No |
| **Steel wire** (permeability) | Yes | Approximated (σ/μr) | Yes |
| **Sloping ground** (hillside) | Yes, exact for an endless slope | No | No |
| **Terrain** (profiles around the site) | Yes, patterns only | No | No |
| **Second ground area** (sea, marsh, cliff) | Gradual change across the boundary, or the ground where each ray reflects | Only the ground where each ray reflects (GD card) | Gradual change or reflection point, like Galerkin |
| **How it runs** | Inside the program, on all cores; sweeps reuse the slow ground calculation | A separate program run for each calculation, many at once | Inside the program, on all cores |

On the six built-in examples the three engines agree within 0.07 dB in gain. The
impedance spread is a few percent, except the Inverted V's reactance, where MININEC
differs from the other two.

In practice:

- **Free space or perfect ground:** all three agree closely.
- **Low antennas over real ground:** MININEC's impedance can be off. Its currents assume
  perfect ground, so a low dipole's feed resistance and resonance shift compared with
  Galerkin and NEC-2.
- **Ground-mounted verticals, buried radials, ground rods:** only Galerkin models these properly.
- **Feed lines, phasing lines and stubs:** Galerkin includes line loss, NEC-2 treats lines
  as lossless, and MININEC can't model them.
- **Comparing with MMANA:** MININEC is closest to MMANA.
- **Comparing with EZNEC, 4nec2 or other NEC tools:** NEC-2 is the standard reference.

## Using your own NEC-4 or NEC-5

NEC-4 and NEC-5 are licensed from Lawrence Livermore National Laboratory and can't be
bundled, but if you have a copy the program can run it, as EZNEC Pro does. Under
**File → Preferences → External NEC program**:

- **Program:** the NEC executable.
- **Arguments:** how it takes its file names. `{in}` and `{out}` become `in.nec` and
  `out.txt`, e.g. `{in} {out}` or `-i{in} -o{out}`. For a program that asks for the
  names instead, leave this empty and tick **Type the file names when the program asks
  for them**.
- **Runs at once:** how many copies sweeps and the optimizer may start together
  (0 = one per processor thread); set 1 if the licence allows only one.

**Save and test** calculates the half-wave dipole with it. Then choose **External NEC**
under Calculate → Engine (or make it the start-up engine).

Each calculation writes a NEC card deck (`GW`, `GE`, `GN`, `LD`, `TL`, `EX`, `FR`, `RP`, …)
to `in.nec` in a temporary folder and runs the program there. The report is read from
`out.txt`, any other file the program writes, or what it prints ("ANTENNA INPUT
PARAMETERS", "RADIATION PATTERNS"). The deck follows what EZNEC writes:

- NEC-5 (told from NEC-4 by its banner on a first test run, kept per program) gets
  sources, loads and line ends on segment ends (nodes, with a wire's start node as `-1`);
  NEC-4 gets them on segment centres.
- `GE -1` when any wire is below the ground, `GE 1` over ground otherwise, `GE 0` in free
  space (NEC-5 with a second field, `-1`, as EZNEC writes it).

Where wires join at or below the ground surface, wireant checks that NEC's segment
currents balance there and warns if they don't (NEC may not have joined the wires, and
its results can't then be trusted). It is still **experimental**: checked with real
NEC-5 on a 20 m vertical over 32 buried radials, run both from wireant and from EZNEC,
which agree with Galerkin (30.6% and 33.7% efficiency for 5 m and 8 m radials, against
NEC-5's 30.65% and 33.78%). The last run's input, output and
messages are kept (Preferences shows where) so that a run that fails can be looked at.

## The Galerkin engine

The Galerkin engine is wireant's own thin-wire method-of-moments solver, in
[`galerkin/`](galerkin/README.md). It uses the **mixed-potential integral equation
(MPIE)**, the formulation NEC-5 moved to, with triangle basis functions and
**Galerkin testing** (each current shape is tested with the same shape), which is
where its name comes from. It was written from the published literature, not from NEC
source code, and was developed as a separate project, *wiremom*, up to wireant 0.12.3.
It is pure Rust (`num-complex`, `rayon`, and `complex-bessel`, a Rust port of Amos'
complex Bessel functions). The matrix fill, LU, Sommerfeld tables and frequency sweeps
run on all cores.

What the engine itself can do, beyond what the [Features](#features) list says:

- **Thick wires:** an exact tube kernel, so segments can be as short as half a radius;
  stepped radii join correctly. Free wire ends get flat end caps, as on a solid rod;
  pipe materials, or choosing open under **Wire ends**, leave them open as NEC does.
- **Segmentation:** equal or arbitrary segment lengths per wire, such as MMANA-style
  tapers.
- **Sources** with phase at interior nodes, wire joints, junctions and ground
  connections.
- **Loads:** series and parallel RLC, fixed impedances, open circuits. Skin-effect loss
  from the conductivity and permeability, and extra series inductance per metre for
  insulation.
- **Transmission lines and two-ports** between gaps, with NEC's TL/NT semantics (Z0,
  length, velocity factor, loss, crossed, end shunts).
- **Results:** impedance, VSWR, gain with its θ and φ parts, radiated power,
  efficiency, current distribution, and current elements for an outside far-field
  code.

### How it works

1. **Mesh.** Wires are cut into segments, and segment ends that meet become shared
   nodes. A node shared by *k* wire ends carries *k* − 1 triangle basis functions. On
   perfect ground, an end at z = 0 gets a half-triangle completed by its image.
2. **Matrix.** `Z_mn = jωμ ∬ Λm Λn (ŝm·ŝn) G + (1/jωε) ∬ Λm′ Λn′ G`. Segment pairs
   closer than a few radii use the **tube (exact) kernel**: the current is spread round
   each wire's surface and G averaged over both circumferences,
   `R² = d² + a₁² + a₂² − 2a₁a₂ cos φ`. Its static part is a complete elliptic integral
   whose logarithmic singularity is taken out and integrated analytically; the rest is
   Gauss–Legendre, split at the singular point and on the radius scale. Pairs farther
   apart use the reduced kernel `R² = d² + a₁² + a₂²`, which matches the tube kernel's
   1/R expansion to O(a⁴/d⁴). The tube kernel stays accurate with segments down to half
   a radius, where the thin-wire reduced kernel (current on the axis, `R² = d² + a²`)
   breaks down. Wires of different radius meet correctly (checked against a stepped
   tube). With end caps, a basis function carries the current onto the end disk, whose
   charge balances the last segment's. A thick element is then electrically longer, and
   its resonance no longer drifts with the segment length, as an open end with zero
   current does (it converges slowly). Insulated wires and ends on the ground or on
   plates are left open.
3. **Ground.** Images handle perfect ground. Over real ground, the reflected field is a
   Sommerfeld integral over TE and TM Fresnel-reflected plane waves
   ([galerkin/src/sommerfeld.rs](galerkin/src/sommerfeld.rs)). As in NEC-2, the
   near-singular image `Γ0 = (ε−1)/(ε+1)` is handled analytically and the remainder is
   tabulated per frequency and spline-interpolated. Tables are normalised in kR, so a
   sweep shares one table per frequency bucket, blended between neighbouring
   frequencies.

   **Wires in the ground** are handled the same way, from the other side of the
   surface. A wire that crosses z = 0 gets a node on the surface (uniform wires are
   re-cut evenly on each side), and every segment lies in one medium. The kernel
   depends on the media of each pair of segments:

   | Pair | Kernel |
   |---|---|
   | air–air | free space + Γ0 image + tabulated remainder (as above) |
   | ground–ground | free space with the ground's complex wavenumber k√ε and permittivity, a −Γ0 image, and a remainder table built from inside the ground |
   | air–ground | the field transmitted through the surface. Its quasi-static part (the free field with the charge term scaled by 2/(1+ε)) is integrated analytically; the remainder is interpolated from a 3-D table over distance, source height and observer depth. Each table row shares one set of Bessel evaluations across all heights and depths |

   Buried currents radiate into the air through the Fresnel transmission coefficients,
   found by reciprocity. A wire that stops on the surface from above, with nothing
   continuing below, carries no current into the ground: a point contact has a very
   high spreading resistance, which is why real installations use rods or radials.
4. **Plates.** Plates are meshed into triangles. Each interior edge carries an RWG
   function, and edges shared by more than two triangles (plates meeting at a seam) get
   one per extra triangle. The 1/R part of the Green's function over a source triangle
   is integrated analytically (Wilton–Graglia potential formulas), the smooth rest with
   a 7-point rule. The same formulas couple wires to plates. wireant puts a mesh line
   through every point where a wire ends on a plate. There the wire gets a **junction**
   function: its wire half carries the current to the vertex, and on the triangles
   round the vertex it continues as `(r−v)/(Θ|r−v|²)·(1 − ((r−v)·n)²/h²)`, exactly 1 A
   leaving the vertex, no normal current on any edge, bounded divergence. Its 1/|r−v|
   singularity is resolved with subtriangles graded geometrically toward the vertex.
   Images and the Sommerfeld remainder treat plates like wires.
5. **Networks.** Transmission lines, transformers and other two-ports join gaps, as in
   NEC. The wire structure is solved once per port, for a unit voltage there, which
   gives its admittance seen from the ports. The networks' admittances are added, and
   the small port system is solved with the source voltages fixed. A source on a port
   drives the line and the wire in parallel, and a 0 V source is a short (for stubs).
6. **Solve and far field.** Z I = V by parallel LU, then the far field is integrated
   over the currents, adding the image weighted by the Fresnel coefficients over real
   ground.
7. **Second ground.** As NEC-2's GD card, it changes only the reflection in the far
   field; the currents are solved over the ground under the antenna. NEC-2 takes the
   ground at each ray's reflection point, which makes the pattern jump where that point
   crosses the shore. By default the Galerkin engine shares the reflection between the
   grounds by the physical-optics integral across the edge (a complex Fresnel integral
   of the edge's distance from the reflection point, in Fresnel-zone units), for each
   current element. This gives a smooth change while the shore is inside the first
   Fresnel zone, and NEC-2's switch far from it. Low rays from low antennas have zones
   hundreds of metres long, so a shore well beyond the reflection point still matters.
   The "reflection point" option gives NEC-2's behaviour.
8. **Sloping ground** ([galerkin/src/slope.rs](galerkin/src/slope.rs)). A tilted
   half-space is a flat one in turned coordinates, so the antenna is rotated into the
   ground's frame, solved there exactly as above (images, Sommerfeld tables, buried
   wires), and the results are turned back. Downhill the pattern reaches below the
   horizon; it is zero below the sloping surface. `cargo run --release -p galerkin
   --example hillside` shows a 20 m dipole's pattern as the slope grows: the whole
   pattern tilts with the ground.
9. **Terrain** ([galerkin/src/terrain.rs](galerkin/src/terrain.rs)). As in HFTA, the
   ground's height along each bearing (a profile of straight facets) shapes the far
   field; the currents still see the ground under the antenna. Toward each bearing the
   terrain is taken as two-dimensional. Every facet reflects with its own image and
   Fresnel coefficients at the ray's grazing angle to it, weighted by the
   physical-optics integral over its lit part: a Fresnel integral at the exact path
   difference, with the end-point amplitude, spreading and obliquity of a point source
   over the facet. Where two facets meet, their edge terms cancel as on a continuous
   surface, so a gently curving profile gives a smooth pattern. Ridges in front cut the
   direct ray and, seen from the image, the reflected rays as knife edges: the exact
   Fresnel factor where a ridge blocks the ray, and ITU-R P.526's smooth loss where it
   only comes close (the exact factor's ripple there would count the ridge's
   diffraction twice). A level profile is exactly level ground. `cargo run --release -p
   galerkin --example terrain` compares it with level ground, the slope and the second
   ground's cliff, and shows a hill, a hilltop and a valley.

### Validation

`cargo test --release` runs these checks on the engine, besides wireant's own:

- **Reference values** (`galerkin/tests/data/reference.json`), frozen from the engine's
  original [Python prototype](galerkin/python/README.md) and from nec2c: 12 antennas in
  free space, on perfect ground and over four soils. The engine matches the prototype
  to 1e-13 (free space, perfect ground) and 1e-5 (real ground), and nec2c within 1–3% in
  impedance and 0.01–0.24 dB in gain.
- **Sommerfeld integrals** at 49 points over 7 soil and water types, matching the
  prototype to 1e-9. With perfect-conductor coefficients they also reproduce the
  closed-form image field.
- **Wires near and in the ground.** nec2c can't model buried wires, so these checks are
  independent derivations, exact limits and classic results:
  - the guided wave along a long wire parallel to average ground, from 0.1 m up to
    0.1 m down and 2 mm (two radii) either side of the surface, matches the modal
    equation of an infinite wire, solved separately in a 2-D spectral form
    (`galerkin/python/tools/near_ground_reference.py`): within 1.2% in the complex
    propagation constant, also with segments 250 times the wire's height;
  - the field transmitted into the ground matches an independent derivation from the
    Fresnel coefficients to 1e-5 (all five components), and so do the reflected fields
    on both sides;
  - a current through the surface: the matrix entries of a vertical rod through the
    ground match an E-field Galerkin calculation with those fields, and the rod's
    crossing basis has only radiation resistance over a lossless dielectric ground (it
    used to have −11 Ω at ε = 13, from closed-form potentials that jump at the surface;
    a short vertical over shallow radials then had a negative input resistance);
  - a cross-section of the wire (`galerkin/python/tools/xsec`): its near field, moved
    from 3 mm above to 3 mm below the surface and put into the model of a 20 m vertical
    with 16 radials, gives what the model with buried radials gives (25.8% efficiency);
  - with a transparent "ground" (ε = 1, σ = 0), buried, surface-crossing and coupled
    wires reproduce free space exactly;
  - the transmitted field matches the free field through a transparent ground, and its
    quasi-static part matches its closed form;
  - the reflection seen from inside the ground, with perfect-conductor coefficients,
    reproduces the image field with the complex ground wavenumber;
  - two 2 m ground rods at 10 kHz: 88.5 Ω, against 89.8 Ω from Dwight's formula;
  - the matrix stays symmetric (1.8e-5) with wires on both sides;
  - buried radials: more radials raise a vertical's efficiency;
  - the ground-side and air-to-ground tables match direct Sommerfeld integration (to
    under 2% and 0.5% point by point, out to grazing angles in sea water), and
    tabulated couplings change a radial system's impedance by about 1e-6
    (`--example crosscheck`);
  - a quarter-wave vertical over 16 radials in sea water gives 39 Ω at 86% efficiency;
  - over 32 buried radials in average ground, a vertical's efficiency rises steadily
    with radial length and levels off (23% at 2 m, 31% at 5 m, 34% at 10 m, 14.15 MHz).
  - Not a test that runs here, but checked once: real NEC-5 on that 32-radial vertical
    agrees within 0.1 percentage point of efficiency and 3 Ω of reactance (see
    [Using your own NEC-4 or NEC-5](#using-your-own-nec-4-or-nec-5)).
- **Plates:**
  - the analytic triangle integrals match brute force and a closed form;
  - a lossless dipole or monopole with a plate radiates exactly its input power;
  - the matrix stays symmetric (to 1e-6) with plates and junctions;
  - a dipole over a plate agrees with an equivalent wire-grid plate (1% in impedance,
    0.2 dB in gain);
  - plate meshes converge (90.55 → 90.27 → 90.22 Ω);
  - a 2 λ plate approaches the infinite ground plane: within 0.4% in impedance for a
    dipole, 5% for a monopole fed against it;
  - a monopole fed against a 1 λ plate converges to 39.9 Ω (wire grids approach this
    slowly from below).
- **Transmission lines:** a λ/2 line repeats the antenna's impedance, a λ/4 line
  inverts it (Z0²/Z), and any length and velocity factor follows the textbook formula
  (to 1%). Shorted λ/4 and λ/8 stubs match theory. A 1 dB line takes 1 dB of
  efficiency. A crossed line flips a pair of dipoles from broadside to end-fire.
  nec2c's `TL` card agrees within 2.3%.
- **Thick wires:** published and independently computed thick-dipole admittances
  (Saoudy), `galerkin/tests/thick.rs`.
- **Physics checks:**
  - dipole impedance and 2.15 dBi gain;
  - convergence with segmentation; tapered against uniform segmentation;
  - matrix symmetry;
  - monopole = ½ dipole, +3 dB;
  - skin-effect and steel loss against analytic values, insulation inductance;
  - loads and traps;
  - sources at wire joints; phased sources;
  - real-ground limits: the perfect-conductor limit, the null at the horizon,
    efficiency below 1;
  - sweep table sharing; current elements against the built-in far field;
  - second ground: NEC-2 mode matches nec2c's linear cliff (GD card, with and without
    a 5 m drop, horizontal and vertical dipoles) within 0.1 dB away from the
    transition angles; a distant boundary changes nothing; radius 0 gives the second
    ground everywhere; the Fresnel transition is continuous and matches NEC-2 far from
    the shore;
  - sloping ground: a tilted perfect ground matches the dipole and its explicit mirror
    image in free space (impedance to 1e-6, gain and both polarisations in every
    direction above the slope, nothing below it, efficiency 1); a tilted real ground
    matches the antenna turned by hand over level ground (to 1e-9); slope 0 is level
    ground;
  - terrain: a level profile is exactly level ground (also with buried radials and
    over perfect ground); a long sloping profile matches the slope model (0.05 dB,
    above the slope); a cliff profile agrees with the second ground's cliff within
    1.2 dB above 4° (horizontal dipole) and 1.5 dB above 6° (vertical); a profile
    curving 0.1° more every 50 m gives a pattern as smooth as a single bend's; a
    reflection under a distant ridge is the image's knife-edge factor (the two-ray
    model); a high ridge cuts the low angles toward it by 13 to 18 dB and a hilltop
    raises them by 10 to 20 dB.

No Python is needed to build, run or test. The prototype in `galerkin/python/` is a
frozen reference: `galerkin/python/tools/make_reference.py` regenerates the JSON if the
reference cases ever need to change.

### Speed

`cargo run --release -p galerkin --example bench` times a 3-element Yagi (70 segments)
in the engine alone. On 12 threads:

| | Solve | Pattern (5,000 directions) | 24-point sweep |
|---|---|---|---|
| Free space | 1.3 ms | 14 ms | 9 ms |
| 15 m over average ground | 23 ms | 30 ms | 106 ms |

A vertical with a ground rod and 8 buried radials (about 120 segments) solves in 70 ms;
with the air-to-ground couplings integrated directly it took 750 ms. What keeps it fast:

- **Adaptive quadrature:** distant segment pairs get fewer Gauss points. The singular
  part is analytic anyway; this changes impedances by about 1e-9.
- **Far-field samples sized to the segments:** 2 per segment under about λ/8, more for
  longer ones.
- **Ground tables limited to the geometry:** they cover only the distances and angles
  the antenna produces.
- **Blocked LU:** panels of 64 columns, with the trailing update in cache-sized tiles
  (as LAPACK's getrf), about 37 GFLOP/s on 6 cores: 1,350 unknowns factor in 0.17 s
  (0.71 s unblocked), 2,000 in 0.47 s (`--example lubench`).
- **Reciprocity:** distant segment pairs are integrated once and transposed; near
  pairs, where the quadrature isn't exactly symmetric, both ways.
- **Fewer points for the ground remainder between distant segments:** 2 per segment
  instead of 6 beyond about three segment lengths (the remainder is smooth on the scale
  of the distance). This halves the fill for large models over ground, with no change
  in the fourth decimal of impedance.
- **Tabulated air-to-ground couplings** for buried wires: one table row per horizontal
  distance, with its Bessel functions shared across all heights and depths.
- **Blended tables in sweeps:** a sweep builds tables at frequency buckets 4% apart and
  blends the two round each frequency (error under about 5e-5). A single calculation
  builds one exact table.

`--example accuracy` compares the fast settings with full quadrature, and
`--example reuse` the blended tables with exact ones.

### References

- R. F. Harrington, *Field Computation by Moment Methods* (1968).
- D. R. Wilton, C. M. Butler, IEEE Trans. AP-24, 1976 (thin-wire integral equations).
- D. R. Wilton, N. J. Champagne, IEEE Trans. AP-54, 2006 (evaluating the exact
  thin-wire kernel).
- S. A. S. Saoudy, *Input admittance of linear antennas with wide feed gaps*, PhD
  thesis, University of Manitoba, 1987, App. B (thick-dipole admittance tables used in
  the tests).
- S. M. Rao, D. R. Wilton, A. W. Glisson, IEEE Trans. AP-30, 1982 (RWG, for plates).
- K. A. Michalski, J. R. Mosig, IEEE Trans. AP-45, 1997 (layered-media Green's
  functions).
- G. J. Burke, E. K. Miller, IEEE Trans. AP-32, 1984 (Sommerfeld treatment in NEC).
- W. C. Chew, *Waves and Fields in Inhomogeneous Media* (1990), ch. 2.
- D. E. Amos, ACM TOMS 12, 1986 (complex Bessel functions).
- ITU-R P.526 (diffraction), used for ridges in the terrain.

## Known limitations

These are the weaker spots, with how far they have been checked.

- **Wire-to-plate junctions (monopole fed against a plate):** nothing independent
  confirms the exact impedance.
  - The plate model converges smoothly as the mesh is refined: 39.9 Ω for a λ/4
    monopole on a 1 λ square plate, in line with published values for that size
    of ground plane.
  - Energy is conserved.
  - An equivalent wire-grid model differs by up to about 8%, approaching the
    plate result as the grid gets finer. (Wire grids themselves are known to be
    unreliable at a feed junction.)
- **Wires in the ground:** no other program available here can model them.
  nec2c can't: it gives a meaningless 259 − j232 Ω for a vertical connected to
  average ground. The engine is checked against exact limits, a classic
  ground-rod formula (Dwight, within 1.5%) and independent derivations of the
  wave along wires just above and below the surface (within about 1%) and of the
  field passing into the soil. One whole antenna has been compared with real NEC-5
  (a vertical over 32 buried radials: within 0.1 percentage point of efficiency and
  3 Ω of reactance); none yet with measurements.
- **Wires lying on real ground** (height 0, such as radials laid on the soil) are
  modelled 1 cm under the surface, in the soil, with the ground's losses, or, if
  you choose (Ground: Wires at height 0), on top of the soil in the air, just
  touching it. A real radial is somewhere between: newly laid wire is nearer the
  second, wire that grass has grown round nearer the first. The two differ
  noticeably (26% against 29% efficiency, 48 against 39 Ω, for a 20 m vertical
  with 16 radials 5 m long over average ground), so the results give the
  impedance and efficiency for
  both. The reason is that a wire's loss and wave speed are set mostly by the
  few millimetres around it, and thin-wire engines (NEC included) can only put
  those millimetres wholly in air or wholly in soil, not partly in each. Even an
  exact calculation would hinge on details nobody measures: how far the wire has
  sunk in, the grass and leaf litter round it, how wet it is. The Ground help
  page ("Why a wire lying on the ground is hard to model") explains this in full.
- **Wires that only stop on the surface of real ground**, with nothing lying on
  it or below it (no rod or radials), use a perfect-ground stand-in for the
  currents. A point contact into lossy earth can't be modelled. The warning
  suggests adding a rod or radials.
- **Speed:**
  - **Buried wires:** a vertical with 8 buried radials takes about 70 ms per
    frequency (sea water needs finer tables: about 0.3 s for 16 radials).
  - **Everything else:** for the 3-element Yagi (24-point sweep with gain and
    F/B, 12 threads), Galerkin takes about 110 ms in free space, against 90 ms for
    MININEC and 170 ms for NEC-2. On perfect ground all three take about
    130 ms. Over real ground Galerkin takes 350 ms, NEC-2 210 ms, and MININEC
    130 ms (but MININEC doesn't put real ground into the currents). A single
    calculation is faster with Galerkin than with NEC-2 in every case.
  - **Large models (Galerkin):** the matrix is dense, so memory grows as N² and
    the solve as N³. A 1,350-unknown radial system lying in the soil takes about
    0.9 s per frequency (0.75 s fill, 0.17 s LU). There is no frequency
    interpolation of the matrix yet, and the tables for buried wires are rebuilt for
    every frequency of a sweep rather than blended.
- **Thick wires (Galerkin):** segments can be as short as half a radius. Wires
  closer than a few radii to each other are still treated as if their surface
  currents were uniform round the circumference (no proximity effect). The input
  susceptance of a thick wire grows slowly as the segments at the feed shrink: that is
  the feed gap's capacitance, real for an infinitesimal gap, not an error.
- **Line loss** is given in dB per 100 m at the calculation frequency; there's no
  frequency-dependent loss model or complex characteristic impedance.
- **Plates:** flat parallelograms only, above the ground (not in it). Large
  plates grow the problem quickly; a 1 m plate at 144 MHz is fine, but meshes of
  thousands of triangles take seconds.
- **NEC-2 engine:** plates are refused. Line loss is ignored, and a velocity
  factor becomes the equivalent electrical length. With automatic segmentation,
  NEC-2 gets uniform segments, because it is inaccurate next to the very short
  segments of the MMANA-style taper.
- **Second ground:** pattern only, as in NEC-2: currents, impedance and ground
  loss near the antenna come from the main ground, so put the station's own
  ground (e.g. the salt marsh it stands on) there. The cliff face doesn't reflect
  or diffract. Circular boundaries smaller than the Fresnel zone are
  approximate (taken as their tangent line). In NEC-2, a straight boundary at a bearing other than 0° is
  modelled by turning the antenna, which NEC-2 files can't express: exported
  decks keep the full description in a `CM wireant ground2` line, and NEC-2
  itself reads the GD card as a boundary along +X.
- **Sloping ground:** Galerkin only, a single endless slope through the origin,
  and not together with a second ground. It is exact for the currents and for rays
  reflecting near the antenna, but optimistic for low rays toward a valley, which in
  reality reflect from terrain far away.
- **Terrain:** Galerkin only, patterns only (the impedance and efficiency see the
  ground under the antenna), two-dimensional toward each bearing, one ground
  for all of it, and not together with a second ground. Within a few degrees of
  grazing the edge treatments are approximate: at a cliff, terrain and the second
  ground differ by up to 9 dB at 1° (the second ground's quadratic phase underrates
  the edge there). A ridge can raise the field at the lowest angles by breaking up
  the ground reflection's cancellation ("obstacle gain"), as it does in reality. The
  efficiency still uses the ground under the antenna. Each direction costs about
  0.2 ms with a 40-point profile. Elevation data is the surface, partly
  including trees and buildings, on a grid about 30 m across (it smooths sharp
  peaks: Snowdon comes out about 40 m low). Importing a profile file isn't available
  on Android yet. NEC files keep it
  in the `CM wireant settings` line, but the deck itself describes level ground.
- **Files:** transmission lines in EZNEC files are skipped on import. `.maa` files
  can't hold transmission lines or plates, and saved `.ez` files can't hold those, the
  second ground, a sloping ground or terrain; saving says what was left out. Use `.nec` to keep everything.
- **Wire editor:** changes apply immediately. Press Calculate again for new
  results; the old results stay on screen until you do.

## Sample antennas

Each release also has `wireant-<version>-sample-antennas.zip`: over forty ready-made models
in NEC format (the same files are in [`examples/`](examples)), sorted into folders: HF beams
(Yagis, Moxons, quads, delta loops), VHF and UHF beams, HF and VHF verticals, verticals with
buried or ground radials (including a 40 m 4-square), verticals with elevated radials, and
HF wire antennas (dipoles, inverted Vs, a fan dipole, a ZS6BKW, a loop, an off-centre-fed
dipole on its own and twice more with its coax and the coax's shield, once through a 4:1
current balun with a ferrite choke and once through a voltage balun with two, and a small
magnetic loop). Each one is optimised for gain and SWR at its design
frequency over average ground, and its Comment (Geometry tab) describes the antenna and gives the
modelled gain, feed impedance, SWR and bandwidth. Unzip them anywhere and open them with
File → Open.

## Install on Windows or macOS

Download a package from the repository's Releases page (or the latest run on the Actions
tab: Build → Artifacts):

- **Windows 10 or 11:** `wireant-<version>-windows-x64-setup.exe` installs it (for you
  alone, no administrator rights needed, or for all users) with a Start menu entry, an
  optional desktop shortcut, `.maa`/`.nec`/`.ez` file types and an uninstaller in
  Settings → Apps. Or take `wireant-<version>-windows-x64-portable.zip`, unzip it anywhere
  and run `wireant.exe`. Neither is code-signed, so SmartScreen may warn the first time:
  choose **More info → Run anyway**.
- **macOS (Apple Silicon and Intel, macOS 11 or later):** `wireant-<version>-macos-universal.dmg`.
  Drag **wireant** to Applications. It isn't notarised, so open it the
  first time with right-click → **Open**, or allow it in System Settings → Privacy &
  Security. Open antenna files with File → Open (double-clicking them in Finder doesn't
  load them yet).

Or install and update it from a package manager:

- **Windows:** `winget install tanganyika.wireant` (once the winget catalogue has accepted it).
- **macOS:** `brew install --cask tanganyika/wireant/wireant` (the cask clears the quarantine
  flag, so it opens without the right-click step).

The NEC-2 engine is inside the program on all three systems. Settings are kept in
`%APPDATA%\wireant` on Windows and `~/Library/Application Support/wireant` on macOS.

To make the packages, push a version tag (`git tag v0.2.0 && git push --tags`): the Build
workflow then tests on all three systems and attaches the packages to a GitHub release.
Ordinary pushes test and package on Linux only, for quick results; to build the
Windows and macOS packages without a release, use Actions → Build → **Run workflow**.

## Install on Linux

Each release has two Linux packages (x86-64, glibc 2.31 or newer: Linux Mint 20 or later,
Ubuntu 20.04 or later, Debian 11 or later, Fedora, openSUSE ...):

- `wireant_<version>_amd64.deb` for Linux Mint, Ubuntu, Debian, Zorin, Pop!_OS: open it
  to install with the software installer, or `sudo apt install ./wireant_<version>_amd64.deb`.
  It installs `/usr/bin/wireant` with a menu entry, icon and file types; remove it with
  `sudo apt remove wireant`.
- `wireant-<version>-linux-x86_64.tar.gz` for any distribution, without root: unpack it and
  run `./install.sh` (installs to `~/.local`).

Or add the APT repository once, and new versions arrive with the system's other updates
(Linux Mint, Ubuntu, Debian, Zorin, Pop!_OS):

```sh
sudo install -d -m 0755 /etc/apt/keyrings
curl -fsSL https://tanganyika.github.io/wireant/apt/wireant.gpg | sudo tee /etc/apt/keyrings/wireant.gpg >/dev/null
echo "deb [arch=amd64 signed-by=/etc/apt/keyrings/wireant.gpg] https://tanganyika.github.io/wireant/apt stable main" | sudo tee /etc/apt/sources.list.d/wireant.list
sudo apt update
sudo apt install wireant
```

If the window doesn't open, wireant tries plain OpenGL after the default renderer
(Vulkan/OpenGL ES), says why in a message box if neither works, and leaves the
message in `~/.cache/wireant/startup-error.txt` (`%LOCALAPPDATA%\wireant` on Windows).
`WIREANT_RENDERER=glow` starts it with OpenGL straight away. On Windows the default
renderer uses DirectX 12, as some older Vulkan drivers crash. If a graphics driver crashes
wireant while it starts, the next start uses OpenGL; `WIREANT_RENDERER=wgpu` tries the
default renderer again.

 To build it yourself you need Rust (<https://rustup.rs>) and a C
compiler (`sudo apt install build-essential` on Debian/Ubuntu/Zorin). Then:

```sh
./install.sh        # builds if needed, installs to ~/.local (menu entry, icon, file types)
./uninstall.sh      # removes it again
```

Or just build and run:

```sh
cargo build --release
./target/release/wireant [antenna.maa|.nec|.ez]
```

Command-line options: `--tab <name>` opens a tab, and `--screenshot out.png` saves a picture of the
window and exits (used for automated checks).

## Install on Android

Each release has `wireant-<version>-android-arm64.apk` for 64-bit ARM phones and tablets
(Android 8 or later). Download it on the phone and open it; Android asks once to allow
installing apps from the browser or file manager you used. Later releases install over it.

The Android app is the same program with a touch layout: on a phone the tabs move to a bottom
bar, and light or dark follows the phone. File → Open and Save use Android's file picker. It
has the Galerkin and MININEC engines only: there is no NEC-2 engine and no external NEC program,
because Android can't run them. To build the APK yourself, see [android/README.md](android/README.md).

## Project layout

| Path | What |
|---|---|
| `src/mom.rs` | built-in solver (segmentation, matrix fill, LU, far field, sweeps) |
| `src/nec.rs` | NEC-2 engine bridge (deck writer, report parser) |
| `src/gk.rs` | Galerkin engine bridge (antenna → Galerkin model, results → shared result types) |
| `galerkin/` | the Galerkin engine itself, a separate crate in this workspace (MIT OR Apache-2.0), with its own tests, examples and Python reference tools ([galerkin/README.md](galerkin/README.md)) |
| `nec2c/`, `build.rs` | bundled nec2c 1.3.1 source (public domain) and its build |
| `src/maa.rs`, `src/nec_file.rs`, `src/ez.rs` | file formats |
| `src/optimize.rs` | optimizer |
| `src/mcp.rs` | MCP server (`--mcp`) |
| `src/settings.rs` | settings file (Preferences) |
| `src/dem.rs` | terrain profiles from elevation data (tile download, cache, sampling) |
| `docs/help/`, `src/help.rs` | help pages (Markdown, built into the program) and the Help window |
| `src/app.rs`, `src/plots.rs` | user interface and plots |
| `MECHANICS.md`, `mechanics.json` | where each formula and value came from |
| `tools/cc.sh` | optional C compiler for nec2c (`NEC2C_CC=tools/cc.sh`; falls back to `zig cc` when no `cc` exists) |
| `.github/workflows/build.yml`, `packaging/` | CI and the Linux, Windows, macOS and Android packages |
| `android/` | Android app: builds the same sources into an APK ([android/README.md](android/README.md)) |

## Tests

`cargo test --release` runs wireant's tests (solver accuracy, file round trips, NEC-2
agreement) and the Galerkin engine's own (`-p wireant` or `-p galerkin` for one alone).

## Credits

- NEC-2: Lawrence Livermore National Laboratory (public domain); C translation `nec2c` by Neoklis Kyriazis (5B4AZ), bundled in `nec2c/` with its own README and COPYING.
- The Galerkin engine (`galerkin/`, developed as wiremom up to 0.12.3), licensed MIT OR Apache-2.0.
- The MININEC method: J. C. Logan and J. W. Rockway, Naval Ocean Systems Center.
- The EZNEC file layout follows the notes collected by the open-source `ezparse` project (S. Falco and H. McGavran); no code from it is used.

## License

Copyright (C) 2026 tanganyika

This program is free software: you can redistribute it and/or modify it under the terms of the
GNU General Public License as published by the Free Software Foundation, either version 3 of the
License, or (at your option) any later version. See [LICENSE](LICENSE).

This program is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without
even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.

The bundled `nec2c` source keeps its own terms (public domain, per its README), and the Galerkin
engine in `galerkin/` is MIT OR Apache-2.0; both may be distributed as part of this GPL program.
