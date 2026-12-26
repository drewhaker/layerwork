# Find and import a catalog model

Open a project and press **Alt+5**. Pick the destination plate at the bottom of the [import window](evidence/import-catalog.png).

## If you have a link

- **Open copied link** reads the clipboard once. Use it with a MakerWorld or Thingiverse model page, or with a direct HTTPS link to an STL, 3MF, STEP or STP file.
- To check the link first, paste it anywhere in the import window. On desktops that pass browser links through drag and drop, you can also drop the link on the plate. Layerwork selects the matching catalog. Choose **Open** for a listing or **Get model** for a direct file.
- Direct file links open an import preview when the site supplies the file. If the site asks for sign-in, redirects the request or requires a download button, use the model page in your browser.

## If you want to browse

1. Choose **MakerWorld** or **Thingiverse**. Enter a short phrase such as `M3 spacer` and choose **Search**. Leave the field empty to open the catalog home page.
2. In the browser, check the creator’s terms for the model and choose a file to download. If the site supplies a ZIP archive, extract the model first.
3. Return to Layerwork. Choose a new model in **Downloads** to preview it. If the download is still running, wait for it to finish and select **Refresh downloads**. You can always drop a file or choose one manually.
4. Check the model and destination, then choose **Apply preview**. See [importing geometry](import.md) for format details and limits.

## Source information

Select an imported part and look under **Source**. Layerwork saves the original file name, a known listing or download address and the retrieval date when available. It can read a designer, license and listing from a 3MF file. On Linux it can also recover a listing URL saved by your browser on the downloaded file. If only the catalog is known, the source links to its home page.

These details can be incomplete. Check the original listing for credit, modification and sharing requirements before distributing a remix. For Creative Commons designs, see the [license overview](https://creativecommons.org/cc-licenses/) and the exact license linked by the designer.

## What leaves the computer

Search opens your browser with the search terms. The browser handles account access for both sites. Layerwork never reads browser cookies or history. **Open copied link** only uses the clipboard when you click it. A direct download sends the link to the selected catalog or its file server, including any temporary query parameters the file needs. Layerwork omits those parameters from saved source links.

After you open a search or listing, Layerwork checks the top level of your Downloads folder when you return or press **Refresh downloads**. It displays at most five recent model files from that session. Closing the dialog or changing tabs ends the session. The session also expires after 30 minutes. File contents are read only when you select a model.

## Checking a source build

Run these tests from the repository root.

```sh
cargo test --locked -p layerwork -- discovery:: desktop::catalog desktop::workflow::import_local desktop::workflow::review_new
cargo test --locked -p layerwork-import
```

The tests use synthetic models, temporary folders and a loopback HTTP server. To check a live download, repeat the workflow with a model you can use, then reopen the project and verify the part’s source. Site availability and sign-in requirements can vary.
