use std::path::PathBuf;

use serde::Serialize;

use crate::manifest::MANIFEST_PATH;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Warning {
    pub code: String,
    pub message: String,
    #[serde(skip)]
    pub entity: Option<String>,
}

impl Warning {
    pub fn new(code: &str, message: impl Into<String>) -> Self {
        Self {
            code: code.to_string(),
            message: message.into(),
            entity: None,
        }
    }

    pub fn about(entity: &str, code: &str, message: impl Into<String>) -> Self {
        Self {
            entity: Some(entity.to_string()),
            ..Self::new(code, message)
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum GeneratorError {
    #[error("{0}")]
    InvalidRequest(String),
    #[error("{source_name}: {message}")]
    InvalidSchema { source_name: String, message: String },
    #[error("entity '{name}': {reason}")]
    InvalidEntityName { name: String, reason: String },
    #[error("field '{field}': {reason}")]
    InvalidField { field: String, reason: String },
    #[error("field '{field}': unknown type '{ty}'")]
    UnknownType { field: String, ty: String },
    #[error("relation '{relation}': {reason}")]
    InvalidRelation { relation: String, reason: String },
    #[error("'{first}' and '{second}' both define '{name}', rename one of them")]
    NameCollision {
        name: String,
        first: String,
        second: String,
    },
    #[error("entity '{entity}': '{name}' is generated or declared twice, remove or rename it")]
    DuplicateName { entity: String, name: String },
    #[error(
        "entity '{entity}': {path} already creates the table '{table}', choose another name, \
         or restore .api-generator/manifest.json if cargo fullapi wrote this file"
    )]
    TableExists {
        entity: String,
        table: String,
        path: String,
    },
    #[error("no definition recorded for '{0}', pass --fields or --schema")]
    UnknownEntity(String),
    #[error("{} is not a Laravel Rust application", .0.display())]
    NotALaravelRustApp(PathBuf),
    #[error("{0} exists and was not generated, pass --force to overwrite it")]
    UntrackedFile(String),
    #[error("the manifest cannot be read: {0}")]
    InvalidManifest(String),
    #[error("{path}: {source}")]
    Io { path: String, source: std::io::Error },
    #[error("template error: {0}")]
    Template(#[from] minijinja::Error),
    #[error("{path}: {source}, {} written, run the command again", files(.written))]
    HalfWritten {
        path: String,
        source: std::io::Error,
        written: usize,
    },
    #[error("{error}. {}", not_in_schema(.entity))]
    NotInSchema { entity: String, error: Box<GeneratorError> },
}

pub(crate) fn not_in_schema(entity: &str) -> String {
    format!("{entity} is recorded in {MANIFEST_PATH} and missing from this schema, its relations still apply")
}

fn files(count: &usize) -> String {
    match count {
        1 => "1 file was".to_string(),
        _ => format!("{count} files were"),
    }
}

impl GeneratorError {
    pub fn io(path: impl Into<String>, source: std::io::Error) -> Self {
        Self::Io {
            path: path.into(),
            source,
        }
    }

    pub fn code(&self) -> &'static str {
        match self {
            Self::InvalidRequest(_) => "invalid_request",
            Self::InvalidSchema { .. } => "invalid_schema",
            Self::InvalidEntityName { .. } => "invalid_entity_name",
            Self::InvalidField { .. } => "invalid_field",
            Self::UnknownType { .. } => "unknown_field_type",
            Self::InvalidRelation { .. } => "invalid_relation",
            Self::NameCollision { .. } => "name_collision",
            Self::DuplicateName { .. } => "duplicate_name",
            Self::TableExists { .. } => "table_exists",
            Self::UnknownEntity(_) => "unknown_entity",
            Self::NotALaravelRustApp(_) => "not_a_laravel_rust_app",
            Self::UntrackedFile(_) => "untracked_file",
            Self::InvalidManifest(_) => "invalid_manifest",
            Self::Io { .. } | Self::HalfWritten { .. } => "io_error",
            Self::Template(_) => "template_error",
            Self::NotInSchema { error, .. } => error.code(),
        }
    }
}
