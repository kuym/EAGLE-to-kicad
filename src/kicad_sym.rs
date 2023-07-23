//! Convert EAGLE `<deviceset>` + `<symbol>` + `<connect>` data into a KiCad
//! `.kicad_sym` symbol library.
//!
//! EAGLE keeps symbol geometry (pin *names*) separate from the device's
//! pin->pad mapping. KiCad merges them: every symbol pin carries both a name
//! and a number. So we emit one KiCad symbol per EAGLE *device* variant, with
//! one KiCad *unit* per EAGLE gate, and pull each pin's number from the
//! matching `<connect>`. Symbol coordinates are Y-up in both tools (no flip).

use crate::eagle::*;
use crate::geom::{mm, rotate};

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

/// Sanitise a name for use as a KiCad identifier (`:` is reserved for the
/// library nickname; a few characters are illegal in filenames too).
pub fn sanitize(name: &str) -> String {
    name.chars()
        .map(|c| match c {
            ':' | '/' | '\\' | '"' | '*' | '?' | '<' | '>' | '|' => '_',
            c if (c as u32) < 0x20 => '_',
            c => c,
        })
        .collect()
}

/// Convert EAGLE overline markup (`!TEXT!`) into KiCad's `~{TEXT}`.
/// A lone trailing `!` toggles overline to end-of-string; `!!` is a literal `!`.
fn convert_overline(name: &str) -> String {
    let chars: Vec<char> = name.chars().collect();
    let mut out = String::new();
    let mut overline = false;
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '!' {
            if i + 1 < chars.len() && chars[i + 1] == '!' {
                out.push('!'); // escaped literal
                i += 2;
                continue;
            }
            if overline {
                out.push('}');
                overline = false;
            } else {
                out.push_str("~{");
                overline = true;
            }
            i += 1;
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    if overline {
        out.push('}');
    }
    out
}

fn pin_length(length: &str) -> f64 {
    match length {
        "point" => 0.0,
        "short" => 2.54,
        "middle" => 5.08,
        "long" => 7.62,
        _ => 2.54,
    }
}

fn electrical_type(direction: &str) -> &'static str {
    match direction {
        "in" => "input",
        "out" => "output",
        "io" => "bidirectional",
        "oc" => "open_collector",
        "hiz" => "tri_state",
        "pas" => "passive",
        "pwr" => "power_in",
        "sup" => "power_in",
        "nc" => "no_connect",
        _ => "unspecified",
    }
}

fn graphic_style(function: &str) -> &'static str {
    match function {
        "dot" => "inverted",
        "clk" => "clock",
        "dotclk" => "inverted_clock",
        _ => "line",
    }
}

/// Snap an arbitrary angle to the nearest 0/90/180/270 KiCad allows for pins.
fn snap_angle(a: f64) -> i32 {
    let mut a = a % 360.0;
    if a < 0.0 {
        a += 360.0;
    }
    (((a / 90.0).round() as i32) * 90) % 360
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

fn stroke(width: f64) -> String {
    format!("(stroke (width {}) (type default))", mm(width.max(0.0)))
}

/// The KiCad symbol name for a given deviceset/device variant.
fn symbol_name(ds: &DeviceSet, dev: &Device) -> String {
    if ds.devices.len() == 1 && dev.name.is_empty() {
        sanitize(&ds.name)
    } else {
        sanitize(&format!("{}{}", ds.name, dev.name))
    }
}

/// Convert the whole library's devicesets into one `.kicad_sym` document.
pub fn convert_library(lib: &Library, lib_name: &str) -> String {
    let mut w = Writer { out: String::new() };
    w.line(0, "(kicad_symbol_lib");
    w.line(1, "(version 20211014)");
    w.line(1, "(generator eagle2kicad)");

    for ds in &lib.devicesets {
        for dev in &ds.devices {
            emit_symbol(&mut w, lib, lib_name, ds, dev);
        }
    }

    w.line(0, ")");
    w.out
}

fn emit_symbol(w: &mut Writer, lib: &Library, lib_name: &str, ds: &DeviceSet, dev: &Device) {
    let name = symbol_name(ds, dev);
    let reference = if ds.prefix.is_empty() { "U" } else { &ds.prefix };
    let connects = connect_map(dev);

    // Find placeholder positions from the first gate's symbol (if any).
    let (ref_pos, val_pos) = ds
        .gates
        .first()
        .and_then(|g| lib.symbol(&g.symbol))
        .map(placeholder_positions)
        .unwrap_or(((0.0, 1.27), (0.0, -1.27)));

    w.line(1, &format!("(symbol {}", q(&name)));
    w.line(2, "(in_bom yes)");
    w.line(2, "(on_board yes)");

    // --- Properties (ids 0..3 are the mandatory system fields, in order) ---
    emit_property(w, 0, "Reference", reference, ref_pos, false);
    emit_property(w, 1, "Value", &name, val_pos, false);
    let footprint = dev
        .package
        .as_ref()
        .map(|p| format!("{}:{}", lib_name, sanitize(p)))
        .unwrap_or_default();
    emit_property(w, 2, "Footprint", &footprint, (0.0, 0.0), true);
    emit_property(w, 3, "Datasheet", "", (0.0, 0.0), true);
    let mut id = 4;
    if !ds.description.is_empty() {
        emit_property(w, id, "Description", &strip_html(&ds.description), (0.0, 0.0), true);
        id += 1;
    }
    // Footprint filter: every package this deviceset can use.
    let mut filters: Vec<String> = ds
        .devices
        .iter()
        .filter_map(|d| d.package.as_ref())
        .map(|p| sanitize(p))
        .collect();
    filters.dedup();
    if !filters.is_empty() {
        emit_property(w, id, "ki_fp_filters", &filters.join(" "), (0.0, 0.0), true);
    }

    // --- Units (one per gate) ---
    for (idx, gate) in ds.gates.iter().enumerate() {
        let Some(sym) = lib.symbol(&gate.symbol) else {
            continue;
        };
        let unit = idx + 1;
        w.line(2, &format!("(symbol {}", q(&format!("{name}_{unit}_1"))));
        emit_symbol_graphics(w, sym);
        for pin in &sym.pins {
            let pad = connects
                .get(&(gate.name.clone(), pin.name.clone()))
                .cloned()
                .unwrap_or_else(|| pin.name.clone());
            emit_pin(w, pin, &pad);
        }
        w.line(2, ")");
    }

    w.line(1, ")");
}

fn placeholder_positions(sym: &Symbol) -> ((f64, f64), (f64, f64)) {
    let mut refp = (0.0, 1.27);
    let mut valp = (0.0, -1.27);
    for t in &sym.texts {
        match t.placeholder() {
            Some("NAME") => refp = (t.x, t.y),
            Some("VALUE") => valp = (t.x, t.y),
            _ => {}
        }
    }
    (refp, valp)
}

fn emit_property(w: &mut Writer, id: u32, key: &str, value: &str, at: (f64, f64), hide: bool) {
    w.line(
        2,
        &format!("(property {} {} (id {id}) (at {} {} 0)", q(key), q(value), mm(at.0), mm(at.1)),
    );
    if hide {
        w.line(3, "(effects (font (size 1.27 1.27)) hide)");
    } else {
        w.line(3, "(effects (font (size 1.27 1.27)))");
    }
    w.line(2, ")");
}

fn emit_pin(w: &mut Writer, pin: &Pin, pad: &str) {
    let etype = electrical_type(&pin.direction);
    let style = graphic_style(&pin.function);
    let angle = snap_angle(pin.rot.angle);
    let length = pin_length(&pin.length);
    let name = convert_overline(&pin.name);
    // EAGLE "visible": off = hide both, pad = hide name, pin = hide number.
    let hide_name = matches!(pin.visible.as_str(), "off" | "pad");
    let hide_number = matches!(pin.visible.as_str(), "off" | "pin");

    w.line(
        3,
        &format!("(pin {etype} {style} (at {} {} {angle}) (length {})", mm(pin.x), mm(pin.y), mm(length)),
    );
    let name_eff = if hide_name {
        "(effects (font (size 1.27 1.27)) hide)"
    } else {
        "(effects (font (size 1.27 1.27)))"
    };
    let num_eff = if hide_number {
        "(effects (font (size 1.27 1.27)) hide)"
    } else {
        "(effects (font (size 1.27 1.27)))"
    };
    w.line(4, &format!("(name {} {name_eff})", q(&name)));
    w.line(4, &format!("(number {} {num_eff})", q(pad)));
    w.line(3, ")");
}

fn emit_symbol_graphics(w: &mut Writer, sym: &Symbol) {
    for wire in &sym.wires {
        if let Some(curve) = wire.curve {
            let (mx, my) = crate::geom::arc_midpoint(wire.x1, wire.y1, wire.x2, wire.y2, curve);
            w.line(3, "(arc");
            w.line(4, &format!("(start {} {})", mm(wire.x1), mm(wire.y1)));
            w.line(4, &format!("(mid {} {})", mm(mx), mm(my)));
            w.line(4, &format!("(end {} {})", mm(wire.x2), mm(wire.y2)));
            w.line(4, &stroke(wire.width));
            w.line(4, "(fill (type none))");
            w.line(3, ")");
        } else {
            w.line(3, "(polyline");
            w.line(
                4,
                &format!(
                    "(pts (xy {} {}) (xy {} {}))",
                    mm(wire.x1),
                    mm(wire.y1),
                    mm(wire.x2),
                    mm(wire.y2)
                ),
            );
            w.line(4, &stroke(wire.width));
            w.line(4, "(fill (type none))");
            w.line(3, ")");
        }
    }
    for c in &sym.circles {
        let filled = c.width <= 0.0;
        w.line(3, "(circle");
        w.line(4, &format!("(center {} {})", mm(c.x), mm(c.y)));
        w.line(4, &format!("(radius {})", mm(c.radius)));
        w.line(4, &stroke(c.width));
        w.line(4, &format!("(fill (type {}))", if filled { "outline" } else { "none" }));
        w.line(3, ")");
    }
    for r in &sym.rectangles {
        if r.rot.angle != 0.0 || r.rot.mirror {
            // Rotated: emit as closed polyline.
            let cx = (r.x1 + r.x2) / 2.0;
            let cy = (r.y1 + r.y2) / 2.0;
            let corners = [(r.x1, r.y1), (r.x2, r.y1), (r.x2, r.y2), (r.x1, r.y2), (r.x1, r.y1)];
            let mut pts = String::from("(pts");
            for &(x, y) in &corners {
                let (rx, ry) = rotate(x - cx, y - cy, r.rot.angle);
                pts.push_str(&format!(" (xy {} {})", mm(cx + rx), mm(cy + ry)));
            }
            pts.push(')');
            w.line(3, "(polyline");
            w.line(4, &pts);
            w.line(4, &stroke(0.0));
            w.line(4, "(fill (type outline))");
            w.line(3, ")");
        } else {
            w.line(3, "(rectangle");
            w.line(4, &format!("(start {} {})", mm(r.x1), mm(r.y1)));
            w.line(4, &format!("(end {} {})", mm(r.x2), mm(r.y2)));
            w.line(4, &stroke(0.0));
            w.line(4, "(fill (type outline))");
            w.line(3, ")");
        }
    }
    for p in &sym.polygons {
        if p.vertices.is_empty() {
            continue;
        }
        let mut pts = String::from("(pts");
        for &(x, y) in &p.vertices {
            pts.push_str(&format!(" (xy {} {})", mm(x), mm(y)));
        }
        // close the loop
        let (fx, fy) = p.vertices[0];
        pts.push_str(&format!(" (xy {} {})", mm(fx), mm(fy)));
        pts.push(')');
        w.line(3, "(polyline");
        w.line(4, &pts);
        w.line(4, &stroke(p.width));
        w.line(4, "(fill (type outline))");
        w.line(3, ")");
    }
    for t in &sym.texts {
        if t.placeholder().is_some() {
            continue;
        }
        let size = if t.size > 0.0 { t.size } else { 1.27 };
        w.line(3, &format!("(text {} (at {} {} {})", q(&t.content), mm(t.x), mm(t.y), snap_angle(t.rot.angle)));
        w.line(4, &format!("(effects (font (size {} {})))", mm(size), mm(size)));
        w.line(3, ")");
    }
}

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
