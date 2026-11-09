# Bundled fonts

IBM Plex, licensed under the SIL Open Font License 1.1 (`OFL.txt`; identical
for all three families). woff2 files are the `fonts/complete/woff2` builds from
these IBM/plex release tags:

| Family                  | Tag                              | Weights            |
| ----------------------- | -------------------------------- | ------------------ |
| IBM Plex Sans Condensed | `@ibm/plex-sans-condensed@2.0.0` | 400, 500, 600, 700 |
| IBM Plex Mono           | `@ibm/plex-mono@2.5.0`           | 400, 500, 600, 700 |
| IBM Plex Serif          | `@ibm/plex-serif@2.0.0`          | 400, 500, 600      |

They are declared in `src/fonts.css` and exposed as `--font-display`,
`--font-mono` and `--font-serif`.
