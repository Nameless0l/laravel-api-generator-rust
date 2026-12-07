use std::collections::BTreeMap;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::manifest::{MANIFEST_PATH, Manifest};
use crate::{GeneratorError, Warning};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Action {
    Create,
    Update,
    Unchanged,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FileChange {
    pub path: String,
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub entity: Option<String>,
    pub action: Action,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub kept: bool,
    #[serde(skip)]
    pub content: String,
}

pub fn classify(disk: Option<&str>, content: &str) -> Action {
    match disk {
        None => Action::Create,
        Some(current) if current == content => Action::Unchanged,
        Some(_) => Action::Update,
    }
}

pub struct Workspace {
    root: PathBuf,
    staged: BTreeMap<String, String>,
}

impl Workspace {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self {
            root: root.into(),
            staged: BTreeMap::new(),
        }
    }

    pub fn disk(&self, path: &str) -> Result<Option<String>, GeneratorError> {
        match std::fs::read_to_string(self.root.join(path)) {
            Ok(text) => Ok(Some(text.replace("\r\n", "\n"))),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
            Err(error) => Err(GeneratorError::io(path, error)),
        }
    }

    pub fn read(&self, path: &str) -> Result<Option<String>, GeneratorError> {
        match self.staged.get(path) {
            Some(content) => Ok(Some(content.clone())),
            None => self.disk(path),
        }
    }

    pub fn stage(&mut self, path: &str, content: String) {
        self.staged.insert(path.to_string(), content);
    }

    pub fn list(&self, dir: &str) -> Result<Vec<String>, GeneratorError> {
        let entries = match std::fs::read_dir(self.root.join(dir)) {
            Ok(entries) => entries,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(GeneratorError::io(dir, error)),
        };
        let mut paths = Vec::new();
        for entry in entries {
            let entry = entry.map_err(|error| GeneratorError::io(dir, error))?;
            paths.push(format!("{dir}/{}", entry.file_name().to_string_lossy()));
        }
        paths.sort();
        Ok(paths)
    }
}

#[derive(Debug, Default)]
pub struct Plan {
    pub changes: Vec<FileChange>,
    pub warnings: Vec<Warning>,
    pub manifest: Manifest,
}

impl Plan {
    pub fn writes(&self) -> impl Iterator<Item = &FileChange> {
        self.changes
            .iter()
            .filter(|change| change.action != Action::Unchanged && !change.kept)
    }

    pub fn apply(&self, root: &Path) -> Result<(), GeneratorError> {
        for change in self.writes() {
            write(root, &change.path, &change.content)?;
        }
        let manifest = self.manifest.to_json()?;
        if Workspace::new(root).disk(MANIFEST_PATH)?.as_deref() == Some(&manifest) {
            return Ok(());
        }
        write(root, MANIFEST_PATH, &manifest)
    }
}

fn write(root: &Path, path: &str, content: &str) -> Result<(), GeneratorError> {
    let target = root.join(path);
    let parent = target.parent().unwrap_or(root);
    std::fs::create_dir_all(parent)
        .and_then(|()| std::fs::write(&target, content))
        .map_err(|error| GeneratorError::io(path, error))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn change(path: &str, action: Action, kept: bool) -> FileChange {
        FileChange {
            path: path.into(),
            kind: "model".into(),
            entity: Some("Post".into()),
            action,
            kept,
            content: format!("{path}\n"),
        }
    }

    #[test]
    fn classifies_against_the_disk() {
        assert_eq!(classify(None, "a\n"), Action::Create);
        assert_eq!(classify(Some("a\n"), "a\n"), Action::Unchanged);
        assert_eq!(classify(Some("b\n"), "a\n"), Action::Update);
    }

    #[test]
    fn staged_content_shadows_the_disk() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.rs"), "disk\r\n").unwrap();
        let mut workspace = Workspace::new(dir.path());
        assert_eq!(workspace.read("a.rs").unwrap().as_deref(), Some("disk\n"));
        workspace.stage("a.rs", "staged\n".into());
        assert_eq!(workspace.read("a.rs").unwrap().as_deref(), Some("staged\n"));
        assert_eq!(workspace.disk("a.rs").unwrap().as_deref(), Some("disk\n"));
        assert_eq!(workspace.disk("missing.rs").unwrap(), None);
    }

    #[test]
    fn an_unreadable_file_is_an_error_not_a_missing_file() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.rs"), [0xff, 0xfe]).unwrap();
        let error = Workspace::new(dir.path()).disk("a.rs").unwrap_err();
        assert_eq!(error.code(), "io_error");
        assert!(error.to_string().starts_with("a.rs: "), "{error}");
    }

    #[test]
    fn lists_a_directory_in_order() {
        let dir = tempfile::tempdir().unwrap();
        let workspace = Workspace::new(dir.path());
        assert!(workspace.list("migrations").unwrap().is_empty());
        std::fs::create_dir(dir.path().join("migrations")).unwrap();
        for name in ["b.rs", "a.rs"] {
            std::fs::write(dir.path().join("migrations").join(name), "").unwrap();
        }
        assert_eq!(
            workspace.list("migrations").unwrap(),
            ["migrations/a.rs", "migrations/b.rs"]
        );
    }

    #[test]
    fn apply_writes_only_what_changes_then_the_manifest() {
        let dir = tempfile::tempdir().unwrap();
        let mut plan = Plan {
            changes: vec![
                change("src/a.rs", Action::Create, false),
                change("src/b.rs", Action::Update, false),
                change("src/c.rs", Action::Update, true),
                change("src/d.rs", Action::Unchanged, false),
            ],
            ..Plan::default()
        };
        plan.apply(dir.path()).unwrap();
        let exists = |path: &str| dir.path().join(path).exists();
        assert!(exists("src/a.rs") && exists("src/b.rs") && exists(MANIFEST_PATH));
        assert!(!exists("src/c.rs") && !exists("src/d.rs"));
        assert_eq!(plan.writes().count(), 2);

        std::fs::remove_file(dir.path().join(MANIFEST_PATH)).unwrap();
        plan.changes = vec![change("src/a.rs/e.rs", Action::Create, false)];
        let error = plan.apply(dir.path()).unwrap_err();
        assert!(error.to_string().starts_with("src/a.rs/e.rs: "), "{error}");
        assert!(!exists(MANIFEST_PATH));
    }

    #[test]
    fn serializes_like_protocol_1() {
        let json = serde_json::to_value(change("src/c.rs", Action::Update, true)).unwrap();
        assert_eq!(
            json,
            serde_json::json!({ "path": "src/c.rs", "kind": "model", "entity": "Post", "action": "update", "kept": true })
        );
        let json = serde_json::to_value(change("src/a.rs", Action::Create, false)).unwrap();
        assert!(json.get("kept").is_none());
    }
}
