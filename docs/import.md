# Importing geometry

Open a project and select **Import part** or press **Alt+5**. Check the project, branch and destination plate at the bottom of the window. Layerwork stores imports with the project automatically.

## Bring in a model

1. Choose **Local file** to work offline. Drop up to six STL, 3MF, STEP or STP files onto the plate, or select them together in the file chooser. On Ubuntu, hold Ctrl to pick more than one. To bring in a model from the web, use [MakerWorld or Thingiverse](discovery.md).
2. Pick the destination plate. In the [model gallery](evidence/kiln-import.png), double-click a card or select a model and choose **Review import**. Check the part count, dimensions and conversion warnings.
3. Choose **Apply preview** to add the parts. Use **Undo** to remove them or **Save checkpoint** to keep the new version.

You can compare up to six files side by side and import one at a time. Thumbnails use the project’s starting material. Files over 4 MiB or 60,000 triangles can show a file icon instead. Choose **Review import** to load the selected file with the full import limits. Use **Direct import → Choose files** to change the selection.

Layerwork converts geometry to a mesh and keeps the original file with the project. You can return to the assembly, CAD features or painting in its original editor. Select a part and look under **Source** to see available credits and its original file name.

| Format | What to check |
| --- | --- |
| STL | Layerwork assumes millimeters. For a model drawn in inches, open **Direct import → STL options** and enter 25.4. ASCII and binary STL are supported. |
| 3MF | Check the transformed position of every instance. Layerwork reads micron, millimeter, centimeter, inch, foot and meter units and supports nested components, reflections and Bambu Studio’s packaged object files. Choose materials again after conversion. Inspect modifiers, negative volumes and non-printable objects that become ordinary parts. Move parts from a combined multi-plate assembly to their intended plates. Studio hooks and toolpaths are ignored. |
| STEP or STP | Each placed solid becomes a separate mesh in millimeters. CAD history, annotations and surface-only geometry are omitted. Check curved features and joint dimensions after tessellation. |

Choose a file up to **64 MiB**. One import can place up to **512 parts**. A project can hold **1,000,000 triangles across all plates**, including every repeated instance. Adding a plate keeps the same project limit. If an import exceeds the remaining space, the current design stays unchanged. Remove unused parts, import into a separate project or export a smaller assembly from the original editor.

Layerwork keeps the full STL or 3MF mesh for preview, editing and export. It keeps the original file with the project when you apply the import. STEP solids are tessellated at the settings below. Some operations, including cuts and color regions, have [lower limits](modeling.md).

## STEP adapter on Ubuntu 24.04

**Layerwork uses Open CASCADE Technology** for STEP import. The separate `layerwork-step` executable dynamically links Ubuntu’s OCCT 7.6 libraries. The Ubuntu package records LGPL 2.1 with the Open CASCADE exception in `/usr/share/doc/libocct-data-exchange-7.6t64/copyright`. [OCCT source and license](https://github.com/Open-Cascade-SAS/OCCT/tree/V7_6_3)

For a debug build from the repository root, install the compiler and OCCT headers, compile the helper beside the application, and run the importer checks.

```sh
sudo apt install g++ libocct-data-exchange-dev
./crates/import/step/build.sh "${CARGO_TARGET_DIR:-target}/debug"
cargo test --locked -p layerwork-import -- --include-ignored
```

The helper takes a STEP stream on standard input. It uses OCCT’s STEP reader, transfers every root in millimeters, visits the located solids, validates each shape and meshes with 0.05 mm linear and 0.35 radian angular deflection settings. The adapter runs with a 35-second wall clock limit, 30 CPU seconds, a 1.5 GiB address-space limit and a 72 MiB output limit. Canceling stops the converter and discards its result. The Rust reader accepts only the versioned geometry stream and rechecks the converted mesh. [STEPControl Reader](https://occt3d.com/dev/doc/refman/html/class_s_t_e_p_control___reader.html)

## Verification

- The sample assembly in the source tree at `crates/import/tests/fixtures/blocks.step` was created with OCCT 7.6.3. It contains two instances of a 1 × 0.5 × 0.25 inch block. The import test observed 25.4 × 12.7 × 6.35 mm solids, one translated by 50.8 × 25.4 × 0 mm. Each has 8 shared vertices and 12 faces.
- The Rust tests build 3MF fixtures with mixed units, transforms and multiple referenced objects. They check mirrored winding and warnings for lost painting and modifiers. Archive traversal, symlinks, duplicates, external model paths, DTDs, broken references and recursive components are rejected. ZIP64, escaped part paths, more than 1,024 archive entries and more than 24 component levels are unsupported. The expanded package can contain up to 384 MiB, including at most 64 MiB for metadata and auxiliary files. Layerwork streams model coordinates and faces and checks the same byte limits before publishing Studio packages. [3MF Core Specification](https://github.com/3MFConsortium/spec_core)
- Run `cargo test --locked --release -p layerwork workbench::import_tests -- --include-ignored` to generate an 890,880-triangle sleeve in a temporary directory. The test compares every vertex and face after draft recovery, commit, reopen and 3MF export and reimport. A separate test confirms that exceeding the project budget by a single triangle on another plate leaves the draft and original files untouched.
- On Ubuntu 24.04.5, importing the [five-pin assembly re-exported by Studio 02.09.02.65](studio.md#spice-rack-walkthrough) recovered all five names and all 756 faces per pin. The combined bounds ran from (11, 21, 0) to (125, 39, 16) mm. To repeat, save a fresh copy from Studio, import it into a blank Layerwork project, and compare the part names, count and overall 114 × 18 × 16 mm dimensions.
