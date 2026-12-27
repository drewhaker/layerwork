# Model a part and arrange a plate

All distances use millimeters. The fit report measures the geometry in printer coordinates after rotation and placement. A preview lets you inspect a change before applying it to your draft. Switching printer changes the envelope used for validation.

## Place and scale a part

The grid stops at the edge of your printer’s plate. The fit check includes the brim and reserved areas. Select a part on the plate or in its thumbnail strip, then open **Part**.

Layerwork [frames visible parts together](evidence/kiln-project.png) when you open a populated plate. Focus the view and press **F** to inspect one part, **Shift+F** to fit all visible parts or **Home** to return to the entire build plate. The rulers show millimeters. Switching views leaves the geometry in place.

- Choose **Move** to drag it in the top view. You can also type an X and Y offset, or use **Center on plate**. Zoom with the wheel or pinch. Pan with the middle button or two fingers. Choose **Apply move** or **Cancel**.
- Choose **Duplicate** and position the copy with the same controls. **Place copy** leaves the original in place. A fit problem opens a review before you save.
- **Delete** shows what would be removed. Choose **Apply preview** to remove the part, or **Discard** to keep it. Other copies retain their source and material assignments.
- Use **Scale** for a uniform percentage. At 150%, a 24 × 16 × 12 mm part becomes 36 × 24 × 18 mm. The center on the plate and bottom height stay fixed. Color band boundaries move proportionally. **Dimensions** shows the resulting print measurements. Fold it to hide the individual fields without losing your input.

Choose **Preview edit** for scale and dimension changes. Check the result, then apply or discard. **Undo** and **Redo** cover changes to the draft until you save a checkpoint. A scale of 100% restores the multiplier on the current shape. It preserves separate changes to the shape’s dimensions.

## Color a part

**Set up your shelf.** Choose [**Filaments → Add new**](evidence/kiln-method.png), then **Enter manually → Enter details**. To use a packaging photo, choose **Scan a label → Add photos**. Review the [color suggestion](media.md) and all printed values before saving. The [filament shelf](evidence/kiln-shelf.png) shows the latest available revisions. Select a spool to see its settings and linked profiles. Use the **…** menu for profile revisions and processes.

**Organize your spools.** In **Filaments → Inventory**, search for a name, color or label. Add a recognizable label and choose **Save label**. The newest active revision of that filament supplies its color. An older revision still opens with the settings saved at its checkpoint. Choose **Archive spool** to hide a spool from new choices. To bring it back, enable **Show archived spools** and choose **Restore spool**.

**Record the printer separately.** Expand **Filament trays** and choose [your printer](printers.md). Select one available spool or **Empty** for each tray, then **Confirm trays**. A revision can occupy one tray. To remove this printer’s record choose **Empty all trays → Clear saved plan**. Other printers keep their plans. The app never queries the device. [See the tray editor](evidence/inventory-trays.png)

**Preview a single color.** In **Models**, select a part and open its **Material** or **Body** menu. Choose one of the available filaments. For a striped part, select **Edit color bands → 1**, choose the filament and preview the result. Applying one color replaces the part’s existing bands or inlay. Save a checkpoint first if you want to keep both versions.

**Make a multicolor object.** Open **Part → Parts on plate → …** and choose **Split into colors** or [Edit color bands](evidence/cup-bands.png). Select two to four bands and a printer axis. Choose different spools for neighboring bands. You can use the first color again after another band.

| Direction | How to set the boundaries |
| --- | --- |
| Z | Enter heights above the base. For an 88 mm cup with a 22 mm rim, end the first band at 66 mm. |
| X or Y | Measure from the part’s lowest coordinate on that axis. A 40 mm cut divides the 80 mm cup in half. |
| Equal | Space all boundaries evenly along the selected axis. |

Choose **Preview colors** and rotate the model to inspect both sides. **Apply preview** updates the draft. **Discard** leaves it alone. [Compare a two-color preview](evidence/cup-two-colors.png) · [Ask for a color change in ChatGPT](chatgpt.md#ask-for-a-color-change)

The colored pieces stay together as one editable object. Moving or copying the object keeps its bands. Rotating it changes how the printer axes cross it, so check the cut positions again. For an independent solid split, cut or union, first return the affected part to one color. Color bands require a closed solid. If a boundary coincides with a flat ledge or creates a very thin piece, move the cut or choose a different axis.

One part can have up to four bands. An export can contain up to 32 distinct filament revisions across the selected plates. Check both bed temperatures and wall speed against all chosen filaments. In **Open in Studio**, the Studio numbers identify project filaments. The tray numbers describe the trays you intend to use. You can choose **Assign in Studio** to leave a tray open. Check material compatibility, bed temperatures, tray mapping, purging and prime tower settings in Studio. [Two-plate review](evidence/review-plates.png)

## Number a pin or add a ring

Start with two compatible spools and a blank plate. In **Create a part**, change **Block** to **Pin**. Keep the default dimensions, choose **Preview new part → Apply preview** and save a checkpoint.

1. Select a pin in **Models**. Under **Filaments**, select a body spool and choose [Linked profiles](evidence/kiln-linked.png) → **Link filaments**.
2. Choose different available filaments for **Body** and **Inlay**. Check both nozzle temperatures in the [pair editor](evidence/kiln-pair.png). Choose a bed temperature in the shared range and a wall speed within both limits. Enable **Separate first layer** for a different starting temperature. Layerwork shows both controls automatically when the saved values or printed ranges differ. If you change the process, save its revision. Enter the reason for the combination, confirm your review and choose **Save linked profile**.
3. Choose **Apply to selected** or **Apply to all pins**. Review the plate before applying the preview and saving a checkpoint. Check the assignments and process in Studio. Try a small print to check adhesion before printing a full batch.

On a linked pin, open **Part → Inlay** and choose a digit from **1** to **5**, **Shoulder ring** or **Remove inlay**. Inspect the preview and apply or discard it. When two to five linked pins need renumbering, **Number pins 1–N** assigns them in plate order. The digits sit flush in 0.6 mm recesses. Each number is a separate mesh in the exported object.

## Shape dimensions and sketches

Open **Parts on plate → … → Part tools** for dimensions, placement and solid operations. On an empty plate, choose **Create a part**.

- A box starts at its lower XYZ corner. A cylinder or sphere starts at the center of its footprint, with the bottom at Z zero.
- To make a bracket, extrude the points `(0,0) (30,0) (30,5) (5,5) (5,20) (0,20)` by 4 mm. The profile closes automatically. Either winding works. Keep the perimeter simple, with 3–1,024 distinct corners. Remove straight intermediate points, repeated end points and crossings. Use a cutting solid to make holes.
- Position a cutting tool so it extends through the intended wall. A cut consumes the tool and keeps the target part's ID and material. A union needs a shared material. Both saved recipes retain the input shapes and relative tool position.
- Alignment uses the minimum, center or maximum of the selected printer-space dimensions. Turning about an axis uses the center of the current bounds and brings the part down to the bed. Translation and rotation preserve scale.

## Fit a large part

For a placement test, create a 220 × 110 × 32 mm block on the A1 and save a checkpoint. Create a branch, split 110 mm from its lower X bound, then pack the two halves on the A1 mini. Each half measures 110 × 110 × 32 mm. You should see two plates. Inspect the mating faces and plan how to join them before printing.

Packing tries the largest XY bounding rectangles first and preserves each part’s orientation. It adds the brim around each footprint, keeps neighboring parts apart by the required spacing and avoids reserved rectangles. It seats each part at Z zero. Clearance checks use convex footprints, which may flag close nesting inside concave parts. Review support and purge placement in Studio.

## Geometry implementation and tests

The mesh editor uses single-outline extrusion and a double-precision triangle kernel. Original import bytes remain project assets. A Boolean stores both operand recipes. A section stores the source, axis, offset and orientation when the cut was made. This preserves a repeatable recipe for imported and generated shapes alike. [Earcutr triangulation](https://docs.rs/earcutr/0.5.0/earcutr/) · [Mesh Boolean kernel](https://github.com/tom-ainc/boolmesh)

Use closed, outward-facing surfaces for cuts, unions and splits. A split intersects the input with two half-boxes so holes in the cutting plane are capped with the correct contours.

## When two pieces will not join

A join requires shared solid volume. Two flat faces that only touch, or a pin inside an empty hole, can have zero overlap. A higher memory setting cannot change the fit.

If an assistant proposal fails while joining two parts, check the step number and the direction in bed coordinates. For example, **−Z (gap 4.000 mm)** means the joining piece must move down 4 mm just to reach the other part’s bounding box. Ask for a little more travel into solid material if that matches your design. Check the preview for the fit you intended. If the bounds already overlap, check for holes or a piece left offset after a split. Layerwork leaves the original design alone.

## Geometry memory

A triangle is one flat face of a model’s surface. Rounded parts often have thousands of small faces. Joining two surfaces takes extra memory for edges, intersections and new faces. Choose **Settings → Advanced → Geometry memory** to adjust the working estimate for new solid edits. Each step counts both inputs, including any copies already joined to a part.

- **Automatic** uses one sixteenth of this computer’s physical RAM, between 64 MiB and 4 GiB on supported desktops. For example, a 16 GiB computer starts at 1 GiB.
- **Custom** lets you drag the gauge, use the arrow keys or edit the percentage. Its right endpoint is all physical RAM reported by the operating system, excluding swap. The value saved is a percentage, so it follows the machine. Amber starts at half of RAM and red at three quarters. Leave room for the operating system, your slicer and other apps.
- Choose **Save changes** to use the new allowance on the next edit. **Cancel** restores the saved value. If the system cannot report physical RAM, Layerwork shows that the gauge is unavailable and uses a 512 MiB estimate.

The estimate sets triangle limits for joins, cuts, splits and patterns, including assistant proposals. It neither reserves RAM nor enforces a total process memory cap. Actual usage varies with the geometry. The command line uses the 512 MiB reference limits.

| Estimated memory per step | Combined input triangles | Result triangles |
| --- | ---: | ---: |
| 256 MiB | 62,500 | 125,000 |
| 512 MiB | 125,000 | 250,000 |
| 1 GiB | 250,000 | 500,000 |
| 2 GiB | 500,000 | 1,000,000 |
| 4 GiB and above | 1,000,000 | 1,000,000 |

Saved parts retain their detail after you lower the setting. If a new operation exceeds the 512 MiB reference limits, Layerwork stores its exact finished mesh so another computer can reopen it. The original tool dimensions and split offsets are no longer editable on that mesh. Save a checkpoint first to preserve the recipe.

**Other limits still apply.** Layerwork checks at most 64 million candidate triangle pairs and ten nested features. For a repeated join, the pair count skips base faces entirely outside the next tool’s local XY bounds. The full meshes still participate in the operation. If too many candidate pairs remain, separate the copies or simplify the inputs. Color regions have a separate 250,000-triangle limit. One color, previews and exports still respect the [project limit of one million triangles across all plates](import.md).

Run `cargo test -p layerwork-domain --locked` from the source tree. The suite checks closed edges and volumes for a bored part split across a hole, an imported rack packed onto two mini plates, coordinate transforms, pin variants, error handling and stale previews.
