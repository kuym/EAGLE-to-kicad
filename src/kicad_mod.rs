//! Convert an EAGLE `<package>` into a KiCad `.kicad_mod` footprint.
//!
//! KiCad footprint coordinates use a Y-DOWN axis whereas EAGLE is Y-UP, so
//! every Y is negated and every rotation angle flips sign.

use crate::eagle::*;
use crate::geom::{arc_midpoint, mm, rotate};

/// Escape a string for use inside an S-expression double-quoted token.
fn q(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            _ => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Map an EAGLE layer number to a KiCad graphic layer name. `None` = drop it.
fn layer(n: i32) -> Option<&'static str> {
    Some(match n {
        1 => "F.Cu",
        16 => "B.Cu",
        21 | 25 => "F.SilkS",
        22 | 26 => "B.SilkS",
        27 => "F.Fab",
        28 => "B.Fab",
        29 => "F.Mask",
        30 => "B.Mask",
        31 => "F.Paste",
        32 => "B.Paste",
        39 => "F.CrtYd",
        40 => "B.CrtYd",
        51 => "F.Fab",
        52 => "B.Fab",
        20 => "Edge.Cuts",
        46 => "Edge.Cuts",
        48 => "Dwgs.User",
        // tRestrict/bRestrict/vRestrict, keepout copper, glue, etc. — no useful analogue.
        41 | 42 | 43 | 35 | 36 => return None,
        _ => "Dwgs.User",
    })
}

/// Non-zero silkscreen/graphic line width (EAGLE allows 0 = "thinnest").
fn line_width(w: f64) -> f64 {
    if w <= 0.0 {
        0.12
    } else {
        w
    }
}

struct Writer {
    out: String,
}

impl Writer {
    fn line(&mut self, indent: usize, s: &str) {
        for _ in 0..indent {
            self.out.push_str("  ");
        }
        self.out.push_str(s);
        self.out.push('\n');
    }
}

/// Render a package to `.kicad_mod` text. `lib_name` is used only for the descr.
pub fn convert(pkg: &Package) -> String {
    let mut w = Writer { out: String::new() };
    w.line(0, &format!("(footprint {}", q(&pkg.name)));
    w.line(1, "(version 20221018)");
    w.line(1, "(generator eagle2kicad)");
    w.line(1, "(layer \"F.Cu\")");
    if !pkg.description.is_empty() {
        w.line(1, &format!("(descr {})", q(&strip_html(&pkg.description))));
    }

    // Reference / Value text: reuse EAGLE >NAME / >VALUE placeholder positions
    // if present, otherwise fall back to sensible defaults.
    let (ref_at, val_at) = placeholder_positions(pkg);
    emit_fp_text(&mut w, "reference", "REF**", ref_at, "F.SilkS");
    emit_fp_text(&mut w, "value", &pkg.name, val_at, "F.Fab");

    for wire in &pkg.wires {
        emit_wire(&mut w, wire);
    }
    for c in &pkg.circles {
        emit_circle(&mut w, c);
    }
    for r in &pkg.rectangles {
        emit_rect(&mut w, r);
    }
    for p in &pkg.polygons {
        emit_poly(&mut w, p);
    }
    for t in &pkg.texts {
        if t.placeholder().is_some() {
            continue; // already handled as reference/value
        }
        emit_user_text(&mut w, t);
    }
    for pad in &pkg.pads {
        emit_pad(&mut w, pad);
    }
    for smd in &pkg.smds {
        emit_smd(&mut w, smd);
    }
    for h in &pkg.holes {
        emit_hole(&mut w, h);
    }

    w.line(0, ")");
    w.out
}

/// Best-effort strip of EAGLE's mini-HTML in descriptions.
fn strip_html(s: &str) -> String {
    let mut out = String::new();
    let mut in_tag = false;
    for c in s.chars() {
        match c {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(c),
            _ => {}
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn placeholder_positions(pkg: &Package) -> ((f64, f64, f64), (f64, f64, f64)) {
    let mut refp = (0.0, 0.0, 0.0);
    let mut valp = (0.0, 0.0, 0.0);
    for t in &pkg.texts {
        match t.placeholder() {
            Some("NAME") => refp = (t.x, -t.y, -t.rot.angle),
            Some("VALUE") => valp = (t.x, -t.y, -t.rot.angle),
            _ => {}
        }
    }
    (refp, valp)
}

fn emit_fp_text(w: &mut Writer, kind: &str, text: &str, at: (f64, f64, f64), lyr: &str) {
    let at_str = if at.2 != 0.0 {
        format!("(at {} {} {})", mm(at.0), mm(at.1), mm(at.2))
    } else {
        format!("(at {} {})", mm(at.0), mm(at.1))
    };
    w.line(1, &format!("(fp_text {kind} {} {at_str}", q(text)));
    w.line(2, &format!("(layer {})", q(lyr)));
    w.line(2, "(effects (font (size 1 1) (thickness 0.15)))");
    w.line(1, ")");
}

fn emit_wire(w: &mut Writer, wire: &Wire) {
    let Some(lyr) = layer(wire.layer) else { return };
    let width = line_width(wire.width);
    let (x1, y1) = (wire.x1, -wire.y1);
    let (x2, y2) = (wire.x2, -wire.y2);
    if let Some(curve) = wire.curve {
        // Y is flipped, so the sweep direction inverts.
        let (mx, my) = arc_midpoint(x1, y1, x2, y2, -curve);
        w.line(1, "(fp_arc");
        w.line(2, &format!("(start {} {})", mm(x1), mm(y1)));
        w.line(2, &format!("(mid {} {})", mm(mx), mm(my)));
        w.line(2, &format!("(end {} {})", mm(x2), mm(y2)));
        w.line(2, &format!("(stroke (width {}) (type solid))", mm(width)));
        w.line(2, &format!("(layer {})", q(lyr)));
        w.line(1, ")");
    } else {
        w.line(1, "(fp_line");
        w.line(2, &format!("(start {} {})", mm(x1), mm(y1)));
        w.line(2, &format!("(end {} {})", mm(x2), mm(y2)));
        w.line(2, &format!("(stroke (width {}) (type solid))", mm(width)));
        w.line(2, &format!("(layer {})", q(lyr)));
        w.line(1, ")");
    }
}

fn emit_circle(w: &mut Writer, c: &Circle) {
    let Some(lyr) = layer(c.layer) else { return };
    let filled = c.width <= 0.0;
    let width = line_width(c.width);
    w.line(1, "(fp_circle");
    w.line(2, &format!("(center {} {})", mm(c.x), mm(-c.y)));
    w.line(2, &format!("(end {} {})", mm(c.x + c.radius), mm(-c.y)));
    w.line(2, &format!("(stroke (width {}) (type solid))", mm(width)));
    w.line(2, &format!("(fill {})", if filled { "solid" } else { "none" }));
    w.line(2, &format!("(layer {})", q(lyr)));
    w.line(1, ")");
}

fn emit_rect(w: &mut Writer, r: &Rectangle) {
    let Some(lyr) = layer(r.layer) else { return };
    // A rotated rectangle can't use fp_rect (axis-aligned only) -> emit a poly.
    if r.rot.angle != 0.0 || r.rot.mirror {
        let cx = (r.x1 + r.x2) / 2.0;
        let cy = (r.y1 + r.y2) / 2.0;
        let corners = [
            (r.x1, r.y1),
            (r.x2, r.y1),
            (r.x2, r.y2),
            (r.x1, r.y2),
        ];
        let pts: Vec<(f64, f64)> = corners
            .iter()
            .map(|&(x, y)| {
                let (rx, ry) = rotate(x - cx, y - cy, r.rot.angle);
                (cx + rx, cy + ry)
            })
            .collect();
        emit_poly_pts(w, &pts, 0.0, lyr, true);
        return;
    }
    w.line(1, "(fp_rect");
    w.line(2, &format!("(start {} {})", mm(r.x1), mm(-r.y1)));
    w.line(2, &format!("(end {} {})", mm(r.x2), mm(-r.y2)));
    w.line(2, "(stroke (width 0.05) (type solid))");
    w.line(2, "(fill solid)");
    w.line(2, &format!("(layer {})", q(lyr)));
    w.line(1, ")");
}

fn emit_poly(w: &mut Writer, p: &Polygon) {
    let Some(lyr) = layer(p.layer) else { return };
    emit_poly_pts(w, &p.vertices, p.width, lyr, true);
}

fn emit_poly_pts(w: &mut Writer, pts: &[(f64, f64)], width: f64, lyr: &str, fill: bool) {
    if pts.is_empty() {
        return;
    }
    w.line(1, "(fp_poly");
    let mut pts_line = String::from("(pts");
    for &(x, y) in pts {
        pts_line.push_str(&format!(" (xy {} {})", mm(x), mm(-y)));
    }
    pts_line.push(')');
    w.line(2, &pts_line);
    w.line(2, &format!("(stroke (width {}) (type solid))", mm(line_width(width))));
    w.line(2, &format!("(fill {})", if fill { "solid" } else { "none" }));
    w.line(2, &format!("(layer {})", q(lyr)));
    w.line(1, ")");
}

fn emit_user_text(w: &mut Writer, t: &Text) {
    let Some(lyr) = layer(t.layer) else { return };
    let size = if t.size > 0.0 { t.size } else { 1.0 };
    let angle = -t.rot.angle;
    let at = if angle != 0.0 {
        format!("(at {} {} {})", mm(t.x), mm(-t.y), mm(angle))
    } else {
        format!("(at {} {})", mm(t.x), mm(-t.y))
    };
    w.line(1, &format!("(fp_text user {} {at}", q(&t.content)));
    w.line(2, &format!("(layer {})", q(lyr)));
    let thickness = t.ratio.map(|r| size * r / 100.0).unwrap_or(size * 0.15);
    w.line(
        2,
        &format!(
            "(effects (font (size {} {}) (thickness {})))",
            mm(size),
            mm(size),
            mm(thickness)
        ),
    );
    w.line(1, ")");
}

fn emit_smd(w: &mut Writer, smd: &Smd) {
    let (cu, paste, mask) = if smd.layer == 16 {
        ("B.Cu", "B.Paste", "B.Mask")
    } else {
        ("F.Cu", "F.Paste", "F.Mask")
    };
    let mut layers = vec![cu];
    if smd.paste_wanted() {
        layers.push(paste);
    }
    if smd.mask_wanted() {
        layers.push(mask);
    }
    let layer_toks: Vec<String> = layers.iter().map(|l| q(l)).collect();
    let angle = -smd.rot.angle;
    let at = if angle != 0.0 {
        format!("(at {} {} {})", mm(smd.x), mm(-smd.y), mm(angle))
    } else {
        format!("(at {} {})", mm(smd.x), mm(-smd.y))
    };
    let (shape, extra) = if smd.roundness > 0.0 {
        let r = (smd.roundness / 200.0).clamp(0.0, 0.5);
        ("roundrect", format!(" (roundrect_rratio {})", mm(r)))
    } else {
        ("rect", String::new())
    };
    w.line(1, &format!("(pad {} smd {shape} {at}", q(&smd.name)));
    w.line(2, &format!("(size {} {})", mm(smd.dx), mm(smd.dy)));
    w.line(2, &format!("(layers {}){extra}", layer_toks.join(" ")));
    w.line(1, ")");
}

fn emit_pad(w: &mut Writer, pad: &Pad) {
    // EAGLE auto-diameter: fall back to drill plus a nominal annular ring.
    let dia = pad.diameter.filter(|d| *d > 0.0).unwrap_or(pad.drill + 0.5);
    let (shape, size_x, size_y) = match pad.shape.as_str() {
        "square" => ("rect", dia, dia),
        "octagon" => ("rect", dia, dia), // KiCad has no octagon; rect is closest
        "long" => ("oval", dia * 2.0, dia),
        "offset" => ("oval", dia * 2.0, dia),
        _ => ("circle", dia, dia), // "round" and default
    };
    let angle = -pad.rot.angle;
    let at = if angle != 0.0 {
        format!("(at {} {} {})", mm(pad.x), mm(-pad.y), mm(angle))
    } else {
        format!("(at {} {})", mm(pad.x), mm(-pad.y))
    };
    w.line(1, &format!("(pad {} thru_hole {shape} {at}", q(&pad.name)));
    w.line(2, &format!("(size {} {})", mm(size_x), mm(size_y)));
    w.line(2, &format!("(drill {})", mm(pad.drill)));
    w.line(2, "(layers \"*.Cu\" \"*.Mask\")");
    w.line(1, ")");
}

fn emit_hole(w: &mut Writer, h: &Hole) {
    w.line(1, "(pad \"\" np_thru_hole circle");
    w.line(2, &format!("(at {} {})", mm(h.x), mm(-h.y)));
    w.line(2, &format!("(size {} {})", mm(h.drill), mm(h.drill)));
    w.line(2, &format!("(drill {})", mm(h.drill)));
    w.line(2, "(layers \"*.Cu\" \"*.Mask\")");
    w.line(1, ")");
}

impl Smd {
    fn paste_wanted(&self) -> bool {
        self.cream
    }
    fn mask_wanted(&self) -> bool {
        self.stop
    }
}
