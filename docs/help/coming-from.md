# Coming from MMANA-GAL, EZNEC or 4nec2

wireant opens MMANA-GAL `.maa` files, EZNEC `.ez` files and NEC `.nec` decks from 4nec2 and
other NEC programs (see [Files and preferences](files.md)). Most antennas come in as they were,
but each program keeps some settings outside the antenna file or models some things differently.
This page lists what to check after opening an old file.

wireant's default engine, Galerkin, works out the currents and impedance over the real ground
(Sommerfeld ground, as NEC-2 and EZNEC's High Accuracy ground do). To reproduce another program's
numbers exactly, turn on **Advanced mode** in **File → Preferences** and pick the matching engine:
**MININEC** for MMANA-GAL and EZNEC's MININEC engine, **NEC-2** for 4nec2 and EZNEC's NEC-2
engines (see [Engines](engines.md)).

## MMANA-GAL

- **Frequency**: a `.maa` file holds the frequency from MMANA's **Geometry** tab, not the one on
  the **Calculate** tab. If you calculated at a different frequency without changing the Geometry
  tab, the file has the old one (14.15 MHz in many files). Check **Frequency** after opening.
- **Ground constants and radials aren't in the file.** MMANA's **Real ground setup** dialog (the
  soil's permittivity and conductivity, the ground zones, and **Additional wire radials**) is
  saved in MMANA's own settings file, `MMANAGALBasic35.ini`, under `[Env]`, not in the `.maa`. It
  applies to every file MMANA opens, and it doesn't travel with the antenna. The `.maa` only says
  free space, perfect ground or real ground, and the added height. wireant uses εr 13 and
  σ 5 mS/m for real ground, MMANA's defaults; if you changed them in MMANA, set them again on
  the Geometry or Calculate tab. wireant saves its own values in the `.maa` (in a section MMANA
  skips) when they differ from these.
- **Radials are wires.** MMANA's **Additional wire radials** (a number and a wire radius) aren't
  wires in the model: MMANA uses them only for its ground calculation. wireant has no setting
  like that. Draw the radials as wires, most easily with **Ground plane** on the Geometry or View
  tab (see [Geometry](geometry.md)). They then lie on the ground, are buried or are raised, as
  you choose, and the ground loss under them is calculated (see [Ground](ground.md)).
- **Real ground changes the impedance in wireant.** MMANA (a MININEC program) works out the
  currents and feed impedance over perfect ground; its real ground only changes the pattern. In
  wireant the real ground changes the currents too. Expect different impedances for low antennas,
  and lower gain and higher feed resistance for verticals with a radial system, because the
  ground loss is included.
- **A vertical standing on real ground with no radials** (a wire that stops at height 0) is
  handled as MMANA does: the impedance and currents come from perfect ground, as if there were a
  good radial system, and only the pattern includes the real ground. A note says so. Add radials
  or a ground rod to model the ground system and its loss.
- Wires, sources, loads, segmentation, the material, the SWR reference (**R**) and the F/B
  angles (**AzEl**) come in as MMANA had them.

## EZNEC

- **Only the first ground medium** is used, and EZNEC's **radial ground screen** isn't modelled.
  A note says so when the file has them. Draw radials as wires instead (see MMANA-GAL above), or
  use a second ground (see [Ground](ground.md)) for sea or marsh beyond the antenna, which
  changes the pattern only, as an EZNEC second medium does.
- **MININEC-type or High Accuracy ground** doesn't matter: the Galerkin engine always does the
  full real-ground calculation, like High Accuracy. A wire that stops at the ground with nothing
  below it gets the perfect-ground connection that EZNEC's MININEC-type ground gives it (see
  MMANA-GAL above).
- **Buried wires** (EZNEC Pro with NEC-4 or NEC-5) are modelled by the Galerkin engine directly,
  with no NEC licence needed. If you have NEC-4 or NEC-5, wireant can run it as EZNEC Pro does
  (see [Engines](engines.md)).
- **Sources, loads and line ends move to segment joins.** EZNEC puts them on segments; wireant
  puts them where segments join. Each goes to the centre of its EZNEC segment, and that wire gets
  twice as many segments so there is a join there.
- **Virtual segments** aren't supported: anything connected to one is skipped, with a note.
- **L networks** become transmission lines with lumped parts, fixed at their impedance at the
  file's frequency. **Laplace loads** are read as 0 Ω. Lines given in electrical degrees get the
  physical length at the file's frequency.
- **Wire materials**: wireant has one material for all wires, so the first wire's is used.
- Transmission lines, stubs, transformers and current sources come in as EZNEC had them.

## 4nec2 and other NEC programs

- **Symbols** (`SY`) and formulas are worked out when the file is read. The wires keep the
  numbers, not the formulas; edit the numbers in wireant, or use the
  [Optimizer](optimizer.md) in place of 4nec2's symbol optimizer.
- **One frequency**: the first frequency on the `FR` card is used. Set a sweep on the
  [Sweep](sweep.md) tab instead of an `FR` card with several steps.
- **Pattern cards** (`RP`) and other output requests are ignored: wireant works out the patterns
  it shows by itself.
- **Ground**: `GE`/`GN` give free space, perfect ground or real ground with the file's εr and
  σ. NEC-2's quick reflection-coefficient ground (`GN 0`) becomes the full real-ground
  calculation. A **radial ground screen** on the `GN` card isn't modelled, and a note says so:
  draw the radials as wires instead. A `GD` second medium becomes a straight cliff along +X.
- **Sources**: only voltage sources (`EX 0`) are read. Plane-wave and other excitations are
  skipped, with a note.
- **Loads**: series and parallel RLC (`LD 0`, `LD 1`), R + jX (`LD 4`) and wire conductivity
  (`LD 5`, applied to all wires) are read. Distributed loads (`LD 2`, `LD 3`) are skipped, except
  the insulation wireant writes itself. A load over a range of segments becomes one load in the
  middle of the range.
- **Transmission lines** (`TL`) are read, and `NT` networks become lines or fixed impedances at
  the file's frequency. NEC-2's lines are lossless; on the Galerkin engine you can give them loss.
- **Plates**: `SM` and rectangular `SP` patches become plates (Galerkin engine).
- Other cards wireant can't use are listed in a note when the file opens.
- Results agree closely with 4nec2's in free space and over perfect ground. Over real ground,
  wireant's Galerkin engine and NEC-2 agree for antennas well above the ground. For wires close to
  the ground, or touching it, they can differ. Galerkin also models wires in the ground, which
  NEC-2 can't. To compare with 4nec2 directly, use the NEC-2 engine (advanced mode).
