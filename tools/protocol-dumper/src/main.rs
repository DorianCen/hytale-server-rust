//! `protocol-dumper` — stages 1 and 2 of the Hytale protocol pipeline.
//!
//! `inventory` walks the auto-generated Java protocol sources and emits a
//! deterministic class inventory (kind, packet id, direction, channel, sizes).
//! `connection` parses the `packets/connection` family into a field-level IR
//! used by `protocol-gen`.
//!
//! The tool never edits the Java sources; it only reads them.

use std::path::{Path, PathBuf};

use clap::{Parser, Subcommand};
use protocol_dumper::{connection, inventory, write_or_check_json, Result};

/// Default archived reference checkout relative to the repository root.
const DEFAULT_SOURCE_ROOT: &str = ".hytale-source/hytale-shared-source";
/// Path from the HytaleServer module root to the generated protocol sources.
const PROTOCOL_SUFFIX: &str = "Protocol/target/generated-sources/java/com/hypixel/hytale/protocol";

/// Command-line interface.
#[derive(Debug, Parser)]
#[command(name = "protocol-dumper", version, about)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Emit a class inventory for the generated protocol tree.
    Inventory {
        /// Generated protocol source directory (default: HYTALE_JAVA_SOURCE
        /// or the archived checkout).
        #[arg(long)]
        source: Option<PathBuf>,
        /// Output JSON path.
        #[arg(long)]
        out: PathBuf,
        /// Verify the output is up to date instead of writing it.
        #[arg(long)]
        check: bool,
    },
    /// Emit the field-level IR for the connection packet family.
    Connection {
        /// `packets/connection` source directory (default: from
        /// HYTALE_JAVA_SOURCE or the archived checkout).
        #[arg(long)]
        source: Option<PathBuf>,
        /// Output JSON path.
        #[arg(long)]
        out: PathBuf,
        /// Verify the output is up to date instead of writing it.
        #[arg(long)]
        check: bool,
    },
    /// Emit the field-level IR for the whole generated protocol tree.
    All {
        /// `com/hypixel/hytale/protocol` source directory (default:
        /// HYTALE_JAVA_SOURCE or the archived checkout).
        #[arg(long)]
        source: Option<PathBuf>,
        /// Output JSON path.
        #[arg(long)]
        out: PathBuf,
        /// Verify the output is up to date instead of writing it.
        #[arg(long)]
        check: bool,
    },
}

fn main() -> std::process::ExitCode {
    match run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("protocol-dumper: {error}");
            std::process::ExitCode::FAILURE
        }
    }
}

fn default_source_root() -> PathBuf {
    std::env::var_os("HYTALE_JAVA_SOURCE")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(DEFAULT_SOURCE_ROOT))
}

fn contains_protocol_sources(path: &Path) -> bool {
    path.join("ProtocolSettings.java").is_file() || path.join("packets").is_dir()
}

/// Accept either a generated protocol directory or a shared-source/HytaleServer
/// checkout root as `--source`.
fn locate_protocol_root(raw: &Path) -> PathBuf {
    if contains_protocol_sources(raw) {
        return raw.to_path_buf();
    }
    for candidate in [
        raw.join("HytaleServer").join(PROTOCOL_SUFFIX),
        raw.join(PROTOCOL_SUFFIX),
    ] {
        if contains_protocol_sources(&candidate) {
            return candidate;
        }
    }
    raw.to_path_buf()
}

fn resolve_source(source: Option<&Path>, connection_only: bool) -> PathBuf {
    let raw = match source {
        Some(path) => path.to_path_buf(),
        None => default_source_root()
            .join("HytaleServer")
            .join(PROTOCOL_SUFFIX),
    };
    if connection_only
        && (raw.file_name().is_some_and(|name| name == "connection")
            || raw.join("Connect.java").is_file())
    {
        return raw;
    }
    let protocol_root = locate_protocol_root(&raw);
    if connection_only {
        protocol_root.join("packets").join("connection")
    } else {
        protocol_root
    }
}

fn run() -> Result<()> {
    let cli = Cli::parse();
    match cli.command {
        Command::Inventory { source, out, check } => {
            let source = resolve_source(source.as_deref(), false);
            let inventory = inventory::build(&source)?;
            write_or_check_json(&out, &inventory, check)?;
            let counts = &inventory.meta.counts;
            println!(
                "{}: packets={} structs={} enums={} other={} total={} ({})",
                if check { "up to date" } else { "wrote" },
                counts.packets,
                counts.structs,
                counts.enums,
                counts.other,
                counts.total,
                out.display()
            );
            for discrepancy in &inventory.meta.discrepancies {
                println!("note: {discrepancy}");
            }
        }
        Command::Connection { source, out, check } => {
            let source = resolve_source(source.as_deref(), true);
            let ir = connection::build(&source)?;
            write_or_check_json(&out, &ir, check)?;
            println!(
                "{}: packets={} enums={} ({})",
                if check { "up to date" } else { "wrote" },
                ir.packets.len(),
                ir.enums.len(),
                out.display()
            );
        }
        Command::All { source, out, check } => {
            let source = resolve_source(source.as_deref(), false);
            let ir = connection::build_all(&source)?;
            write_or_check_json(&out, &ir, check)?;
            println!(
                "{}: packets={} structs={} enums={} ({})",
                if check { "up to date" } else { "wrote" },
                ir.packets.len(),
                ir.structs.len(),
                ir.enums.len(),
                out.display()
            );
        }
    }
    Ok(())
}
