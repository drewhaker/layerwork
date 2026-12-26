# Choose a Bambu Lab printer

Open **Settings → Printer defaults**. Choose your printer, nozzle and build surface, then select **Save changes**. Repeat for any other machines you use. The last printer you save is selected for new projects.

![The printer menu shows each model’s printable dimensions and opens on the current printer](evidence/printer-catalog.png)

- In **Create new**, choose a different printer for just that project.
- In **Models**, the printer menu changes the working draft. Check the placement of your parts after switching to a smaller plate. Save a checkpoint to keep the change.
- In **Open in Studio**, the same menu switches the export target for the selected plates. Review the fit and tray plan before saving the 3MF. This choice leaves your original design intact.

## Plate sizes

Dimensions are in millimeters. X is the width of the plate, Y is its depth and Z is the printable height specified by the [Bambu Studio machine profiles](https://github.com/bambulab/BambuStudio/tree/9d78c04efd9d0bb9354c1b7ee547a291c5d9f50e/resources/profiles/BBL/machine). A machine’s mechanical travel can be greater.

| Printer | X × Y | Z | Placement notes |
| --- | --- | --- | --- |
| A1 mini | 180 × 180 | 180 | |
| A1, P2S | 256 × 256 | 256 | |
| P1P, P1S, X1, X1 Carbon, X1E | 256 × 256 | 250 | Leave the lower-left 18 × 28 mm clear |
| P3C | 256 × 256 | 260 | |
| X2D | 256 × 256 | 261 | Check each nozzle’s reach |
| A2L, H3C | 330 × 320 | 325 | |
| H2C | 330 × 320 | 325 | Check each nozzle’s reach |
| H2D, H2D Pro | 350 × 320 | 325 | Check each nozzle’s reach |
| H2S | 340 × 320 | 340 | |

The [H2D Pro workspace](evidence/printer-rectangular.png) shows a rectangular bed. On a [P1S](evidence/printer-exclusion.png), the yellow cross marks an area to keep clear. Layerwork checks the part footprint and any brim you specify. Its automatic placement also avoids this corner.

The preview shows the full plate on dual-nozzle machines. A single nozzle may reach only part of that plate. Confirm the toolhead assignment, support material, purge settings and prime tower in Studio before slicing.

## Nozzles and surfaces

Choose **0.2**, **0.4**, **0.6** or **0.8 mm**. On a dual-nozzle printer, Layerwork exports the same diameter for both nozzles. Check the actual hardware in Studio.

All 16 presets offer **Textured PEI** and **Cool Plate SuperTack**. The [surface menu](evidence/printer-surfaces.png) grays out choices the selected profile does not support.

| Additional surface | Compatible models |
| --- | --- |
| Smooth PEI / High Temp | All except H2C, H3C and P3C |
| Engineering | All except A1 mini |
| Cool Plate | A1, P1P, P1S, X1, X1 Carbon and X1E |
| 3D Effect | None of these presets |

## Your tray plan

Open **Filaments → Inventory → Filament trays** and choose a printer. Record up to four trays for that machine. Your saved plan is shared across projects on this computer. Layerwork does not read the printer. If you need more trays or prefer to assign materials later, choose **Assign in Studio** during [export review](studio.md#review-a-project-in-studio).
