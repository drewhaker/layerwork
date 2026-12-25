# Find and import a catalog model

Open **Import part** with **Alt+5**. The [Examples gallery](import.md#try-an-example-offline) works offline. For MakerWorld and Thingiverse, Layerwork hands your search terms to your default browser when you press **Search**. The site and browser receive the query and may use their own cookies. Leave private project details out of the search box. If the site changes its search links, open its home page and use its own search.

1. Pick **MakerWorld** or **Thingiverse** and enter a short search, such as `M3 spacer`.
2. Open the creator’s model page. Review the license, credit requirements and permission to modify or share the model. Check whether commercial use, prints and digital files have different rules. If the intended use is unclear, ask the creator before proceeding.
3. Use the site’s download controls. If the site supplies a ZIP archive, extract the desired model locally. Choose an STL, 3MF or STEP file. See the [import guide](import.md) for conversion limits.
4. Record the creator, direct HTTPS listing URL, license name and version, modification and sharing restrictions, and retrieval date in UTC, such as `2026-12-24`. Use **None** for restrictions only after verifying that none apply. Keep source links and attribution for every upstream design required by the terms.
5. Drop the downloaded file into the matching tab, confirm you checked the terms, then choose **Review import**. Check the destination plate, size and attribution before applying the preview. The source record stays with the part across branches. When distributing an allowed remix, include the required credits, license links and modification notices with the shared files.

| Site | Listing to record | Where to check permissions |
| --- | --- | --- |
| [MakerWorld](https://makerworld.com/en) | Use `https://makerworld.com/en/models/12345` with the actual model number. A title and a `#profileId-12345` suffix are also accepted. | Check the listing and any creator-specific terms. Bambu Lab describes [model attribution](https://blog.bambulab.com/makerworld-3d-model-platform/) and [commercial memberships](https://blog.bambulab.com/empowering-our-creators-with-new-commercial-license-membership/). |
| [Thingiverse](https://www.thingiverse.com/search) | Use `https://www.thingiverse.com/thing:12345` with the actual Thing number. | Review the license on the Thing page and any download notice. The [site’s download guidance](https://www.thingiverse.com/groups/thingiverse/forums/general) discusses individual files and licensing. |

Remove tracking query parameters from the listing URL. If a localized title contains escaped characters, use the short numeric listing link after verifying that it resolves to the same model. Shortened share links, search pages, direct downloads and links to other hosts fail the listing check.

For Creative Commons designs, consult the [license overview](https://creativecommons.org/cc-licenses/) and the exact license linked by the designer. A download button alone says little about remix or redistribution rights.

## What Layerwork verifies

Layerwork checks the listing format for the selected catalog, required attribution fields, and a valid retrieval date no later than today. The creator, license, file identity and your intended use need your review. The browser handles account access and downloads. Layerwork has no automated download authorization configured for either site and never scrapes either catalog. [Thingiverse discusses third-party API access separately](https://forum.thingiverse.com/t/thingiverse-api-please-share-your-feedback/984).

To test the adapters without opening a browser, run the following from the repository root.

```sh
cargo test --locked -p layerwork discovery::
```

These checks cover the actual browser command and encoded query, site-specific listing formats, missing credit and license fields, and calendar dates. Live search and download availability depend on the sites. To test by hand, repeat the steps for each catalog with a permitted file. Try copying a listing from the other site and leaving the license blank. Both cases should block import. Restore the correct details, review the draft and inspect the attribution after reopening the project.
