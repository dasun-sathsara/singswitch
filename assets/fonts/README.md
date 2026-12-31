# Bundled typefaces

The interface uses Studio Feixen Standard when it is staged locally, with a bundled Geist
fallback. Geist Mono is always bundled for values, identifiers, logs, and paths.

- `FeixenStandard-*.ttf` (Regular, Bold): Studio Feixen Standard, the licensed interface cut
  from the Rust app. These files are proprietary and gitignored. `scripts/stage-fonts.sh`
  copies them into `assets/fonts/` from `~/Home/config/personal/custom-fonts/release/standard/ttf`
  when present; the bundle embeds them in `Contents/Resources/fonts`.
- `Geist-*.ttf`: Geist Sans, proportional, family `Geist`. The fallback interface face used
  when the Feixen files are absent.
- `GeistMono-*.ttf`: Geist Mono, fixed width, family `Geist Mono`. Used for values, identifiers,
  logs, and paths, where digits and addresses must line up under each other.

The Geist families are under the SIL Open Font License 1.1, from
[vercel/geist-font](https://github.com/vercel/geist-font) v1.9.2, with Regular 400, Medium 500,
and Bold 700.

Studio Feixen Standard ships only Regular and Bold. `Faces.feixen()` maps both body text and
emphasis onto those two weight slots; Geist uses Medium as its emphasis weight. The app
registers the faces at launch from `Contents/Resources/fonts` (or `SINGSWITCH_FONTS_DIR`).
If the files are missing, text falls back to the platform UI face.
