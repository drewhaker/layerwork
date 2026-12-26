# Attribution and licenses

## Design materials

The maintainer supplied the design brief, the [interface mockups](https://github.com/mahaker1219/layerwork/tree/main/docs/design) and the project-start illustrations as ChatGPT-generated artwork. The brief and mockups document design ideas. The screenshots in the user guide show the running application.

The software license covers the original Layerwork code. Third-party names, marks and artwork retain their own terms. The ChatGPT mark identifies the optional OpenAI integration. Layerwork is independent of OpenAI and Bambu Lab.

## Desktop type and icons

The desktop embeds two static instances of [Roboto](https://github.com/google/fonts/tree/main/ofl/roboto) at normal width, weights 380 and 665. The font is distributed under the [SIL Open Font License](Roboto-OFL.txt).

The outline icons come from [Lucide Static](https://lucide.dev/guide/packages/lucide-static) 1.96.0. The font and name table are distributed under the [Lucide and Feather licenses](Lucide-LICENSE.txt). The names in `icons.json` map to the Unicode characters from the package’s `codepoints.json`.

## Phone photo transfer

The embedded phone page includes [@noble/ciphers 2.5.0](https://www.npmjs.com/package/@noble/ciphers/v/2.5.0) under its [MIT license](noble-ciphers-MIT.txt). The bundle and license travel with the application and the one-use local page.

## Rust dependencies

The [collected notices](Rust-dependencies.txt) include third-party fonts supplied with egui. See the [supplement](Rust-supplement.txt) for notices missing from individual crate archives. The inventory in `dependency-licenses.csv` covers all three build targets, including build and test dependencies.

Layerwork uses the unmodified [golf_boolmesh 0.3.0 source](https://crates.io/api/v1/crates/golf_boolmesh/0.3.0/download) under the Mozilla Public License, Version 2.0. Its license text appears in the collected notices.
