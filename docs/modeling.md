# Model a part and arrange a plate

All distances use millimeters. The fit report measures the geometry in printer coordinates after rotation and placement. A preview lets you inspect a change before applying it to your draft. Switching printer changes the envelope used for validation.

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
