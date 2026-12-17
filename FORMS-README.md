# PdfCraft Forms

This is [PdfCraft](https://github.com/storytold/pdfcraft) (MIT OR Apache-2.0) with one addition: a
**field format bar** for filling in PDF forms. It has its own name and a blue icon, so it installs
next to PdfCraft without replacing it.

## What the format bar does

Click into any form field (a text box, drop-down or list). A small bar appears under the field:

| Control | What it does |
| --- | --- |
| Font menu | Helvetica, Times Roman or Courier |
| A− / size / A+ | Smaller, exact size in points, bigger |
| Auto | Size the text to fit the field |
| Colour menu | Black, dark grey, dark blue, blue, red, green |
| Align buttons | Left, centre, right |
| Multi-line | Let a text field wrap onto several lines |
| Arrow buttons | Move the field left, up, down or right by the step |
| W− W+ H− H+ | Make the field narrower, wider, shorter or taller (the top-left corner stays) |
| Step menu | How far one press moves or resizes: 0.25, 0.5, 1, 2 or 5 points |
| Same on page | Give every other text field on this page this font, size and colour |
| Same everywhere | The same for every text field in the document |
| Drag… | Opens Prepare a form with this field selected, to move and resize it with the mouse |
| More… | Opens Field Properties (borders, fill, format, validation and more) |
| × | Closes the bar for this field |

Every change is one undo step (Cmd+Z), and it is saved into the PDF itself, so other PDF apps show
it too. The bar keeps showing after you finish typing, so you can format a field after filling it.
Click an empty part of the page to close it.

## Install (Mac)

1. Open the repository's **Releases** page and download the .dmg for your Mac:
   `PdfCraft-Forms-AppleSilicon.dmg` (M1 to M4 chips) or `PdfCraft-Forms-Intel.dmg`.
   Not sure? Apple menu > About This Mac: "Chip: Apple M…" means Apple silicon.
2. Double-click the .dmg. Drag **PdfCraft Forms** onto the **Applications** shortcut.
3. The first time only: in Applications, **right-click** PdfCraft Forms > **Open** > **Open**.
   The app is not notarized by Apple, so a plain double-click shows a warning the first time.
   If macOS still blocks it: System Settings > Privacy & Security > scroll down > **Open Anyway**.
4. Eject the "PdfCraft Forms" disk in Finder's sidebar. You can delete the .dmg.

To open a PDF with it: right-click the PDF > Open With > PdfCraft Forms.

## Uninstall

1. Quit PdfCraft Forms (Cmd+Q).
2. In Finder > Applications, drag **PdfCraft Forms** to the Trash, then empty the Trash.

Your settings are shared with PdfCraft, so they stay for PdfCraft. Your PDFs are never touched.

## Build it yourself on a Mac

```bash
bash build-mac.sh          # for this Mac; or: bash build-mac.sh x86_64 / aarch64
```

The script installs Rust if needed and writes `PdfCraft-Forms-<chip>.dmg` in this folder.
GitHub builds both .dmg files on every push to `main` (`.github/workflows/build-mac.yml`).

## What changed from PdfCraft

- `crates/ui-egui/src/tools/forms_ui/format_bar.rs`: the format bar (new).
- `crates/ui-egui/src/tools/forms_ui.rs`, `crates/ui-egui/src/canvas.rs`: show the bar while filling
  in fields, and open Field Properties or Prepare a form from it.
- `assets/app-icon/pdfcraft-forms*`: the blue icon; `apps/pdfcraft/src/main.rs` and
  `crates/ui-egui/src/lib.rs` use it.
- `build-mac.sh`, `.github/workflows/build-mac.yml`: Mac build and disk image.
- PdfCraft's own CI workflows are left out of this repository.
