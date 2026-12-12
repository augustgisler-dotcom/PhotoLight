<h1 align="center">PhotoLight</h1>

<h3 align="center">A raw photo developer and library for iPad, written in Rust.</h3>

<p align="center">
  Import raw files from your Photos albums, edit them without touching the originals, and export JPEGs straight back
  to Photos. PhotoLight is an iPad port of <a href="https://github.com/storytold/lightcraft">LightCraft</a>,
  the open-source Rust photo library and raw developer.
</p>

<p align="center">
  <img alt="Pure Rust" src="https://img.shields.io/badge/pure-Rust-f2a516?style=flat-square&logo=rust&logoColor=white">
  <img alt="iPadOS 27" src="https://img.shields.io/badge/iPadOS-27-8a5800?style=flat-square">
  <img alt="License: MIT OR Apache-2.0" src="https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-8a5800?style=flat-square">
</p>

<p align="center">
  <img src="docs/images/photolight-ipad-edit.jpg" alt="PhotoLight on an iPad: a waterfall photo in the loupe with the Light panel open on the right (Exposure, Contrast, Highlights, Shadows, Whites, Blacks) and a filmstrip of NEF files below" width="100%">
</p>

<p align="center">
  <a href="#what-you-can-do">What you can do</a> ·
  <a href="#install-on-your-ipad">Install</a> ·
  <a href="#status">Status</a> ·
  <a href="#building">Building</a> ·
  <a href="#how-it-works">How it works</a> ·
  <a href="#license-and-credits">License</a>
</p>

## What you can do

**Bring photos in from where they already are.**
Pick photos from your Photos library or an album with the system picker, or drag them in from Photos or Files. Originals
are copied into the app and never modified. Your library and every edit are saved on the device and are there the next
time you open the app.

**Develop raw files non-destructively.**
Every adjustment is a setting on top of the original, rendered through LightCraft's 32-bit float, wide-gamut pipeline.
The Edit panel has the Light controls (Exposure, Contrast, Highlights, Shadows, Whites, Blacks), a tone curve, white
balance and colour, a colour mixer, effects, profiles, and Auto, B&W, HDR and Reset buttons. Crop and Geometry cover
aspect ratios, straightening, rotating, flipping and perspective. Masks let you apply local adjustments with a brush,
gradients or range selections.

<table>
<tr>
<td width="50%"><img src="docs/images/photolight-ipad-library.jpg" alt="The PhotoLight library grid: 81 photos from a waterfall hike on one date, one selected, with the Edit panel open on the right and a bar of view modes, star ratings and flags along the bottom"><br><sub><b>Library.</b> A grid of your imported photos, with ratings, pick and reject flags, and a size slider.</sub></td>
<td width="50%"><img src="docs/images/photolight-ipad-before-after.jpg" alt="Side-by-side Before and After views of a waterfall photo, with Exposure 0.34, Contrast 20, Highlights 15, Shadows 12, Whites -17 and Blacks -18 in the Light panel"><br><sub><b>Before and after.</b> Compare the original and your edit side by side while you drag a slider.</sub></td>
</tr>
</table>

**Sort and cull.**
Rate, flag, label and filter. Edit → Select by selects photos by flag, rating, colour label, or whether they have edits.
Deleting moves photos to Recently Deleted, so it can be undone.

**Export to Photos.**
Exports are saved to your Photos library in a separate album, **PhotoLight Exports**, so edited versions stay apart
from your originals. JPEG export works today. Exporting many full-resolution photos at once can go past the memory an
app gets by default; see [Install on your iPad](#install-on-your-ipad).

**Made for touch and Apple Pencil.**
Sliders use real iPadOS controls laid over the panel, so a finger on a slider moves it instead of scrolling the panel.
Hovering the Apple Pencil over the screen highlights what it is over, like a mouse pointer.

<p align="center">
  <img src="docs/images/photolight-ipad-crop.jpg" alt="The Crop panel on an iPad with aspect ratio, rotate, flip, straighten and angle controls, a rule-of-thirds overlay on the After image, and a Geometry section below" width="100%">
  <br>
  <sub>Crop and Geometry, with the original and the cropped result side by side.</sub>
</p>

## Install on your iPad

PhotoLight is not on the App Store. Every push to the `ios-port` branch builds an **unsigned** `.ipa` on GitHub Actions,
and you sign and install it yourself with a sideloading tool such as [SideStore](https://sidestore.io).

**From a SideStore source.** Once a release has been published, add this source in SideStore (Sources, then +)
and install and update PhotoLight from its Browse tab:

```
https://raw.githubusercontent.com/augustgisler-dotcom/photolight/ios-port/source.json
```

**By hand.**

1. Open the [iOS build workflow](https://github.com/augustgisler-dotcom/PhotoLight/actions/workflows/ios-port.yml) and
   pick the latest successful run.
2. Download the **PhotoLight-unsigned-ipa** artifact and unzip it. Artifacts are kept for 14 days; rerun the workflow
   (**Run workflow**) if it has expired.
3. Open `PhotoLight-unsigned.ipa` in SideStore, which signs it with your Apple ID and installs it.

Either way, allow access to Photos when asked. PhotoLight needs full access to import from an album and to save exports.

**Large exports.** A full-resolution raw file takes several hundred megabytes while it is developed, and an export runs
more than one at a time. With the default memory budget, exporting a batch of high-resolution photos can make iPadOS
close the app. Giving the app the increased memory limit avoids this: the author uses
[GetMoreRam](https://github.com/hugeBlack/GetMoreRam) on a 12 GB iPad Air (M4) and no longer sees crashes on large batches.

To turn it on (steps from the GetMoreRam README):

1. Sideload GetMoreRam itself, the same way as PhotoLight (it has no release downloads listed on its page, so you may
   need to build it yourself).
2. In its Settings, sign in with the Apple ID you used to sign PhotoLight.
3. Open the **App IDs** page and tap **Refresh**.
4. Tap PhotoLight, then **Add Increased Memory Limit**.
5. Reinstall PhotoLight from SideStore, and check that it now shows the Increased Memory Limit.

This only enlarges the memory iPadOS lets the app use. It does not make PhotoLight use less.

**Low-memory mode (base and older iPads).** On an iPad with little RAM, turn on Low-memory mode. It runs exports and
the other batch jobs one photo at a time and keeps the caches under 1 GB, so iPadOS is less likely to close the app. It is
slower, and it does not need GetMoreRam. PhotoLight asks about it once, the first time it starts (after the tour). You can
change it later in either of two places:

- **Settings, Performance, Low-memory mode** (the Settings dialog).
- **Touch and hold the app icon** on the Home Screen and choose *Turn On Low-Memory Mode* or *Turn Off Low-Memory Mode*.
  The title shows what it will do. It takes effect the next time the app is open.

## Status

PhotoLight is a young port that is developed on a single device, so it is tested far less than LightCraft on the
desktop.

- Built with Xcode 27 and tested on **iPadOS 27** on an **iPad Air (M4)**, with raw files from a **Nikon D7100** (NEF).
  Other cameras and formats go through the same LightCraft engine but have not been tried on iOS.
- **Not done yet:** HEIC export (JPEG, PNG and TIFF work). The desktop-only parts of LightCraft (the MCP server, the
  control channel and the web build) are not part of the iPad app.
- Some text in the first-run tour still describes the desktop app, such as keyboard shortcuts.

Bug reports are welcome: open an issue and say which iPad, which iPadOS version and which camera's raw files. Feel free to fix it yourself if you know how.


## Support PhotoLight

PhotoLight is free to use. If you find the project useful and would like to support its continued development, voluntary contributions are appreciated.

**Zelle:** augustgisler@gmail.com

Contributions are entirely optional and do not unlock additional features. Thank you for supporting PhotoLight!

## Building

You need a Mac with **Xcode 27**, or just GitHub Actions: the workflow in
[`.github/workflows/ios-port.yml`](.github/workflows/ios-port.yml) builds the app on a `xcode-27` runner, so you do not
need a Mac of your own.

On a Mac:

```sh
rustup target add aarch64-apple-ios aarch64-apple-ios-sim
brew install xcodegen
xcodegen generate --spec ios/project.yml
open ios/PhotoLight.xcodeproj
```

The Xcode project is generated from [`ios/project.yml`](ios/project.yml) and builds the Rust crate in
[`apps/lightcraft-ios`](apps/lightcraft-ios) as a static library. For the day-to-day Rust checks, `cargo xtask ci --quick`
runs formatting, lints and the tests for the crates you changed (see [AGENTS.md](AGENTS.md)).

## How it works

Almost all of PhotoLight is Rust. The engine, raw decoder, develop pipeline, GPU renderer and the egui interface are
LightCraft's own crates, shared with the desktop app. The iPad app adds two small layers:

- [`apps/lightcraft-ios`](apps/lightcraft-ios) starts the egui app with winit and wgpu (Metal), keeps the library in the
  app's Documents folder, and connects the app to the Swift host.
- [`ios/PhotoLight`](ios/PhotoLight) is a thin Swift host for what only UIKit and PhotoKit can do: the Photos picker and
  drag and drop, saving exports to the Photos album, the native sliders over the panels, Apple Pencil hover and the
  safe area.

Crate layers and conventions are in [docs/architecture.md](docs/architecture.md); the rest of the repository is
LightCraft's, including its desktop apps, which this port does not change.

## Contributing

Rules for people and coding agents alike are in [AGENTS.md](AGENTS.md). Changes to shared LightCraft code should go to
[the upstream project](https://github.com/storytold/lightcraft) where they apply to the desktop app as well.

## License and credits

PhotoLight is dual-licensed under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option, like LightCraft.
Copyright (c) 2026 ArtCraft Team and the LightCraft contributors. Required notices are in [NOTICE](NOTICE), and every
bundled font, icon and image is listed with its author, source and license in
[assets/ATTRIBUTION.md](assets/ATTRIBUTION.md).

PhotoLight is built on [LightCraft](https://github.com/storytold/lightcraft) by the ArtCraft team and its contributors.
It is an independent port and is not an official ArtCraft product. The ArtCraft name, wordmark and logos in
[`docs/brand/`](docs/brand/) are trademarks of the ArtCraft Team and are not covered by this license; this README does
not use them.

The photographs in the screenshots are my own.
