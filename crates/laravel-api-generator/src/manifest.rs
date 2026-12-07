use std::collections::BTreeMap;
use std::path::Path;

use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::{Entity, GeneratorError};

pub const MANIFEST_PATH: &str = ".api-generator/manifest.json";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TrackedFile {
    pub entity: Option<String>,
    pub kind: String,
    pub hash: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Manifest {
    pub version: u32,
    #[serde(default)]
    pub generator: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub laravel_rust: Option<String>,
    #[serde(default)]
    pub files: BTreeMap<String, TrackedFile>,
    #[serde(default)]
    pub entities: IndexMap<String, Entity>,
}

impl Default for Manifest {
    fn default() -> Self {
        Self {
            version: 1,
            generator: env!("CARGO_PKG_VERSION").to_string(),
            laravel_rust: None,
            files: BTreeMap::new(),
            entities: IndexMap::new(),
        }
    }
}

impl Manifest {
    pub fn load(root: &Path) -> Result<Self, GeneratorError> {
        let text = match std::fs::read_to_string(root.join(MANIFEST_PATH)) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(error) => return Err(GeneratorError::io(MANIFEST_PATH, error)),
        };
        let manifest: Self =
            serde_json::from_str(&text).map_err(|error| GeneratorError::InvalidManifest(error.to_string()))?;
        Ok(Self {
            generator: env!("CARGO_PKG_VERSION").to_string(),
            ..manifest
        })
    }

    pub fn to_json(&self) -> Result<String, GeneratorError> {
        let text =
            serde_json::to_string_pretty(self).map_err(|error| GeneratorError::InvalidManifest(error.to_string()))?;
        Ok(text + "\n")
    }

    pub fn record(&mut self, path: &str, entity: &str, kind: &str, content: &str) {
        let file = TrackedFile {
            entity: Some(entity.to_string()),
            kind: kind.to_string(),
            hash: hash(content),
        };
        self.files.insert(path.to_string(), file);
    }

    pub fn follow_migration(&mut self, table: &str, path: &str) {
        let recorded = self.migration_of(table).map(String::from);
        if let Some(file) = recorded.and_then(|recorded| self.files.remove(&recorded)) {
            self.files.insert(path.to_string(), file);
        }
    }

    pub fn migration_of(&self, table: &str) -> Option<&str> {
        let suffix = format!("_create_{table}_table.rs");
        let mut paths = self.files.iter().filter(|(_, file)| file.kind == "migration");
        paths
            .find(|(path, _)| path.ends_with(&suffix))
            .map(|(path, _)| path.as_str())
    }
}

pub fn hash(content: &str) -> String {
    hex::encode(Sha256::digest(content.replace("\r\n", "\n")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fields::parse_fields;

    fn store(text: &str) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join(".api-generator")).unwrap();
        std::fs::write(dir.path().join(MANIFEST_PATH), text).unwrap();
        dir
    }

    #[test]
    fn hashes_like_the_php_manifest() {
        assert_eq!(hash("a\r\nb"), hash("a\nb"));
        assert_eq!(
            hash(""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
    }

    #[test]
    fn a_missing_manifest_is_empty() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(Manifest::load(dir.path()).unwrap(), Manifest::default());
    }

    #[test]
    fn records_and_reloads_files_and_entities() {
        let mut manifest = Manifest::default();
        manifest.record("src/models/post.rs", "Post", "model", "content\n");
        for name in ["Post", "Category"] {
            let entity = Entity::new(name, parse_fields("status:enum(a,b):nullable").unwrap());
            manifest.entities.insert(name.to_string(), entity);
        }

        let dir = store(&manifest.to_json().unwrap());
        let loaded = Manifest::load(dir.path()).unwrap();
        assert_eq!(loaded, manifest);
        assert_eq!(loaded.entities.keys().collect::<Vec<_>>(), ["Post", "Category"]);
        assert_eq!(loaded.files["src/models/post.rs"].hash, hash("content\r\n"));
    }

    #[test]
    fn follows_a_renamed_migration() {
        let [old, new] =
            ["05", "06"].map(|day| format!("database/migrations/2026_12_{day}_000000_create_posts_table.rs"));
        let mut manifest = Manifest::default();
        manifest.record(&old, "Post", "migration", "migration\n");
        assert_eq!(manifest.migration_of("posts"), Some(old.as_str()));
        assert_eq!(manifest.migration_of("tags"), None);

        manifest.follow_migration("posts", &new);
        manifest.follow_migration("tags", &old);
        assert_eq!(manifest.files.keys().collect::<Vec<_>>(), [&new]);
        assert_eq!(manifest.migration_of("posts"), Some(new.as_str()));
    }

    #[test]
    fn rejects_a_broken_manifest() {
        let dir = store("{");
        let error = Manifest::load(dir.path()).unwrap_err();
        assert_eq!(error.code(), "invalid_manifest");
    }
}
