# Importing geometry

Open a project and select **Import part** or press **Alt+5**. Check the project, branch and destination plate at the bottom of the window. Layerwork stores imports with the project automatically.

## Try an example offline

In [Examples](evidence/import-gallery.png), double-click **Spice jar clip**. With **Direct import** the [orange clip](evidence/imported-clip.png) appears on the selected plate. Use **Undo** to remove it or **Save checkpoint** to keep the new version. Select **Preview first** if you want to check a model before adding it. These six models are included with the app.

## Bring in a model

Choose **Local file** and drop in one original STL, 3MF, STEP or STP file. For a download, select [MakerWorld or Thingiverse](discovery.md) and record its source and license. Choose **Review import**. Review the part count, dimensions and conversion warnings before applying the draft. Layerwork converts geometry to a mesh and keeps the original source so you can return to the assembly, CAD features or painting in its original editor.

| Format | What to check |
| --- | --- |
| STL | Set millimeters per file unit explicitly. Use 1 for millimeters or 25.4 for inches. ASCII and binary STL are supported. |
| 3MF | Check the transformed position of every instance. Layerwork reads micron, millimeter, centimeter, inch, foot and meter units and supports nested components, reflections and Bambu Studio’s packaged object files. Choose materials again after conversion. Inspect modifiers, negative volumes and non-printable objects that become ordinary parts. Move parts from a combined multi-plate assembly to their intended plates. Studio hooks and toolpaths are ignored. |
| STEP or STP | Each placed solid becomes a separate mesh in millimeters. CAD history, annotations and surface-only geometry are omitted. Check curved features and joint dimensions after tessellation. |

The source file limit is 32 MiB. A converted assembly can contain up to 512 parts and 250,000 triangles. For larger files, export a smaller subassembly or simplify the source mesh.

## STEP adapter on Ubuntu 24.04

**Layerwork uses Open CASCADE Technology** for STEP import. The separate `layerwork-step` executable dynamically links Ubuntu’s OCCT 7.6 libraries. The Ubuntu package records LGPL 2.1 with the Open CASCADE exception in `/usr/share/doc/libocct-data-exchange-7.6t64/copyright`. [OCCT source and license](https://github.com/Open-Cascade-SAS/OCCT/tree/V7_6_3)

For a debug build from the repository root, install the compiler and OCCT headers, compile the helper beside the application, and run the importer checks.

```sh
sudo apt install g++ libocct-data-exchange-dev
./crates/import/step/build.sh "${CARGO_TARGET_DIR:-target}/debug"
cargo test --locked -p layerwork-import -- --include-ignored
```

The helper takes a STEP stream on standard input. It uses OCCT’s STEP reader, transfers every root in millimeters, visits the located solids, validates each shape and meshes with 0.05 mm linear and 0.35 radian angular deflection settings. The adapter runs with a 35-second wall clock limit, 30 CPU seconds, a 1.5 GiB address-space limit and a 20 MiB output limit. Canceling stops the converter and discards its result. The Rust reader accepts only the versioned geometry stream and rechecks the converted mesh. [STEPControl Reader](https://occt3d.com/dev/doc/refman/html/class_s_t_e_p_control___reader.html)

## Verification

- The sample assembly in the source tree at `crates/import/tests/fixtures/blocks.step` was created with OCCT 7.6.3. It contains two instances of a 1 × 0.5 × 0.25 inch block. The import test observed 25.4 × 12.7 × 6.35 mm solids, one translated by 50.8 × 25.4 × 0 mm. Each has 8 shared vertices and 12 faces.
- The Rust tests build 3MF fixtures with mixed units, transforms and multiple referenced objects. They check mirrored winding and warnings for lost painting and modifiers. Archive traversal, symlinks, duplicates, external model paths, DTDs, broken references and recursive components are rejected. ZIP64, escaped part paths, more than 1,024 archive entries, expanded sizes over 64 MiB, or more than 24 component levels are unsupported. [3MF Core Specification](https://github.com/3MFConsortium/spec_core)
- On Ubuntu 24.04.5, importing the [five-pin assembly re-exported by Studio 02.09.02.65](studio.md#spice-rack-walkthrough) recovered all five names and all 756 faces per pin. The combined bounds ran from (11, 21, 0) to (125, 39, 16) mm. To repeat, save a fresh copy from Studio, import it into a blank Layerwork project, and compare the part names, count and overall 114 × 18 × 16 mm dimensions.
