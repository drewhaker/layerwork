# Edit a parametric part

Open the part inspector and choose **New CadQuery part**. Describe a block, cylinder, knob or slotted pin. Choose **Choose from description**, then review the template and the dimensions. Numbers are interpreted in the order shown on the form, in millimeters. Use **Preview part** and inspect the result before applying. **Parameters** reopens a supported shape on the selected part, preserving its ID, placement and material.

**Advanced · CadQuery source** shows a versioned CadQuery template. Edit the numeric declarations at the top and select **Validate source**. Each checkpoint stores the shape recipe, dimensions and validated template alongside the stable part ID. Reopening regenerates canonical source from the recipe. Stored text never executes. An unrelated native reshape discards the old template in the new revision. Changing the structure of the program, adding statements or exceeding the size limits produces an error. This build uses a bounded native evaluator for the supported templates and never starts a Python runtime. It cannot run arbitrary CadQuery programs. Imported meshes remain meshes.

Knob bores pass through the entire height. Pin slots extend halfway down from the top. Measure and test-fit the opening before using the result.
