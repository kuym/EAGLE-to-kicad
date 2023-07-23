# eagle2kicad

A command-line utility, written in Rust, that converts an Autodesk (formerly
CadSoft) **EAGLE** parts library (`.lbr`) into an equivalent **KiCad** parts
library — a symbol library plus a footprint library.  I built this because
Autodesk just announced that they are going to end-of-life EAGLE in June of
2026, and I have a lot of symbols and footprints that I have developed over
the years which need to be brought over.  THen I need to learn how to
productively use KiCad as well as I can use EAGLE (womp, womp :-/)

## What it exports

Given the input `Foo.lbr`, it writes these files into the output directory:

```
Foo.kicad_sym          # symbol library  (all devices)
Foo.pretty/            # footprint library (a KiCad ".pretty" folder)
  PACKAGE-A.kicad_mod
  PACKAGE-B.kicad_mod
  ...
```

Both are the modern S-expression formats read by KiCad 6 and later.

## Usage

```
eagle2kicad <input.lbr> [-o <out_dir>] [--lib-name NAME] [--force]
```

| flag | meaning |
|------|---------|
| `-o, --out <dir>`   | output directory (created if needed; default `.`) |
| `--lib-name <NAME>` | library nickname used in symbol->footprint links and file names (default: input file stem) |
| `-f, --force`       | overwrite existing output files |

The input may be plain XML **or** gzip-compressed (`.lbr` or `.lbr.gz`); gzip is
detected automatically.  I gzip backups of my EAGLE libraries (because... EAGLE
lol) and you might find this helpful too.

```sh
cargo build --release
./target/release/eagle2kicad ~/yourLibrary.lbr -o out --lib-name yourLibrary
```

Then in KiCad, add `out/yourLibrary.kicad_sym` (Preferences > Manage Symbol
Libraries) and `out/yourLibrary.pretty` (Manage Footprint Libraries). The symbols
already point at `yourLibrary:<package>`, so give the footprint library the nickname
`yourLibrary` for the links to resolve.

## How the mapping works

EAGLE and KiCad model parts differently, so the conversion is more than a
syntax swap:

* **EAGLE `<package>` -> KiCad footprint** (`.kicad_mod`). EAGLE's Y axis points
  up, KiCad's footprint axis points down, so every Y and every rotation angle is
  negated. `smd`->SMD pad (`roundness`->round-rect), `pad`->through-hole pad,
  `hole`->NPTH, `wire`(+`curve`)->line/arc, `rectangle`/`polygon`->poly,
  `circle`->circle. EAGLE layers are mapped to KiCad layers (tPlace->F.SilkS,
  tDocu->F.Fab, tKeepout->F.CrtYd and so on).

* **EAGLE `<deviceset>` + `<symbol>` + `<connect>` -> KiCad symbol**
  (`.kicad_sym`). I realized that EAGLE keeps a symbol's *pin names* separate
  from a device's *pin-to-pad* mapping. However, KiCad stores both on each pin.
  So this utility oputputs one KiCad symbol **for every EAGLE device variant**,
  and accordingly one KiCad unit per gate, then fills in each pin's number from
  the matching `<connect>` entity. Pin electrical types and shapes (e.g.
  `dot`->inverted, `clk`->clock), overline names (`!RESET` -> `~{RESET}`),
  reference prefixes and footprint filters are carried across. Symbol
  coordinates are Y-up in both tools, so those are copied directly.

## Known limitations

These are cosmetic issues so I figured they're acceptable.  I never use `octogon`
pads and rarely if ever use `long` or `offset` ones, so it didn't affect my
migration.

* EAGLE `octagon` pads become rectangles (KiCad has no octagon primitive), and
  `long`/`offset` pads become ovals (sizes approximated).
* Non-orthogonal pin rotations are snapped to the nearest 90° (KiCad only allows
  0/90/180/270º for symbol pins).
* EAGLE's mini-HTML in `<description>` text is flattened to plain text.  I never
  used this anyway so I didn't miss it.
* Restrict/keepout-copper/glue graphic layers with no KiCad analog are dropped.

## License

MIT
