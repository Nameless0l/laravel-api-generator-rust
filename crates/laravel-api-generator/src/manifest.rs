use std::collections::BTreeMap;
use std::path::{Component, Path};

use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::naming::is_identifier;
use crate::{Entity, GeneratorError};

pub const MANIFEST_PATH: &str = ".api-generator/manifest.json";
const VERSION: u32 = 1;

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
            version: VERSION,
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
        #[derive(Deserialize)]
        struct Header {
            version: u32,
        }
        let unreadable = |error: serde_json::Error| GeneratorError::InvalidManifest(error.to_string());
        let Header { version } = serde_json::from_str(&text).map_err(unreadable)?;
        if version != VERSION {
            return Err(GeneratorError::InvalidManifest(format!(
                "its version is {version} and this command knows version {VERSION}, update cargo-fullapi"
            )));
        }
        let manifest: Self = serde_json::from_str(&text).map_err(unreadable)?;
        let is_inside = |path: &str| {
            let mut components = Path::new(path).components();
            components.all(|component| matches!(component, Component::Normal(_)))
        };
        if let Some(path) = manifest.files.keys().find(|path| !is_inside(path)) {
            return Err(GeneratorError::InvalidManifest(format!(
                "'{path}' is outside the application, remove this entry"
            )));
        }
        let is_named = |name: &str, entity: &Entity| is_identifier(name) && entity.name == name;
        if let Some((name, _)) = manifest.entities.iter().find(|(name, entity)| !is_named(name, entity)) {
            return Err(GeneratorError::InvalidManifest(format!(
                "'{name}' is not the name of its entity, remove this entry"
            )));
        }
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

    fn refusal(text: &str) -> String {
        let error = Manifest::load(store(text).path()).unwrap_err();
        assert_eq!(error.code(), "invalid_manifest");
        error.to_string()
    }

    #[test]
    fn rejects_a_broken_manifest() {
        refusal("{");
    }

    #[test]
    fn rejects_a_version_it_does_not_know() {
        assert_eq!(
            refusal(r#"{ "version": 2, "files": [] }"#),
            "the manifest cannot be read: its version is 2 and this command knows version 1, update cargo-fullapi"
        );
    }

    #[test]
    fn rejects_an_entity_without_its_name() {
        for (key, name) in [("../../Evil", "../../Evil"), ("Post", "Comment"), ("", "")] {
            assert_eq!(
                refusal(&format!(
                    r#"{{ "version": 1, "files": {{}}, "entities": {{ "{key}": {{ "name": "{name}", "fields": [] }} }} }}"#
                )),
                format!("the manifest cannot be read: '{key}' is not the name of its entity, remove this entry")
            );
        }
    }

    #[test]
    fn rejects_a_path_outside_the_application() {
        for path in ["../posts.rs", "src/../../posts.rs", "/etc/posts.rs", "src/.."] {
            let file = r#"{ "entity": "Post", "kind": "model", "hash": "" }"#;
            assert_eq!(
                refusal(&format!(r#"{{ "version": 1, "files": {{ "{path}": {file} }} }}"#)),
                format!("the manifest cannot be read: '{path}' is outside the application, remove this entry")
            );
        }
        #[cfg(windows)]
        refusal(r#"{ "version": 1, "files": { "C:x.rs": { "entity": null, "kind": "model", "hash": "" } } }"#);
    }
}
