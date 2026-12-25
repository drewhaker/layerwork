# Bambu Studio compatibility

On December 24, 2026, Layerwork’s single-spool and dual-material fixtures survived an editable project round trip in **Bambu Studio 02.09.02.65** on Ubuntu 24.04.5 x86-64. The tested Ubuntu 24.04 AppImage has SHA-256 `7a94fed5e851157dd6ec18877a7657dd6d6407284c592736d3144555ed5bc04c`. [Official release and AppImage](https://github.com/bambulab/BambuStudio/releases/tag/v02.09.02.65)

Studio’s desktop Prepare view opened the dual-material export with the A1, 0.4 mm nozzle, textured plate, both material names, both colors, and the two objects. This check used an isolated preferences folder and a virtual X11 display. Studio presented its standard customized-preset confirmation first. [Observed Prepare view](evidence/studio-prepare.png)

| Field | Verification |
| --- | --- |
| Objects and plate | Studio re-export preserved the original fixture vertices in printer coordinates, face counts, object names, extruder assignments and plate membership. |
| Machine and process | The CLI round trip retained the A1, 0.4 mm nozzle, textured PEI surface and 40 mm/s outer wall. |
| Filaments | Single PLA retained 205 °C nozzle and 55 °C bed. Dual PLA and Silk retained 205/220 °C, separate colors, 55 °C bed and project indices 1/2. |
| Physical A1/A3 trays | Suggestions are recorded in the Layerwork manifest. Confirm actual trays in Studio. Physical hardware, Mini GUI and Flatpak checks are pending. |

## Repeat the check

From the repository root, substitute your absolute executable path. The second command generates two fresh fixtures, runs Studio’s project exporter and compares its output to the originals. It requires Python 3 and a working Studio installation. On a headless Ubuntu system, prefix it with `xvfb-run -a`.

```sh
cargo test --locked -p layerwork-studio
python3 crates/studio/tests/studio_roundtrip.py "/path/to/BambuStudio.AppImage"
```

For the desktop check, keep the test fixtures and open the printed dual path with Studio. Choose **Prepare** and inspect both objects and the project filaments. Slicing remains a user decision.

```sh
export LAYERWORK_REFERENCE_DIR="$(mktemp -d)"
cargo test -p layerwork-studio studio_reference_plates -- --ignored --nocapture
```

## Serializer decision

The writer constructs a fresh 3MF Core model and adds the Studio project JSON and model configuration. All geometry, fixture content and settings come from local inputs. The Application metadata carries the tested Studio format/version marker and Designer identifies Layerwork. Studio uses the BambuStudio prefix to recognize project settings. A generic producer marker caused this build to revert to default temperatures in early round trips. Per-filament arrays include the 1.75 mm diameter and support flag for every material. Re-run both checks when upgrading Studio. [Bambu Studio 3MF importer](https://github.com/bambulab/BambuStudio/blob/v02.09.02.65/src/libslic3r/Format/bbs_3mf.cpp) · [3MF Core specification](https://github.com/3MFConsortium/spec_core)

The CLI emitted an OSMesa thumbnail-rendering diagnostic on this test host. It returned success and the independently reopened project retained the tested values. The desktop check used Xvfb and software rendering. Layerwork’s launch action passes the absolute project path as one argument, retains the export on failure and checks its digest before retry.

## Spice rack walkthrough

The application's `demo`, `five-pins` and `export PROJECT HEAD OUTPUT_DIR` commands produced a fresh spice-rack plate from a new local library. The same Studio build opened it in Prepare and showed five teal objects on the A1 plate. The Studio re-export measured 114 × 18 × 16 mm and contained 756 triangles per pin. It retained all five names (including the control), their placement, example PLA profile, 210 °C nozzle, 55 °C bed, 0.4 mm nozzle and 40 mm/s outer-wall speed. [Five-pin plate in Studio](evidence/studio-five-pins.png)
