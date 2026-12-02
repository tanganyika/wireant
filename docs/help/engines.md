# Engines

The engine is the method used to calculate the antenna. Choose it under **Calculate → Engine**,
or set the start-up engine in **File → Preferences**. The engine choices appear in advanced mode
(**File → Preferences → Advanced mode**); otherwise wireant uses Galerkin. All engines give the same results for a
simple antenna in free space. They differ over real ground and in what they can model.

- **Galerkin** (the default): the built-in solver. It handles real ground fully, wires in the ground,
  transmission lines with loss, and plates. It runs on all processor cores. It is named after its
  method: the currents are tested the Galerkin way, with the same triangle shapes they are built
  from. Up to version 0.12.3 it was called wiremom.
- **MININEC**: the method MMANA uses. Real ground only affects the pattern. The currents and
  impedance are worked out over perfect ground. Use it to compare with MMANA.
- **NEC-2**: the standard NEC-2 program, built in. It is the reference to compare with EZNEC,
  4nec2 and other NEC tools. It can't model plates or wires in the ground, and it treats
  transmission lines as lossless.
- **External NEC** (experimental): your own copy of NEC-4, NEC-5 or another NEC program. With
  NEC-4 or later it also takes wires in the ground (see Ground).

## Which to use

- **Free space or perfect ground**: any of them. They agree closely.
- **Low antennas over real ground**: Galerkin or NEC-2. MININEC's impedance can be noticeably off.
- **Ground-mounted verticals, buried radials, ground rods**: Galerkin, or External NEC with NEC-4
  or later.
- **Sloping ground** (a hillside) and **terrain** (hills and ridges around): Galerkin only.
- **Feed lines and stubs with loss**: Galerkin.
- **Plates**: Galerkin.

## External NEC

NEC-4 and NEC-5 are licensed and can't be included, but if you have a copy the program can run
it, as EZNEC Pro does. Under **File → Preferences → External NEC program**:

- **Program**: the NEC executable.
- **Arguments**: how it takes its file names. `{in}` and `{out}` become the input and output files,
  for example `{in} {out}` or `-i{in} -o{out}`.
- If the program asks for the file names instead, leave **Arguments** empty and tick **Type the
  file names when the program asks for them**.
- **Runs at once**: how many copies sweeps and the optimizer may run together. 0 means one per
  processor thread. Set 1 if the licence allows only one.

**Save and test** calculates a half-wave dipole with it. Then choose **External NEC** as the engine.

Each calculation writes a NEC card deck and runs the program on it, then reads its report. The
program tells NEC-5 from NEC-4 by its banner on a first test run. For NEC-5 the sources, loads and
line ends go on segment ends (nodes), as NEC-5 reads them; for NEC-4 on segment centres. A model with
wires below the ground gets the card that tells NEC they are buried (GE -1), as EZNEC writes it.

Where wires join at or below the ground surface, the program checks that NEC's currents add up
there (what flows in flows out) and warns if they don't: NEC may not have joined the wires, and
then its results can't be trusted.

This has been checked with real NEC-5 on a vertical with 32 buried radials, run both from this
program and from EZNEC; it agrees with the Galerkin engine to within 0.1 percentage point of
efficiency and 3 Ω of reactance. The last run's files are kept so that a
failed run can be looked into; Preferences shows where.
