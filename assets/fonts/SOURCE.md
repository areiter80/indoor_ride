# Fonts

Atkinson Hyperlegible Next and Atkinson Hyperlegible Mono, by the Braille Institute,
Applied Design Works, Elliott Scott, Megan Eiswerth and Letters From Sweden.
Copyright 2020-2024 The Atkinson Hyperlegible Next Project Authors. Licensed under the
SIL Open Font License 1.1 (`OFL.txt`), which has no Reserved Font Name for these fonts.

The app draws its text in them because they're made to be easy to tell apart at a
distance: I, l and 1, O and 0, and 5 and S look different.

## Where they came from

Downloaded on 2026-12-19 from Google Fonts' repository, github.com/google/fonts, branch
`main`:

| File there | SHA-256 |
|---|---|
| `ofl/atkinsonhyperlegiblenext/AtkinsonHyperlegibleNext[wght].ttf` | `5a455d1cfa099b601ab70751bb9673e8fe1854dc4500c80e1a220d0d75e31745` |
| `ofl/atkinsonhyperlegiblemono/AtkinsonHyperlegibleMono[wght].ttf` | `5ce8b1698d1ded7dff2178c1a3ad159470085a58ea239e8b2cb88f4fb4a6f646` |
| `ofl/atkinsonhyperlegiblenext/OFL.txt` | copied as `OFL.txt` |

## What was changed

Those are variable fonts. egui draws a variable font only at its default weight, and the
Mono's default is 200 (thin), so the files here are fixed-weight copies made with
fontTools 4.69.1:

```
fonttools varLib.instancer --update-name-table -o AtkinsonHyperlegibleNext-Regular.ttf 'AtkinsonHyperlegibleNext[wght].ttf' wght=400
fonttools varLib.instancer --update-name-table -o AtkinsonHyperlegibleMono-Regular.ttf 'AtkinsonHyperlegibleMono[wght].ttf' wght=400
fonttools varLib.instancer --update-name-table -o AtkinsonHyperlegibleMono-SemiBold.ttf 'AtkinsonHyperlegibleMono[wght].ttf' wght=600
```

The SemiBold copy is used only for the ride screen's big numbers. Nothing else was changed.
