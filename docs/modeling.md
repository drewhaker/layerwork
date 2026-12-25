# Model a part and arrange a plate

All distances use millimeters. The fit report measures the geometry in printer coordinates after rotation and placement. A preview lets you inspect a change before applying it to your draft. Switching printer changes the envelope used for validation.

## Color a part

**Start with your spools.** In **Filaments → Inventory**, search for a name, color or label. Mark each spool you have **In stock**, add a recognizable label and choose **Save stock**. The newest active revision of that filament supplies its color. An older revision still opens with the settings saved at its checkpoint. A spool you archive or mark out of stock disappears from new choices.

**Record the printer separately.** Expand **AMS Lite trays** and choose **A1** or **A1 mini**. Select one available spool or **Empty** for each tray, then **Confirm trays**. A revision can occupy one tray. To remove this printer’s record choose **Empty all trays → Clear saved plan**. The other printer keeps its plan. The app never queries the device. [See the tray editor](evidence/inventory-trays.png)

**Preview a single color.** In **Models**, select a part and pick a swatch below the plate. The strip shows up to eight compatible choices. To see the full list, open the band editor and select **1**. Applying one color replaces the part’s existing bands or inlay. Save a checkpoint first if you want to keep both versions.

**Make a multicolor object.** In **Part details**, choose **Split into colors** or **Edit color bands**. Select two to four bands and a printer axis. Choose different spools for neighboring bands. You can use the first color again after another band.

| Direction | How to set the boundaries |
| --- | --- |
| Z | Enter heights above the base. For an 88 mm cup with a 22 mm rim, end the first band at 66 mm. |
| X or Y | Measure from the part’s lowest coordinate on that axis. A 40 mm cut divides the 80 mm cup in half. |
| Equal | Space all boundaries evenly along the selected axis. |

Choose **Preview colors** and rotate the model to inspect both sides. **Apply preview** updates the draft. **Discard preview** leaves it alone. [Compare a two-color preview](evidence/color-preview.png) · [Ask for a color change in ChatGPT](chatgpt.md#ask-for-a-color-change)

The colored pieces stay together as one editable object. Moving or copying the object keeps its bands. Rotating it changes how the printer axes cross it, so check the cut positions again. For an independent solid split, cut or union, first return the affected part to one color. Color bands require a closed solid. If a boundary coincides with a flat ledge or creates a very thin piece, move the cut or choose a different axis.

An export can contain up to four distinct filament revisions across its selected plates. Check both bed temperatures and wall speed against all chosen filaments. In **Open in Studio**, the Studio numbers identify project filaments. The AMS Lite numbers describe the trays you intend to use. Confirm this mapping and review purging and prime tower settings in Studio. [Two-plate review](evidence/color-handoff.png)

## Shape dimensions and sketches

- A box starts at its lower XYZ corner. A cylinder or sphere starts at the center of its footprint, with the bottom at Z zero.
- To make a bracket, extrude the points `(0,0) (30,0) (30,5) (5,5) (5,20) (0,20)` by 4 mm. The profile closes automatically. Either winding works. Keep the perimeter simple, with 3–1,024 distinct corners. Remove straight intermediate points, repeated end points and crossings. Use a cutting solid to make holes.
- Position a cutting tool so it extends through the intended wall. A cut consumes the tool and keeps the target part's ID and material. A union needs a shared material. Both saved recipes retain the input shapes and relative tool position.
- Alignment uses the minimum, center or maximum of the selected printer-space dimensions. Turning about an axis uses the center of the current bounds and brings the part down to the bed. Translation and rotation preserve scale.

## Fit a large part

The sample STL measures 220 × 110 × 32 mm. For a placement test, create a branch from the rack checkpoint, split 110 mm from its lower X bound, then pack the two halves on the A1 mini. Each half measures 110 × 110 × 32 mm. You should see two plates. Inspect the mating faces and plan how to join them before printing.

Packing tries the largest XY bounding rectangles first and preserves each part’s orientation. It adds the brim around each footprint, keeps neighboring parts apart by the required spacing and avoids reserved rectangles. It seats each part at Z zero. Clearance checks use convex footprints, which may flag close nesting inside concave parts. Review support and purge placement in Studio.

## Geometry implementation and tests

The mesh editor uses single-outline extrusion and a double-precision triangle kernel. Original import bytes remain project assets. A Boolean stores both operand recipes. A section stores the source, axis, offset and orientation when the cut was made. This preserves a repeatable recipe for imported and generated shapes alike. [Earcutr triangulation](https://docs.rs/earcutr/0.5.0/earcutr/) · [Mesh Boolean kernel](https://github.com/tom-ainc/boolmesh)

Use closed, outward-facing surfaces for cuts, unions and splits. A split intersects the input with two half-boxes so holes in the cutting plane are capped with the correct contours. For computational bounds the editor limits each operation to 125,000 combined input triangles, 64 million possible triangle pairs, and ten nested features. Simplify dense imported surfaces before combining them. Rendering and export allow up to 250,000 triangles per part and one million per plate.

Run `cargo test -p layerwork-domain --locked` from the source tree. The suite checks closed edges and volumes for a bored part split across a hole, an imported rack packed onto two mini plates, coordinate transforms, pin variants, error handling and stale previews.
