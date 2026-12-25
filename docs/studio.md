# Bambu Studio compatibility

On December 24, 2026, four editable projects passed a round trip through **Bambu Studio 02.09.02.65** on Ubuntu 24.04.5 x86-64. The tested [Ubuntu 24.04 AppImage](https://github.com/bambulab/BambuStudio/releases/tag/v02.09.02.65) has SHA-256 `7a94fed5e851157dd6ec18877a7657dd6d6407284c592736d3144555ed5bc04c`. The tests used its extracted `AppRun` executable.

Studio’s command-line exporter read a single-spool A1 project, an A1 project with two separate objects, and multipart pins for the A1 and A1 mini. We also opened both inlaid pins in the desktop **Prepare** view and checked new copies made with **Save Project as**. Studio showed its customized-preset confirmation before opening. No printer was connected and no slicing or printing was requested. [Inlaid pin in Prepare](evidence/studio-inlay.png) · [Separate objects in Prepare](evidence/studio-prepare.png)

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

## Repeat the checks

From the repository root, run the unit tests and the Python 3 round trip. Substitute your absolute Studio executable path. The script creates four fixtures and temporary Studio preferences. On headless Ubuntu, prefix the Python command with `xvfb-run -a`.

```sh
cargo test --locked -p layerwork-studio
python3 crates/studio/tests/studio_roundtrip.py "/path/to/BambuStudio.AppImage"
```

To check a particular Layerwork export, append `--project "/path/to/plate.3mf"` to the Python command. To repeat the desktop check, first generate permanent copies of the fixtures.

```sh
export LAYERWORK_REFERENCE_DIR="$(mktemp -d)"
cargo test --locked -p layerwork-studio studio_reference_plates -- --ignored --nocapture
```

Open each printed `inlay` path as a project in Studio. Inspect **Prepare**, including the actual layer height under **Quality**, then choose **File → Save Project as** and save to a new path. Compare those two files without reopening Studio.

```sh
python3 crates/studio/tests/studio_roundtrip.py --compare "/path/to/original.3mf" "/path/to/saved.3mf"
```

The comparison resolves internal and external 3MF components, combines their translations, checks plate membership, part names, filament assignments and triangle indices, and allows 0.00005 mm of vertex rounding. It compares each exported setting except Studio’s internal list of profile differences, which the desktop regenerates on save. Run both checks when upgrading Studio. The CLI on this host emitted an OSMesa thumbnail diagnostic but returned success and produced complete editable geometry and settings. The desktop check used Xvfb and software rendering. Physical printer and Flatpak checks remain pending.

## Format decisions

Layerwork writes a [3MF Core model](https://github.com/3MFConsortium/spec_core) with project JSON and model configuration from local inputs. The Application metadata carries the tested Studio format/version marker and Designer identifies Layerwork. Studio uses the BambuStudio prefix to recognize project settings. A generic marker caused this build to revert to default temperatures. [Studio 3MF importer](https://github.com/bambulab/BambuStudio/blob/v02.09.02.65/src/libslic3r/Format/bbs_3mf.cpp)

The multipart writer marks overrides in `different_settings_to_system` in process, filament and printer order. Without this list, the CLI retained a 0.16 mm layer height while desktop Prepare restored the installed 0.20 mm preset. The legacy 0.1.0 writer remains byte-compatible for reproducing older artifacts. Recheck those projects’ actual settings in Prepare. [How Studio separates project profiles](https://github.com/bambulab/BambuStudio/blob/v02.09.02.65/src/libslic3r/PresetBundle.cpp#L5688-L5708) · [Desktop preset refresh](https://github.com/bambulab/BambuStudio/blob/v02.09.02.65/src/libslic3r/Preset.cpp#L2336-L2352)

## Spice rack walkthrough

The original `demo`, `five-pins` and `export PROJECT HEAD OUTPUT_DIR` commands produced a fresh spice-rack plate from a new local library. The same Studio build opened it in Prepare and showed five teal objects on the A1 plate. The Studio re-export measured 114 × 18 × 16 mm and contained 756 triangles per pin. It retained all five names (including the control), placement, example PLA profile, 210 °C nozzle, 55 °C bed, 0.4 mm nozzle and 40 mm/s outer-wall speed. [Five-pin plate in Studio](evidence/studio-five-pins.png)
