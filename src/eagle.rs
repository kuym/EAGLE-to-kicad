//! Data model and parser for Autodesk/CadSoft EAGLE `.lbr` library files.
//!
//! EAGLE libraries are XML (`eagle.dtd`). The elements we care about live under
//! `<drawing><library>` in three sections: `<packages>` (footprints),
//! `<symbols>` (schematic symbols) and `<devicesets>` (which bind symbols to
//! packages and map pins to pads). All coordinates are in millimetres.

use roxmltree::{Document, Node, ParsingOptions};
use std::collections::BTreeMap;

/// A parsed rotation/mirror specifier, e.g. `R90`, `MR180`, `SR0`.
#[derive(Clone, Copy, Debug, Default)]
pub struct Rot {
    pub angle: f64,
    pub mirror: bool,
    pub spin: bool,
}

impl Rot {
    /// Parse an EAGLE rotation string such as `"R90"`, `"MR0"`, `"SR270"`.
    pub fn parse(s: &str) -> Rot {
        let mut rot = Rot::default();
        let mut rest = s;
        loop {
            if let Some(r) = rest.strip_prefix('M') {
                rot.mirror = true;
                rest = r;
            } else if let Some(r) = rest.strip_prefix('S') {
                rot.spin = true;
                rest = r;
            } else {
                break;
            }
        }
        let rest = rest.strip_prefix('R').unwrap_or(rest);
        rot.angle = rest.parse().unwrap_or(0.0);
        rot
    }
}

// ---------------------------------------------------------------------------
// Shared graphic primitives (used by both packages and symbols)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct Wire {
    pub x1: f64,
    pub y1: f64,
    pub x2: f64,
    pub y2: f64,
    pub width: f64,
    pub layer: i32,
    /// Included angle in degrees when the wire is an arc; `None` for a segment.
    pub curve: Option<f64>,
}

#[derive(Clone, Debug)]
pub struct Circle {
    pub x: f64,
    pub y: f64,
    pub radius: f64,
    pub width: f64,
    pub layer: i32,
}

#[derive(Clone, Debug)]
pub struct Rectangle {
    pub x1: f64,
    pub y1: f64,
    pub x2: f64,
    pub y2: f64,
    pub layer: i32,
    pub rot: Rot,
}

#[derive(Clone, Debug)]
pub struct Polygon {
    pub width: f64,
    pub layer: i32,
    pub vertices: Vec<(f64, f64)>,
}

#[derive(Clone, Debug)]
pub struct Text {
    pub x: f64,
    pub y: f64,
    pub size: f64,
    pub layer: i32,
    pub rot: Rot,
    pub ratio: Option<f64>,
    pub content: String,
}

impl Text {
    /// EAGLE placeholder texts `>NAME` / `>VALUE` (case-insensitive).
    pub fn placeholder(&self) -> Option<&'static str> {
        match self.content.trim().to_ascii_uppercase().as_str() {
            ">NAME" => Some("NAME"),
            ">VALUE" => Some("VALUE"),
            _ => None,
        }
    }
}

// ---------------------------------------------------------------------------
// Package (footprint) elements
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct Pad {
    pub name: String,
    pub x: f64,
    pub y: f64,
    pub drill: f64,
    pub diameter: Option<f64>,
    pub shape: String, // round | square | octagon | long | offset
    pub rot: Rot,
}

#[derive(Clone, Debug)]
pub struct Smd {
    pub name: String,
    pub x: f64,
    pub y: f64,
    pub dx: f64,
    pub dy: f64,
    pub layer: i32,
    pub roundness: f64, // 0..100 percent
    pub rot: Rot,
    pub stop: bool,
    pub cream: bool,
}

#[derive(Clone, Debug)]
pub struct Hole {
    pub x: f64,
    pub y: f64,
    pub drill: f64,
}

#[derive(Clone, Debug, Default)]
pub struct Package {
    pub name: String,
    pub description: String,
    pub wires: Vec<Wire>,
    pub circles: Vec<Circle>,
    pub rectangles: Vec<Rectangle>,
    pub polygons: Vec<Polygon>,
    pub texts: Vec<Text>,
    pub pads: Vec<Pad>,
    pub smds: Vec<Smd>,
    pub holes: Vec<Hole>,
}

// ---------------------------------------------------------------------------
// Symbol elements
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct Pin {
    pub name: String,
    pub x: f64,
    pub y: f64,
    pub length: String,    // point | short | middle | long
    pub rot: Rot,
    pub visible: String,   // off | pad | pin | both
    pub direction: String, // in | out | io | oc | hiz | pas | pwr | sup | nc
    pub function: String,  // none | dot | clk | dotclk
}

#[derive(Clone, Debug, Default)]
pub struct Symbol {
    pub name: String,
    pub wires: Vec<Wire>,
    pub circles: Vec<Circle>,
    pub rectangles: Vec<Rectangle>,
    pub polygons: Vec<Polygon>,
    pub texts: Vec<Text>,
    pub pins: Vec<Pin>,
}

// ---------------------------------------------------------------------------
// Deviceset (binds symbols <-> packages, maps pin -> pad)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct Gate {
    pub name: String,
    pub symbol: String,
    /// Placement of the gate within the deviceset preview. Parsed for
    /// completeness; KiCad lays out units independently so it is not emitted.
    #[allow(dead_code)]
    pub x: f64,
    #[allow(dead_code)]
    pub y: f64,
}

#[derive(Clone, Debug)]
pub struct Connect {
    pub gate: String,
    pub pin: String,
    pub pad: String,
}

#[derive(Clone, Debug)]
pub struct Device {
    pub name: String,
    pub package: Option<String>,
    pub connects: Vec<Connect>,
}

#[derive(Clone, Debug, Default)]
pub struct DeviceSet {
    pub name: String,
    pub prefix: String,
    pub description: String,
    pub gates: Vec<Gate>,
    pub devices: Vec<Device>,
}

#[derive(Debug, Default)]
pub struct Library {
    pub packages: Vec<Package>,
    pub symbols: Vec<Symbol>,
    pub devicesets: Vec<DeviceSet>,
}

impl Library {
    pub fn symbol(&self, name: &str) -> Option<&Symbol> {
        self.symbols.iter().find(|s| s.name == name)
    }
}

// ---------------------------------------------------------------------------
// Attribute helpers
// ---------------------------------------------------------------------------

fn attr<'a>(n: &Node<'a, 'a>, name: &str) -> Option<&'a str> {
    n.attribute(name)
}
fn f(n: &Node, name: &str) -> f64 {
    n.attribute(name).and_then(|v| v.parse().ok()).unwrap_or(0.0)
}
fn fopt(n: &Node, name: &str) -> Option<f64> {
    n.attribute(name).and_then(|v| v.parse().ok())
}
fn i(n: &Node, name: &str) -> i32 {
    n.attribute(name).and_then(|v| v.parse().ok()).unwrap_or(0)
}
fn s(n: &Node, name: &str) -> String {
    n.attribute(name).unwrap_or("").to_string()
}
fn rot(n: &Node) -> Rot {
    Rot::parse(n.attribute("rot").unwrap_or(""))
}

fn description(parent: &Node) -> String {
    parent
        .children()
        .find(|c| c.has_tag_name("description"))
        .map(|d| d.text().unwrap_or("").to_string())
        .unwrap_or_default()
}

// ---------------------------------------------------------------------------
// Element parsers
// ---------------------------------------------------------------------------

fn parse_wire(n: &Node) -> Wire {
    Wire {
        x1: f(n, "x1"),
        y1: f(n, "y1"),
        x2: f(n, "x2"),
        y2: f(n, "y2"),
        width: f(n, "width"),
        layer: i(n, "layer"),
        curve: fopt(n, "curve"),
    }
}

fn parse_circle(n: &Node) -> Circle {
    Circle {
        x: f(n, "x"),
        y: f(n, "y"),
        radius: f(n, "radius"),
        width: f(n, "width"),
        layer: i(n, "layer"),
    }
}

fn parse_rectangle(n: &Node) -> Rectangle {
    Rectangle {
        x1: f(n, "x1"),
        y1: f(n, "y1"),
        x2: f(n, "x2"),
        y2: f(n, "y2"),
        layer: i(n, "layer"),
        rot: rot(n),
    }
}

fn parse_polygon(n: &Node) -> Polygon {
    let vertices = n
        .children()
        .filter(|c| c.has_tag_name("vertex"))
        .map(|v| (f(&v, "x"), f(&v, "y")))
        .collect();
    Polygon {
        width: f(n, "width"),
        layer: i(n, "layer"),
        vertices,
    }
}

fn parse_text(n: &Node) -> Text {
    Text {
        x: f(n, "x"),
        y: f(n, "y"),
        size: f(n, "size"),
        layer: i(n, "layer"),
        rot: rot(n),
        ratio: fopt(n, "ratio"),
        content: n.text().unwrap_or("").to_string(),
    }
}

/// Dispatch a common graphic child into the right bucket. Returns `true` if handled.
fn parse_graphic(
    n: &Node,
    wires: &mut Vec<Wire>,
    circles: &mut Vec<Circle>,
    rectangles: &mut Vec<Rectangle>,
    polygons: &mut Vec<Polygon>,
    texts: &mut Vec<Text>,
) -> bool {
    match n.tag_name().name() {
        "wire" => wires.push(parse_wire(n)),
        "circle" => circles.push(parse_circle(n)),
        "rectangle" => rectangles.push(parse_rectangle(n)),
        "polygon" => polygons.push(parse_polygon(n)),
        "text" => texts.push(parse_text(n)),
        _ => return false,
    }
    true
}

fn parse_package(n: &Node) -> Package {
    let mut p = Package {
        name: s(n, "name"),
        description: description(n),
        ..Default::default()
    };
    for c in n.children().filter(|c| c.is_element()) {
        if parse_graphic(
            &c,
            &mut p.wires,
            &mut p.circles,
            &mut p.rectangles,
            &mut p.polygons,
            &mut p.texts,
        ) {
            continue;
        }
        match c.tag_name().name() {
            "pad" => p.pads.push(Pad {
                name: s(&c, "name"),
                x: f(&c, "x"),
                y: f(&c, "y"),
                drill: f(&c, "drill"),
                diameter: fopt(&c, "diameter"),
                shape: attr(&c, "shape").unwrap_or("round").to_string(),
                rot: rot(&c),
            }),
            "smd" => p.smds.push(Smd {
                name: s(&c, "name"),
                x: f(&c, "x"),
                y: f(&c, "y"),
                dx: f(&c, "dx"),
                dy: f(&c, "dy"),
                layer: i(&c, "layer"),
                roundness: f(&c, "roundness"),
                rot: rot(&c),
                stop: attr(&c, "stop") != Some("no"),
                cream: attr(&c, "cream") != Some("no"),
            }),
            "hole" => p.holes.push(Hole {
                x: f(&c, "x"),
                y: f(&c, "y"),
                drill: f(&c, "drill"),
            }),
            _ => {}
        }
    }
    p
}

fn parse_symbol(n: &Node) -> Symbol {
    let mut sym = Symbol {
        name: s(n, "name"),
        ..Default::default()
    };
    for c in n.children().filter(|c| c.is_element()) {
        if parse_graphic(
            &c,
            &mut sym.wires,
            &mut sym.circles,
            &mut sym.rectangles,
            &mut sym.polygons,
            &mut sym.texts,
        ) {
            continue;
        }
        if c.has_tag_name("pin") {
            sym.pins.push(Pin {
                name: s(&c, "name"),
                x: f(&c, "x"),
                y: f(&c, "y"),
                length: attr(&c, "length").unwrap_or("long").to_string(),
                rot: rot(&c),
                visible: attr(&c, "visible").unwrap_or("both").to_string(),
                direction: attr(&c, "direction").unwrap_or("io").to_string(),
                function: attr(&c, "function").unwrap_or("none").to_string(),
            });
        }
    }
    sym
}

fn parse_deviceset(n: &Node) -> DeviceSet {
    let mut ds = DeviceSet {
        name: s(n, "name"),
        prefix: s(n, "prefix"),
        description: description(n),
        ..Default::default()
    };
    if let Some(gates) = n.children().find(|c| c.has_tag_name("gates")) {
        for g in gates.children().filter(|c| c.has_tag_name("gate")) {
            ds.gates.push(Gate {
                name: s(&g, "name"),
                symbol: s(&g, "symbol"),
                x: f(&g, "x"),
                y: f(&g, "y"),
            });
        }
    }
    if let Some(devices) = n.children().find(|c| c.has_tag_name("devices")) {
        for d in devices.children().filter(|c| c.has_tag_name("device")) {
            let mut dev = Device {
                name: s(&d, "name"),
                package: attr(&d, "package").map(str::to_string).filter(|s| !s.is_empty()),
                connects: Vec::new(),
            };
            if let Some(conns) = d.children().find(|c| c.has_tag_name("connects")) {
                for cn in conns.children().filter(|c| c.has_tag_name("connect")) {
                    dev.connects.push(Connect {
                        gate: s(&cn, "gate"),
                        pin: s(&cn, "pin"),
                        pad: s(&cn, "pad"),
                    });
                }
            }
            ds.devices.push(dev);
        }
    }
    ds
}

/// Parse an EAGLE library from its XML text.
pub fn parse(xml: &str) -> Result<Library, String> {
    // EAGLE files carry a `<!DOCTYPE eagle SYSTEM "eagle.dtd">` declaration.
    let opts = ParsingOptions {
        allow_dtd: true,
        ..Default::default()
    };
    let doc = Document::parse_with_options(xml, opts)
        .map_err(|e| format!("XML parse error: {e}"))?;
    let root = doc.root_element();
    if !root.has_tag_name("eagle") {
        return Err("not an EAGLE file: root element is not <eagle>".into());
    }
    let drawing = root
        .children()
        .find(|c| c.has_tag_name("drawing"))
        .ok_or("missing <drawing>")?;
    let library = drawing
        .children()
        .find(|c| c.has_tag_name("library"))
        .ok_or("missing <library> (is this a board/schematic, not a library?)")?;

    let mut lib = Library::default();
    for section in library.children().filter(|c| c.is_element()) {
        match section.tag_name().name() {
            "packages" => {
                for p in section.children().filter(|c| c.has_tag_name("package")) {
                    lib.packages.push(parse_package(&p));
                }
            }
            "symbols" => {
                for sy in section.children().filter(|c| c.has_tag_name("symbol")) {
                    lib.symbols.push(parse_symbol(&sy));
                }
            }
            "devicesets" => {
                for d in section.children().filter(|c| c.has_tag_name("deviceset")) {
                    lib.devicesets.push(parse_deviceset(&d));
                }
            }
            _ => {}
        }
    }
    Ok(lib)
}

/// Convenience: build a `gate -> Symbol` and `(gate,pin) -> pad` view for a device.
pub fn connect_map(dev: &Device) -> BTreeMap<(String, String), String> {
    dev.connects
        .iter()
        .map(|c| ((c.gate.clone(), c.pin.clone()), c.pad.clone()))
        .collect()
}
