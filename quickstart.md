# Layerwork quickstart

Make a block, save a checkpoint and export a 3MF you can reproduce. This takes a few minutes and works offline. You can leave the filament shelf empty and skip sign-in. You don’t need a printer or Bambu Studio.

[Install Layerwork](installation.md) · [Back to the project](README.md)

For the illustrated version, press **F1** or choose [**Help**](docs/evidence/kiln-help.png) above **Settings**. On a narrow screen, look in the top-left menu. Use **Next** and **Back** or the left and right arrow keys. You can jump to a topic from the list or [step number](docs/evidence/help-topics.png).

Press **Esc** to try a step in the app. **F1** brings you back to that step until you finish the tutorial or quit Layerwork. The tutorial leaves your work untouched.

## 1. Create a blank project

Open Layerwork. If you already have projects, choose **Create new**. Name the project **Fit test**, keep **Blank project** selected and choose **Create project**.

![Create a new blank project](docs/evidence/kiln-create.png)

## 2. Make a block and save it

Open **Part → Create a part**. Keep **Block** selected, choose **Preview new part**, then **Apply preview**. Check that the block appears on the plate. Choose **Save checkpoint** and confirm the name.

**Generic PLA** belongs to the project. You can use it for this exercise without adding anything to your [filament shelf](docs/evidence/kiln-empty.png).

## 3. Export a 3MF

Press **Alt+S** to open Studio review. Check that the block fits on the plate, then choose **Save 3MF only**. In the **Export history** window that appears, expand **File details** to find the saved file.

![A saved 3MF in export history](docs/evidence/saved-3mf.png)

## 4. Reproduce the export

Close Layerwork, reopen **Fit test** by name and press **Alt+S**. Click the history icon at the top right to open **Export history**, then choose **Reproduce 3MF**. A second entry confirms that the copy passed verification.

## Try next

- [Try a different size](docs/modeling.md#place-and-scale-a-part) or [make a branch](docs/testing.md#try-a-merge-and-recover-a-branch) to compare variations.
- [Add a spool](README.md#use-your-own-filaments) and [set up future projects](README.md#set-up-future-projects).
- To open the file in Bambu Studio, open **Settings → Locations → Bambu Studio executable**. Select the program with **Browse**, then choose **Save changes**. In Studio review, choose **Generate and open**. Layerwork creates a new file and never starts a print. [Review multiple plates](docs/studio.md#review-a-project-in-studio)

Before printing, choose the actual filament and check the nozzle, bed, supports and clearances in Studio.
