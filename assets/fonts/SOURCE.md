# Bundled fonts

| File | Family | Weight |
|---|---|---|
| `AtkinsonHyperlegibleNext-Regular.ttf` | Atkinson Hyperlegible Next | 400 |
| `AtkinsonHyperlegibleMono-Regular.ttf` | Atkinson Hyperlegible Mono | 400 |
| `AtkinsonHyperlegibleMono-SemiBold.ttf` | Atkinson Hyperlegible Mono | 600 |

Designed by the Braille Institute with Applied Design Works, Elliott Scott, Megan
Eiswerth and Letters From Sweden. Licensed under the SIL Open Font License 1.1, with no
Reserved Font Name: see `OFL-AtkinsonHyperlegibleNext.txt` and
`OFL-AtkinsonHyperlegibleMono.txt`.

## Where they came from

Downloaded on 2026-12-19 from the Google Fonts repository (`main` branch):

- <https://github.com/google/fonts/blob/main/ofl/atkinsonhyperlegiblenext/AtkinsonHyperlegibleNext%5Bwght%5D.ttf>
  (SHA-256 `5a455d1cfa099b601ab70751bb9673e8fe1854dc4500c80e1a220d0d75e31745`)
- <https://github.com/google/fonts/blob/main/ofl/atkinsonhyperlegiblemono/AtkinsonHyperlegibleMono%5Bwght%5D.ttf>
  (SHA-256 `5ce8b1698d1ded7dff2178c1a3ad159470085a58ea239e8b2cb88f4fb4a6f646`)

## How they were made

Those are variable fonts. egui draws a variable font at its default weight, and the
Mono's default is 200 (thin), so fixed instances were cut with fontTools:

```
fonttools varLib.instancer "AtkinsonHyperlegibleNext[wght].ttf" wght=400 --update-name-table -o AtkinsonHyperlegibleNext-Regular.ttf
fonttools varLib.instancer "AtkinsonHyperlegibleMono[wght].ttf" wght=400 --update-name-table -o AtkinsonHyperlegibleMono-Regular.ttf
fonttools varLib.instancer "AtkinsonHyperlegibleMono[wght].ttf" wght=600 --update-name-table -o AtkinsonHyperlegibleMono-SemiBold.ttf
```
