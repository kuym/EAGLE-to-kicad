//! eagle2kicad — convert an EAGLE `.lbr` parts library into KiCad libraries.
//!
//! Produces, in the output directory:
//!   * `<name>.kicad_sym`            — a symbol library (all devicesets)
//!   * `<name>.pretty/<pkg>.kicad_mod` — one footprint per EAGLE package
//!
//! The `<name>.pretty` folder is itself a KiCad footprint library; add it and
//! the `.kicad_sym` file to KiCad via Preferences > Manage Libraries.

mod eagle;
mod geom;
mod kicad_mod;
mod kicad_sym;

use clap::Parser;
use flate2::read::GzDecoder;
use std::collections::HashMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// Convert an Autodesk/CadSoft EAGLE (.lbr) parts library into KiCad libraries.
#[derive(Parser, Debug)]
#[command(name = "eagle2kicad", version, about)]
struct Args {
    /// Input EAGLE library (.lbr). Plain XML or gzip-compressed XML.
    input: PathBuf,

    /// Output directory (created if needed). Defaults to the current directory.
    #[arg(short, long, default_value = ".")]
    out: PathBuf,

    /// Library nickname used in symbol Footprint links and file names.
    /// Defaults to the input file stem.
    #[arg(long)]
    lib_name: Option<String>,

    /// Overwrite existing output files without asking.
    #[arg(short, long)]
    force: bool,
}

fn main() -> ExitCode {
    let args = Args::parse();
    match run(&args) {
        Ok(summary) => {
            println!("{summary}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: &Args) -> Result<String, String> {
    let bytes = fs::read(&args.input)
        .map_err(|e| format!("cannot read {}: {e}", args.input.display()))?;
    let xml = decode(&bytes)?;

    let lib = eagle::parse(&xml)?;

    let lib_name = args
        .lib_name
        .clone()
        .or_else(|| {
            args.input
                .file_stem()
                .and_then(|s| s.to_str())
                .map(|s| s.trim_end_matches(".lbr").to_string())
        })
        .unwrap_or_else(|| "library".to_string());
    let lib_name = kicad_sym::sanitize(&lib_name);

    fs::create_dir_all(&args.out)
        .map_err(|e| format!("cannot create {}: {e}", args.out.display()))?;

    // --- Symbol library ---
    let sym_text = kicad_sym::convert_library(&lib, &lib_name);
    let sym_path = args.out.join(format!("{lib_name}.kicad_sym"));
    write_file(&sym_path, &sym_text, args.force)?;

    // --- Footprint library (.pretty directory of .kicad_mod files) ---
    let pretty = args.out.join(format!("{lib_name}.pretty"));
    fs::create_dir_all(&pretty)
        .map_err(|e| format!("cannot create {}: {e}", pretty.display()))?;

    // Guard against distinct EAGLE names sanitising to the same file name.
    let mut used: HashMap<String, u32> = HashMap::new();
    let mut footprints = 0usize;
    for pkg in &lib.packages {
        let base = kicad_sym::sanitize(&pkg.name);
        let fname = match used.get_mut(&base) {
            Some(n) => {
                *n += 1;
                format!("{base}_{n}")
            }
            None => {
                used.insert(base.clone(), 0);
                base.clone()
            }
        };
        let mod_text = kicad_mod::convert(pkg);
        let mod_path = pretty.join(format!("{fname}.kicad_mod"));
        write_file(&mod_path, &mod_text, args.force)?;
        footprints += 1;
    }

    let symbols: usize = lib.devicesets.iter().map(|d| d.devices.len()).sum();
    Ok(format!(
        "Converted {}\n  {} symbols   -> {}\n  {} footprints -> {}",
        args.input.display(),
        symbols,
        sym_path.display(),
        footprints,
        pretty.display()
    ))
}

/// Decode input bytes to XML text, transparently gunzipping if needed.
fn decode(bytes: &[u8]) -> Result<String, String> {
    let is_gzip = bytes.len() >= 2 && bytes[0] == 0x1f && bytes[1] == 0x8b;
    if is_gzip {
        let mut d = GzDecoder::new(bytes);
        let mut s = String::new();
        d.read_to_string(&mut s)
            .map_err(|e| format!("gzip decode failed: {e}"))?;
        Ok(s)
    } else {
        Ok(String::from_utf8_lossy(bytes).into_owned())
    }
}

fn write_file(path: &Path, contents: &str, force: bool) -> Result<(), String> {
    if path.exists() && !force {
        return Err(format!(
            "{} already exists (use --force to overwrite)",
            path.display()
        ));
    }
    fs::write(path, contents).map_err(|e| format!("cannot write {}: {e}", path.display()))
}
