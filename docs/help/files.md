# Files and preferences

## Files

**File → Open** reads these file types:

- **MMANA** `.maa` files.
- **NEC** `.nec` decks, including 4nec2 symbols (`SY`), helices, arcs, `GM`/`GR`/`GX` moves and
  copies, `TL` lines and `SM`/`SC` plates.
- **EZNEC** `.ez` files.

[Coming from MMANA-GAL, EZNEC or 4nec2](coming-from.md) lists what to check after opening
another program's file.

**Save** writes the antenna back to its file in the same format. **Save as…** chooses the format
from the file name's ending (`.maa`, `.nec` or `.ez`); without one, it saves `.maa`. **Save as EZNEC** and **Save as NEC** export directly.

`.nec` files keep everything. Settings NEC has no card for, such as the SWR reference and
automatic segmentation, are kept in `CM` comment lines that other NEC programs skip. The
added height is folded into the wires' heights. `.maa` files can't hold transmission lines, transformers, plates or
current sources, and EZNEC files as saved here can't hold lines, plates, the second ground, a sloping ground or terrain. If
you save an antenna that has any of these to a file that can't hold them, a note says what was
left out.

Saved EZNEC files use EZNEC's High Accuracy ground for the NEC engines and whenever wires go
into the ground (EZNEC's MININEC-type ground can't take them), and MININEC-type ground otherwise.

EZNEC files are read with their transmission lines (including stubs), L networks, transformers
and current sources. L networks become transmission lines with lumped parts, which keep the
impedance they have at the file's frequency. A transformer becomes an ideal transformer with the
ratio of its two port impedances. Stubs end on a small wire of
their own, away from the antenna. Lines given in electrical degrees get the physical length for
the file's frequency. EZNEC puts sources, loads and line ends on segments, and this program puts
them where segments join. So each one goes to the centre of its EZNEC segment, and those wires
get twice as many segments, so there's a join there. Virtual segments aren't supported:
anything connected to one is skipped, with a note.

**File → Examples** loads one of seven ready-made antennas: a dipole, an inverted V, a Yagi, a
vertical, a ground plane, a quad and an end-fed half wave with a 49:1 unun and coax choke.

## Preferences

**File → Preferences** sets:

- **Advanced mode**, off at first. Off, wireant always uses the Galerkin engine (see
  [Engines](engines.md)) on every processor thread, which suits nearly every antenna. Turn it on
  to compare with other programs or to use your own NEC. Turning it off goes back to Galerkin on
  all threads. The choice is remembered. If you chose another start-up engine or set up an
  external NEC program in an earlier version, it starts on. Advanced mode shows:
  - the **Engine** choice on the Calculate and Sweep tabs, and the start-up engine below;
  - **Threads** sliders on the Calculate, Sweep and Optimizer tabs, and the thread count in the
    status bar;
  - the **External NEC program** settings below, and **Tools → Engine comparison report** once
    an external NEC program is set up.
- What to **start with**: a blank antenna, or the antenna you last opened or saved.
  A file named on the command line is opened instead either way.
- **Calculate antenna files when opened**: each time an antenna file is opened, at start-up
  or with **File → Open**, go to the Calculate tab and calculate it. Examples and
  **File → New** aren't calculated.
- The **engine** used when the program starts (advanced mode).
- The **External NEC program** (advanced mode). See [Engines](engines.md).

The folder you last opened or saved in is remembered as well. Settings are kept in:

- `~/.config/wireant` on Linux.
- `%APPDATA%\wireant` on Windows.
- `~/Library/Application Support/wireant` on macOS.

## Command line

```
wireant [antenna.maa|.nec|.ez]
```

opens an antenna. `--tab <name>` starts on a tab, for example `--tab sweep`.

## Using it from an AI assistant

`wireant --mcp` runs the program as an MCP server instead of opening a window, so an AI assistant
such as Claude can build, calculate, sweep and optimize antennas with it, and write the same PDF
report as **Tools → Antenna report**. For Claude Code:

```
claude mcp add wireant -- /path/to/wireant --mcp
```

The [README on GitHub](https://github.com/tanganyika/wireant#use-from-an-ai-assistant-mcp)
lists what the assistant can do.

## New versions

**Help → About** shows the version you have and where new versions can be downloaded.
