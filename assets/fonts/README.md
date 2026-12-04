# Bundled fonts

The desktop client never looks up a font on the host filesystem. All faces are
embedded in the binaries at build time.

## GPUI desktop client (`cdm-gui`)

- Inter Regular (400), Medium (500), and SemiBold (600), used for all interface
  text. Bundling the three weights avoids synthesizing medium/semibold from the
  regular and bold faces.
- JetBrains Mono Regular (400) and Medium (500), used for aligned numeric data.
- Embedded with `include_bytes!` from `cdm-gui/src/ui/mod.rs`.

Inter is copyright the Inter Project Authors and JetBrains Mono is copyright
the JetBrains Mono Project Authors. Both are licensed under the SIL Open Font
License 1.1; see `LICENSE-Inter.txt` and `LICENSE-JetBrainsMono.txt`.

## Browser confirmation popup (C)

- Liberation Sans Regular and Bold, embedded by `cmake/EmbedFont.cmake`.
- Licensed under the SIL Open Font License 1.1; see `LICENSE`.
