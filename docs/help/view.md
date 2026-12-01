# View

The View tab shows the antenna in 3D. Wire numbers, segment marks, sources (red dots) and loads
(green squares) are drawn on it. After a calculation, **Colour by current** colours each wire by its
current, from blue (low) to red (high).

## Moving around

- **Drag** to rotate, and **right-drag** or the scroll bars to move the view.
- The **wheel** zooms in or out at the mouse.
- **Click a wire** to zoom in there, and **right-click** an empty spot to zoom out.
- **Double-click**, or **Whole antenna**, shows all of it again.
- **Top**, **Front** and **Side** show the antenna from above, the front and the side.
  **Zoom out** steps back out.

The scale bar in the corner shows a length on the screen. Over ground, the grid shows the
ground's surface, tilted over sloping ground. Terrain profiles are drawn as brown lines from
the origin along their bearings. With a second ground, its boundary is drawn in blue.

## Editing a wire

Right-click a wire to open the wire editor. Changes there apply immediately; press **Calculate** for
new results.

- **Length (m)**: type a new length, and choose which point to **keep**: the start, the centre or the end.
- The two ends, **Radius**, **Segments** (or **auto**), **Insulation** and **εr**.
- **Move the ends of wires joined to this one**: wires connected at an end that moves follow it,
  so junctions stay connected.
- **Delete wire**.

## Adding sources

**● Add source** turns on source mode. Hover a wire and a red marker shows where the source would
go, with its position (w1b, w1c, w1p31.5…). Near a wire's ends or centre the marker snaps to them.
Click to put the source there. Drag an existing source to slide it along its wire (the ends and
centre snap here too); click it to remove it. Press **Esc** or the
button again when done. New sources are 1 V voltage sources; change them on the Geometry tab.
**Undo** takes back each change.

## Ground plane

**Ground plane** (on the Geometry and View tabs) adds a fan of radials under a source. With no
source yet, the View switches to source mode (see **Adding sources** above): click a
wire where the feed goes and the dialog opens for that source. The Geometry tab asks you to add a
source first. The dialog asks for:

- **Source**: which source the radials go under. Feed at a wire end (a vertical's base): a source in
  the middle of a wire can't be joined to the radials.
- **Number** and **Length (m)**: how many radials and how long each one is along the wire.
- **Angle (°)**: the arc they fill. 360 spaces them evenly all the way round; less (90, say) puts the
  first and last on the arc's edges and leaves the rest of the circle empty. **Starting at (°)** is
  the first radial's direction, in degrees from +X toward +Y.
- **Height (m)**: the height above ground (with **add height**) where the radials meet. Leave it
  empty for the source's height. 0 lays them on the ground and a negative height buries them; a wire
  then joins them to the source.
- **Sloping to (m)**: the height of the radials' far ends, for drooping radials. Leave it empty for
  level radials.

**Add radials** adds them as new wires with the source wire's radius and automatic segments.
On the View tab, **Undo** takes them off again.

## Drawing wires

**Draw wires** turns on drawing mode. Choose between two modes:

- **New wire**: drag to draw a wire. If the drag starts on a wire end, the new wire joins it there.
  When you let go, the wire editor opens so you can type the exact length.
- **Adjust**:
  - Drag a wire end to change the wire's length along its own direction, or hold **Shift**
    to move the end anywhere. Wire ends joined there follow.
  - Drag the middle of a wire to move the whole wire.

Wires are drawn in a plane:

- **in plane**: choose **facing you**, the plane square to your line of sight, or a fixed
  **XY**, **XZ** or **YZ** plane. The plane goes through the point where the drag starts, or
  through the origin.
- **grid**: wire ends snap to a grid of the size you choose. They also snap to other wire ends.

While you drag, a readout shows the length and coordinates. **Ctrl+drag** still rotates the
view. **Undo** (Ctrl+Z) reverses drawing changes one at a time.
