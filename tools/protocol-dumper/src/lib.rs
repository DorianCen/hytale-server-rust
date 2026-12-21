//! `protocol-dumper` library API.
//!
//! The binary in `main.rs` is a thin CLI over [`inventory::build`] and
//! [`connection::build`]. Integration tests use the same entry points.

pub mod connection;
pub mod inventory;
pub mod java;

use std::path::{Path, PathBuf};

/// Errors returned by the dumper.
#[derive(Debug, thiserror::Error)]
pub enum DumperError {
    /// A filesystem operation failed.
    #[error("{path}: {source}")]
    Io {
        /// Path that failed.
        path: PathBuf,
        /// Underlying error.
        #[source]
        source: std::io::Error,
    },
    /// A Java source did not match the generated grammar.
    #[error("{path}:{line}: {message}")]
    Parse {
        /// Source file.
        path: PathBuf,
        /// 1-based line number, or 0 when the whole file is at fault.
        line: usize,
        /// What went wrong.
        message: String,
    },
    /// `--check` found a stale fixture.
    #[error("{path}: generated output differs (run without --check to update)")]
    Mismatch {
        /// Fixture path that differs.
        path: PathBuf,
    },
    /// JSON serialization failed.
    #[error("serialize: {0}")]
    Json(#[from] serde_json::Error),
}

/// Serialize a value in the canonical pretty-printed fixture format.
pub fn render_json<T: serde::Serialize>(value: &T) -> Result<String> {
    let mut json = serde_json::to_string_pretty(value)?;
    json.push('\n');
    Ok(json)
}

/// Write a JSON fixture, or verify it is byte-identical when `check` is true.
pub fn write_or_check_json<T: serde::Serialize>(path: &Path, value: &T, check: bool) -> Result<()> {
    let json = render_json(value)?;
    if check {
        let existing = std::fs::read_to_string(path).map_err(|source| DumperError::Io {
            path: path.to_path_buf(),
            source,
        })?;
        if existing != json {
            return Err(DumperError::Mismatch {
                path: path.to_path_buf(),
            });
        }
        return Ok(());
    }
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|source| DumperError::Io {
                path: parent.to_path_buf(),
                source,
            })?;
        }
    }
    std::fs::write(path, json).map_err(|source| DumperError::Io {
        path: path.to_path_buf(),
        source,
    })
}

/// Result alias used throughout the tool.
pub type Result<T> = std::result::Result<T, DumperError>;
