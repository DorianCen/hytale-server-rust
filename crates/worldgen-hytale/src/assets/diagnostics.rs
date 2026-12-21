//! Deterministic diagnostics for the asset-backed world-generation stores.
//!
//! Java surfaces invalid world-gen assets as `WorldGenCompositionException` /
//! `WorldGenLoadException` with stable `WG-*` diagnostic prefixes (for
//! example `WG-ASSET-REFERENCE-MISSING`, `WG-MEMBER-MISSING-PARENT`,
//! `WG-ASSET-INVALID`). The Rust loader keeps the same vocabulary and records
//! every problem in deterministic store/key order instead of logging them
//! from a background decode pool.

use std::fmt;

/// Severity of one world-generation asset diagnostic.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DiagnosticSeverity {
    /// The asset graph cannot compose into a valid world.
    Error,
    /// The asset is accepted with a warning (for example unused metadata).
    Warning,
}

/// One deterministic world-generation asset diagnostic.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorldGenDiagnostic {
    /// Stable `WG-*` diagnostic code.
    pub code: &'static str,
    /// Error or warning.
    pub severity: DiagnosticSeverity,
    /// Human-readable Java-style message.
    pub message: String,
}

fn normalize_message(code: &str, message: String) -> String {
    let prefix = format!("{code}: ");
    match message.strip_prefix(&prefix) {
        Some(rest) => rest.to_string(),
        None => message,
    }
}

impl fmt::Display for WorldGenDiagnostic {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}: {}", self.code, self.message)
    }
}

/// The aggregate result of validating a world-generation asset snapshot.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WorldGenDiagnostics {
    issues: Vec<WorldGenDiagnostic>,
}

impl WorldGenDiagnostics {
    /// An empty diagnostic set.
    pub fn new() -> Self {
        Self::default()
    }

    /// Records an error with a stable diagnostic code.
    pub fn error(&mut self, code: &'static str, message: impl Into<String>) {
        self.issues.push(WorldGenDiagnostic {
            code,
            severity: DiagnosticSeverity::Error,
            message: normalize_message(code, message.into()),
        });
    }

    /// Records a warning with a stable diagnostic code.
    pub fn warning(&mut self, code: &'static str, message: impl Into<String>) {
        self.issues.push(WorldGenDiagnostic {
            code,
            severity: DiagnosticSeverity::Warning,
            message: normalize_message(code, message.into()),
        });
    }

    /// Appends another diagnostic set in order.
    pub fn extend(&mut self, other: Self) {
        self.issues.extend(other.issues);
    }

    /// Every issue, errors and warnings, in insertion order.
    pub fn issues(&self) -> &[WorldGenDiagnostic] {
        &self.issues
    }

    /// Every error issue.
    pub fn errors(&self) -> impl Iterator<Item = &WorldGenDiagnostic> {
        self.issues
            .iter()
            .filter(|issue| issue.severity == DiagnosticSeverity::Error)
    }

    /// Every warning issue.
    pub fn warnings(&self) -> impl Iterator<Item = &WorldGenDiagnostic> {
        self.issues
            .iter()
            .filter(|issue| issue.severity == DiagnosticSeverity::Warning)
    }

    /// True when there are no error diagnostics.
    pub fn is_valid(&self) -> bool {
        self.errors().next().is_none()
    }

    /// True when no issue was recorded.
    pub fn is_empty(&self) -> bool {
        self.issues.is_empty()
    }

    /// Converts the diagnostics into an error when any error is present.
    pub fn into_result(self) -> Result<(), WorldGenAssetError> {
        if self.is_valid() {
            Ok(())
        } else {
            Err(WorldGenAssetError::Invalid {
                message: self
                    .errors()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join("; "),
                diagnostics: self,
            })
        }
    }
}

/// Errors produced while reading or validating the `Server/WorldGen` stores.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorldGenAssetError {
    /// The asset pack could not be opened or listed.
    Pack(String),
    /// One JSON document could not be parsed.
    Json {
        /// Pack-relative path of the failing document.
        path: String,
        /// Parser message.
        message: String,
    },
    /// A document is structurally invalid for its store.
    InvalidAsset {
        /// Java asset type name.
        asset_type: &'static str,
        /// Asset key.
        key: String,
        /// Failing field.
        field: &'static str,
        /// What is wrong.
        message: String,
    },
    /// A `Parent` reference names an asset that is not in the same store.
    MissingParent {
        /// Java asset type name.
        asset_type: &'static str,
        /// Asset declaring the parent.
        key: String,
        /// Missing parent key.
        parent: String,
    },
    /// A `Parent` chain loops back to an asset already in the chain.
    ParentCycle {
        /// Java asset type name.
        asset_type: &'static str,
        /// Asset where the cycle was detected.
        key: String,
        /// Joined `a -> b -> a` chain.
        chain: String,
    },
    /// The complete snapshot has one or more validation errors.
    Invalid {
        /// Joined error messages.
        message: String,
        /// All issues (including warnings) found while validating.
        diagnostics: WorldGenDiagnostics,
    },
}

impl fmt::Display for WorldGenAssetError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Pack(message) => write!(formatter, "world generation asset pack error: {message}"),
            Self::Json { path, message } => {
                write!(formatter, "world generation asset '{path}' is not valid JSON: {message}")
            }
            Self::InvalidAsset {
                asset_type,
                key,
                field,
                message,
            } => write!(
                formatter,
                "WG-ASSET-INVALID: {asset_type} '{key}' field '{field}': {message}"
            ),
            Self::MissingParent {
                asset_type,
                key,
                parent,
            } => write!(
                formatter,
                "WG-ASSET-MISSING-PARENT: {asset_type} '{key}' declares Parent '{parent}' but no matching asset exists"
            ),
            Self::ParentCycle {
                asset_type,
                key,
                chain,
            } => write!(
                formatter,
                "WG-ASSET-PARENT-CYCLE: {asset_type} '{key}' has a cyclic Parent chain: {chain}"
            ),
            Self::Invalid { message, .. } => formatter.write_str(message),
        }
    }
}

impl std::error::Error for WorldGenAssetError {}

impl From<hytale_assets::AssetError> for WorldGenAssetError {
    fn from(error: hytale_assets::AssetError) -> Self {
        Self::Pack(error.to_string())
    }
}
