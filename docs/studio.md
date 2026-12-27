# Slicer compatibility

Use the arrow beside the top-right export action to choose a target or **Configure export targets**. The main button and **Alt+S** reopen the last successful action across projects. Cancelling a review or a failed launch leaves that choice unchanged. The menu explains missing executables and incompatible printers. Each slicer has its own executable preference.

**Export as 3MF** works offline without a slicer. Select the plates and check the revision. Acknowledge any printer fit warnings before saving. Layerwork checks the package and records it in export history. Open **File details** to copy the path or **Reproduce 3MF** to verify a fresh copy.

The portable file stores separate editable 3MF Core objects with base materials. It places multiple plates side by side on one build and records the original plate numbers, offsets, part IDs, material revisions and source attribution in `Metadata/layerwork.json`. Other applications may ignore that metadata. No printer settings or physical tray assignments are required.

## Review a project in PrusaSlicer

1. Under **Settings → Locations**, open the executable menu, choose **PrusaSlicer** and save a path with **Browse** or use **Auto**. Layerwork checks for `prusa-slicer` or the Flatpak launcher on Linux, `PrusaSlicer.app` on macOS and `prusa-slicer.exe` on Windows. An explicit `LAYERWORK_PRUSASLICER` environment variable overrides the saved path.
2. In **Printer defaults**, expand **Prusa**, choose your model and save. In an open project, select the printer in Models or change it during export review with **Alt+S**.
3. Select up to [nine nonempty beds](https://help.prusa3d.com/article/multiple-build-plates-on-prusaslicer_823894). Check the tool numbers in **Filaments**. The first appearance of a revision in the project's filament list determines its tool number. The Bambu tray plan stays separate. Unused tools in multi-tool projects use the first filament as a placeholder.
4. Choose **Save 3MF only** or **Generate and open**. When prompted, open the 3MF as a project to keep the settings and editable parts. **Before slicing, select the matching installed Prusa printer preset.** This file omits manufacturer start and end G-code, motion limits and calibration. Recheck the process after choosing the preset, especially on an MMU or XL. Confirm the nozzle, sheet, tool order, purge settings and clearances.

Layerwork exports bed shape, height, printer model and standard nozzle diameter. Each filament carries its name, type, color, first and later temperatures, flow ratio, cooling limits and volumetric limit. Process settings include layer height, perimeter and first-layer speeds, brim, supports and wipe tower. The first layer is 0.2 mm, or 0.3 mm for MINI and MK3S with the 0.8 mm nozzle. The project contains no sliced toolpaths. Layerwork never starts a print.

### Check the editable 3MF

PrusaSlicer 2.9.8 on Linux opened and re-exported an XL 2T example with three beds. Each bed kept its own two-volume pin and tools 1 and 2. The project retained both colors, temperatures, flow ratios, 0.16 mm layers, supports and wipe tower. The writer follows the [PrusaSlicer volume format](https://github.com/prusa3d/PrusaSlicer/blob/version_2.9.8/src/libslic3r/Format/3mf.cpp) and [bed offsets](https://github.com/prusa3d/PrusaSlicer/blob/version_2.9.8/src/libslic3r/MultipleBeds.cpp).

To generate the printer catalog and one-, three- and nine-bed examples in a temporary directory from the repository, run the following command. The last three paths in the test output are the multipart examples.

```sh
export LAYERWORK_PRUSA_FIXTURES=$(mktemp -d)
cargo test --locked -p layerwork-studio prusa_reference_plates -- --ignored --nocapture
```

Use `prusa-slicer --info --save saved.ini --export-3mf --output saved.3mf FILE` with a generated file to check the geometry and saved settings without printing.

## Set the Bambu Studio location

Open [**Settings → Export**](evidence/kiln-settings.png) before or after creating a project. Under **Bambu Studio executable**, choose **Browse**, or paste the program path without quotes or arguments. Select **Save changes**. This checks the location without launching Studio. Choose **Auto → Save changes** to use automatic detection again.

- **Ubuntu** accepts an executable AppImage, an installed program such as `bambu-studio` on your search path, or a Flatpak launcher. If you use an AppImage, make sure it has permission to run.
- **macOS** accepts the Bambu Studio app bundle or its executable.
- **Windows** accepts the full path to the Studio executable, such as `C:\Program Files\Bambu Studio\bambu-studio.exe`.

An existing **Remember path** setting carries over. A nonempty `LAYERWORK_STUDIO` environment variable takes precedence over the saved location. You can always save a 3MF and open it later.

## Review a project in Studio

1. Open your project and choose **Open in Studio** or **Alt+S**. Layerwork [selects populated plates](evidence/kiln-studio.png). Toggle a plate to change the selection. The menu under the title lets you choose another checkpoint or review the working draft.
2. Check the printer, build surface, nozzle and layer settings. Confirm each tray assignment against the physical spools. For multiple materials you can choose [**Assign in Studio**](evidence/studio-unassigned.png) for any tray. A single material can use **External**. If the project still uses Generic PLA, verify the actual filament before slicing.
3. Choose **Save 3MF only**. [Export history](evidence/saved-3mf.png) lets you reopen or reproduce the file. Expand **File details** only if you need **Copy path** or **Show file**.
4. To change Studio just for this session, choose **Studio settings → Locate Studio** in review. Choose **Remember path** to save the same preference as in Settings. **Generate and open** creates a new file. **Open in Studio** in the history opens an existing one. Neither action starts a print.

## Printer defaults

In **Printers**, select a printer, choose the nozzle diameter and build surface, and save. Set up each printer you use. A new project remembers these settings. Existing projects keep the hardware saved with their checkpoints. A printer with no saved setup starts with a 0.4 mm nozzle and Textured PEI Plate.

[Compare all supported printers, plate sizes, exclusions and supported surfaces.](printers.md) The menu shows unavailable surfaces in gray. Check the physical nozzle and plate before slicing. When linking filaments, use a saved process with the same hardware.

## Two plates from the Spice rack sample

This is a compatibility record for a former desktop sample. For a repeatable terminal check, use a temporary library and leave the resulting directory in place for comparison.

```sh
demo=$(mktemp -d)
XDG_DATA_HOME="$demo/data" layerwork test spice-demo "$demo/Spice rack" "$demo/output"
```

On December 25, 2026, Bambu Studio 02.09.02.65 opened [both plates together](evidence/studio-spice-rack.png). The CLI and desktop **Save Project as** preserved all 11 objects, 16 meshes, 9,362 faces, object names, assignments and 31 checked project settings. Maximum vertex shift was 0.000006 mm.

| Plate | What to look for in Prepare |
| --- | --- |
| [Five pins](evidence/studio-numbered.png) | Five Lagoon bodies and five Honey numbers. The control is Pin 3. |
| [End clips](evidence/studio-clips.png) | Six Lagoon clips, each with a mounting hole. |

An additional offline CLI slice at 0.16 mm produced toolpaths for all five pins and all six clips. The headless CLI skipped thumbnail generation. The distributed example is the editable, unsliced project. Studio recommended enabling the prime tower for multiple colors. We kept the sample settings unchanged. Review tower placement, purging, bridge support, adhesion and actual tray assignments before printing. No printer was connected.

## Earlier reference projects

Keep the saved 3MF when moving a project between operating systems. Layerwork checks the exact file hash before reporting a successful reproduction. Small differences in floating-point calculations can change the last digits of a coordinate on another platform. If the check fails, you can still open the original 3MF or generate a fresh export from the checkpoint.

On December 24, 2026, six editable projects passed a round trip through **Bambu Studio 02.09.02.65** on Ubuntu 24.04.5 x86-64. The tested [Ubuntu 24.04 AppImage](https://github.com/bambulab/BambuStudio/releases/tag/v02.09.02.65) has SHA-256 `7a94fed5e851157dd6ec18877a7657dd6d6407284c592736d3144555ed5bc04c`. The tests used its extracted `AppRun` executable.

Studio’s command-line exporter read a single-spool A1 project, an A1 project with two separate objects, multipart pins for both printers and three-plate projects for both printers. We also opened both inlaid pins and both three-plate projects in the desktop **Prepare** view and checked new copies made with **Save Project as**. Studio showed its customized-preset confirmation before opening. No printer was connected and no slicing or printing was requested. [Inlaid pin in Prepare](evidence/studio-inlay.png) · [Separate objects in Prepare](evidence/studio-prepare.png)

## What survived the desktop saves

The following values are test inputs. Confirm your own material settings before printing.

| Check | Result for both inlaid pins |
| --- | --- |
| Plate and parts | One build item with a teal pin body on filament 1 and an orange 0.6 mm recessed ring on filament 2. All 1,172 body triangles and 416 inlay triangles retained their vertex indices. Maximum vertex displacement was below 0.000011 mm in printer coordinates. |
| Machine | The A1 saved its 256 mm bed and the A1 mini saved its 180 mm bed. Both kept the 0.4 mm nozzle and Textured PEI Plate. |
| Filaments | Layerwork PLA+ and Layerwork Silk PLA retained distinct names, colors and PLA family. The nozzle temperatures were 207/225 °C on the first layer and 205/220 °C thereafter. The shared bed temperatures were 58 °C and 55 °C respectively. |
| Flow and cooling | Flow ratios were 0.98/1.02, volumetric limits 14.5/9.2 mm³/s, and minimum and maximum part cooling 80/65%. Studio may apply separate first-layer and overhang rules. |
| Process | The modified 0.20 mm Standard preset showed a 0.16 mm layer height. Outer wall, inner wall and initial layer speeds were 40, 72 and 22 mm/s. Support and the prime tower were enabled, with a 2.5 mm outer brim. |
| Prime tower | Its lower-left corner was at (15, 206) mm on the A1 and (15, 130) mm on the A1 mini. Both were visible on the bed. Studio’s actual footprint depends on slicing and material changes. [Tower geometry in Studio](https://github.com/bambulab/BambuStudio/blob/v02.09.02.65/src/libslic3r/Print.cpp#L1184-L1215) |

Suggested physical slots A1 and A3 stay in Layerwork’s manifest. Verify the tray mapping, first-layer clearance, purge volumes and support geometry in Studio. The project uses filament indices 1 and 2. The exporter rejects requests to apply a measured pressure advance K through these project settings. Keep it as a calibration observation. [Studio pressure advance settings](https://github.com/bambulab/BambuStudio/blob/v02.09.02.65/src/libslic3r/PrintConfig.cpp#L3156-L3161)

## Multiple plates in one project

Both the A1 and A1 mini desktop checks opened all three beds together. Each bed retained its name, its parts and its position. The three project filaments appeared in the same order in both saves. [Three plates in Prepare on the A1 mini](evidence/studio-multiplate.png)

| Studio plate | Body and project filament | Inlay and project filament |
| --- | --- | --- |
| 1 | Orange silk sample · 1 | None |
| 2 | Teal pin · 2 | Orange silk · 1 |
| 3 | Copper pin · 3 | Orange silk · 1 |

The first plate uses one filament, so Studio displayed towers only on the second and third beds. The suggested physical slots were A3, A1 and A4 for project filaments 1, 2 and 3. The manifest records each assignment with its exported plate number, original part ID, mesh ID, object ID and project filament index. Repeating a part ID on another bed does not merge the parts.

Combine nonempty plates from one snapshot using the same printer, process and outer-wall speed. The project supports [up to 32 filament revisions](https://github.com/bambulab/BambuStudio/blob/9d78c04efd9d0bb9354c1b7ee547a291c5d9f50e/src/libslic3r/Model.hpp#L717-L721). The writer checks a combined limit of one million triangles and three million vertices.

Layerwork keeps each filament’s first-layer and later bed temperatures. Multiple materials and different temperatures trigger a warning. Verify that your actual materials can share a bed, adhere to each other where needed and use an appropriate purge plan before slicing. If the same revision has conflicting settings, review the linked profile or export the plates separately.

Tray assignments are optional for multi-material projects. You can map up to four physical trays here or finish in Studio. **Assign in Studio** leaves a filament unassigned and keeps your last confirmed plan intact. A single material without a tray uses the external spool. The export receipt records each mapping, missing trays and temperature differences.

Studio supports [up to 36 plates](https://github.com/bambulab/BambuStudio/blob/v02.09.02.65/src/slic3r/GUI/PartPlate.hpp#L36-L48). Unit tests cover the full grid. The desktop check covered three beds. Build item translations preserve each bed’s local coordinates, using Studio’s [grid layout](https://github.com/bambulab/BambuStudio/blob/v02.09.02.65/src/slic3r/GUI/PartPlate.cpp#L4910-L4921) and [spacing](https://github.com/bambulab/BambuStudio/blob/v02.09.02.65/src/slic3r/GUI/PartPlate.cpp#L5799-L5813) of 307.2 mm on the A1 or 216 mm on the A1 mini.

## One object with four colors

On December 25, 2026, the [pencil cup fixture](testing.md#try-inventory-and-multicolor-parts) opened in the same Studio build. **Prepare → Objects** showed four individually assigned parts in a single cup on plate 1. The Cobalt tray stayed on plate 2. The command-line round trip and a desktop **Save Project as** kept all 1,016 triangles. The largest observed vertex shift was 0.000010 mm.

| Studio filament | Profile color | Cup height above base | Cup triangles |
| --- | --- | --- | --- |
| 1 | Cobalt · `#315AC5` | 0–22 mm | 188 |
| 2 | Lagoon · `#388B85` | 22–44 mm | 256 |
| 3 | Honey · `#F2B950` | 44–66 mm | 256 |
| 4 | Coral · `#F16A5D` | 66–88 mm | 192 |

The tray used filament 1 and had 124 triangles. A second example divided the cup along X at 40 mm. The CLI retained both 80-triangle halves with a maximum shift of 0.000006 mm. [Review in Layerwork](evidence/color-handoff.png) · [Inspect the saved layout in Studio](evidence/studio-color-prepare.png)

Studio recommended enabling a prime tower for the multicolor project. The verification left the preset unchanged. Review the tower, purge volumes, assigned trays and clearances before slicing. These checks did not involve a printer.

## Repeat the checks

From the repository root, run the unit tests and the Python 3 round trip. Substitute your absolute Studio executable path. The script creates six fixtures and temporary Studio preferences. On headless Ubuntu, prefix the Python command with `xvfb-run -a`.

```sh
cargo test --locked -p layerwork-studio
python3 crates/studio/tests/studio_roundtrip.py "/path/to/BambuStudio.AppImage"
```

To check the [printer catalog](printers.md), add `--catalog`. This run generates a two-material project for each of 16 printers at four nozzle sizes. Each file goes through Studio’s command-line exporter. The comparison checks the resulting machine, process, build area, material settings and mesh against the original.

```sh
python3 crates/studio/tests/studio_roundtrip.py "/path/to/BambuStudio.AppImage" --catalog
```

To check a particular Layerwork export, append `--project "/path/to/plate.3mf"` to the Python command. To repeat the desktop check, first generate permanent copies of the fixtures.

```sh
export LAYERWORK_REFERENCE_DIR="$(mktemp -d)"
cargo test --locked -p layerwork-studio studio_reference_plates -- --ignored --nocapture
```

Open each printed `inlay` and `three plates` path as a project in Studio. Inspect **Prepare**, including the actual layer height under **Quality**, then choose **File → Save Project as** and save to a new path. Compare those two files without reopening Studio.

```sh
python3 crates/studio/tests/studio_roundtrip.py --compare "/path/to/original.3mf" "/path/to/saved.3mf"
```

The comparison resolves internal and external 3MF components, combines their translations, checks plate membership, part names, filament assignments and triangle indices, and allows 0.00005 mm of vertex rounding. It compares each exported setting except Studio’s internal list of profile differences, which the desktop regenerates on save. Run both checks when upgrading Studio. The CLI on this host emitted an OSMesa thumbnail diagnostic but returned success and produced complete editable geometry and settings. The desktop check used Xvfb and software rendering. Physical printer and Flatpak checks remain pending.

## Format decisions

Layerwork writes a [3MF Core model](https://github.com/3MFConsortium/spec_core) with project JSON and model configuration from local inputs. The Application metadata carries the tested Studio format/version marker and Designer identifies Layerwork. Studio uses the BambuStudio prefix to recognize project settings. A generic marker caused this build to revert to default temperatures. [Studio 3MF importer](https://github.com/bambulab/BambuStudio/blob/v02.09.02.65/src/libslic3r/Format/bbs_3mf.cpp)

The multipart writer marks overrides in `different_settings_to_system` in process, filament and printer order. Without this list, the CLI retained a 0.16 mm layer height while desktop Prepare restored the installed 0.20 mm preset. The legacy 0.1.0 writer remains byte-compatible for reproducing older artifacts. Recheck those projects’ actual settings in Prepare. [How Studio separates project profiles](https://github.com/bambulab/BambuStudio/blob/v02.09.02.65/src/libslic3r/PresetBundle.cpp#L5688-L5708) · [Desktop preset refresh](https://github.com/bambulab/BambuStudio/blob/v02.09.02.65/src/libslic3r/Preset.cpp#L2336-L2352)

## Spice rack walkthrough

The original `demo`, `five-pins` and `export PROJECT HEAD OUTPUT_DIR` commands produced a fresh spice-rack plate from a new local library. The same Studio build opened it in Prepare and showed five teal objects on the A1 plate. The Studio re-export measured 114 × 18 × 16 mm and contained 756 triangles per pin. It retained all five names (including the control), placement, example PLA profile, 210 °C nozzle, 55 °C bed, 0.4 mm nozzle and 40 mm/s outer-wall speed. [Five-pin plate in Studio](evidence/studio-five-pins.png)

## Physical printer review

When a design pins a physical printer, review shows that instance's feed system. Assign each project filament to an input. The four AMS Lite positions, five MMU3 inputs and XL tools belong to separate plans. Choosing an occupied input swaps assignments. Only the selected plates' revisions appear. A single-spool setup has no tray controls and requires one filament revision.

Confirmed mappings are local to the printer ID and feed system. The MMU3 and XL plans are advisory. PrusaSlicer receives project-order tools and no Bambu tray metadata. Check the final physical mapping in your slicer. Replaying an export does not update the plan.

## Desktop handoff coverage

Use **Settings → Export** to choose a separate executable for each application. Select the target from the top-right arrow. A missing executable or unsupported printer is identified before launch. After a launch failure, open **Export history** and retry with the recorded target. The saved file is checked against its receipt before opening. None of these actions request a slice or send a job to a printer.

| Desktop target | Supported printer selection | Editable data and limits | Native application checks |
| --- | --- | --- | --- |
| Bambu Studio | Bambu Lab catalog only | Bambu project, up to 36 plates and 32 material revisions | Existing package and replay tests. No new GUI verification |
| PrusaSlicer | Prusa catalog only | Prusa project, up to 9 beds and the printer's tool count | Linux CLI 2.9.8 as described above |
| OrcaSlicer | Any catalog printer as geometry only | Core 3MF, one plate, up to 32 base colors | Experimental. No live version verified |
| UltiMaker Cura | Any catalog printer as geometry only | Core 3MF, one plate, up to 32 base colors | Experimental. No live version verified |
| Creality Print | Any catalog printer as geometry only | Core 3MF, one plate, up to 32 base colors | Experimental. No live version verified |

The three experimental adapters use independent objects in millimeters. The receiving program may discard colors or rearrange parts. Select its printer preset and verify the orientation, positions, materials and process settings before slicing. Physical slot plans, printer-specific presets and material tuning are unsupported for these adapters. Their optional executable overrides are `LAYERWORK_ORCASLICER`, `LAYERWORK_CURA` and `LAYERWORK_CREALITY_PRINT`.

For each adapter, check one plain object and a multicolor assembly. Compare object count and dimensions with the source, then confirm the target can move individual objects. Record the OS, version and any conversion loss. Windows and macOS GUI checks are still outstanding for all targets. The portable fixture tests run locally with `cargo test --locked -p layerwork portable_handoffs`.
