use std::collections::BTreeMap;
use std::fs::File;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::manifest::{MANIFEST_PATH, Manifest, hash};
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
        Some(current) if hash(current) == hash(content) => Action::Unchanged,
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
            Ok(text) => Ok(Some(text)),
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
    pub previous: Manifest,
    pub manifest: Manifest,
}

impl Plan {
    pub fn writes(&self) -> impl Iterator<Item = &FileChange> {
        self.changes
            .iter()
            .filter(|change| change.action != Action::Unchanged && !change.kept)
    }

    pub fn apply(&self, root: &Path) -> Result<(), GeneratorError> {
        let (shared, generated): (Vec<_>, Vec<_>) = self.writes().partition(|change| change.entity.is_none());
        let changes = [generated, shared].concat();
        let mut staged = Staged::default();
        for change in &changes {
            staged.add(root, &change.path, &change.content)?;
        }
        let manifest = self.manifest.to_json()?;
        let recorded = Workspace::new(root).disk(MANIFEST_PATH)?;
        if classify(recorded.as_deref(), &manifest) != Action::Unchanged {
            staged.add(root, MANIFEST_PATH, &manifest)?;
        }

        for (written, file) in staged.files.iter().enumerate() {
            let Err(source) = std::fs::rename(&file.temporary, &file.target) else {
                continue;
            };
            let path = file.path.clone();
            if written == 0 {
                return Err(GeneratorError::io(path, source));
            }
            let _ = self.record(root, &changes[..written]);
            return Err(GeneratorError::HalfWritten { path, source, written });
        }
        Ok(())
    }

    fn record(&self, root: &Path, written: &[&FileChange]) -> Result<(), GeneratorError> {
        let generated = written.iter().filter_map(|change| {
            let file = self.manifest.files.get(&change.path)?;
            Some((change.path.clone(), file.clone()))
        });
        let mut manifest = self.previous.clone();
        manifest.files.extend(generated);
        let mut staged = Staged::default();
        staged.add(root, MANIFEST_PATH, &manifest.to_json()?)?;
        let file = &staged.files[0];
        std::fs::rename(&file.temporary, &file.target).map_err(|error| GeneratorError::io(MANIFEST_PATH, error))
    }
}

#[derive(Default)]
struct Staged {
    files: Vec<StagedFile>,
    folders: Vec<PathBuf>,
}

struct StagedFile {
    path: String,
    temporary: PathBuf,
    target: PathBuf,
}

impl Staged {
    fn add(&mut self, root: &Path, path: &str, content: &str) -> Result<(), GeneratorError> {
        self.write(path, follow_links(root.join(path)), content)
            .map_err(|error| GeneratorError::io(path, error))
    }

    fn write(&mut self, path: &str, target: PathBuf, content: &str) -> std::io::Result<()> {
        if let Some(folder) = target.parent() {
            let missing: Vec<&Path> = folder.ancestors().take_while(|folder| !folder.exists()).collect();
            self.folders.extend(missing.into_iter().rev().map(Path::to_path_buf));
            std::fs::create_dir_all(folder)?;
        }
        let permissions = match File::options().write(true).open(&target) {
            Ok(file) => Some(file.metadata()?.permissions()),
            Err(error) if error.kind() == ErrorKind::NotFound => None,
            Err(error) => return Err(error),
        };
        let mut temporary = target.clone().into_os_string();
        temporary.push(".fullapi");
        let temporary = PathBuf::from(temporary);
        self.files.push(StagedFile {
            path: path.to_string(),
            temporary: temporary.clone(),
            target,
        });
        std::fs::write(&temporary, content)?;
        permissions.map_or(Ok(()), |permissions| std::fs::set_permissions(&temporary, permissions))
    }
}

impl Drop for Staged {
    fn drop(&mut self) {
        for file in &self.files {
            let _ = std::fs::remove_file(&file.temporary);
        }
        for folder in self.folders.iter().rev() {
            let _ = std::fs::remove_dir(folder);
        }
    }
}

fn follow_links(path: PathBuf) -> PathBuf {
    match std::fs::read_link(&path) {
        Ok(link) => follow_links(path.with_file_name(link)),
        Err(_) => path,
    }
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
        assert_eq!(classify(Some("a\r\n"), "a\n"), Action::Unchanged);
        assert_eq!(classify(Some("b\n"), "a\n"), Action::Update);
    }

    #[test]
    fn staged_content_shadows_the_disk() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.rs"), "disk\r\n").unwrap();
        let mut workspace = Workspace::new(dir.path());
        assert_eq!(workspace.read("a.rs").unwrap().as_deref(), Some("disk\r\n"));
        workspace.stage("a.rs", "staged\n".into());
        assert_eq!(workspace.read("a.rs").unwrap().as_deref(), Some("staged\n"));
        assert_eq!(workspace.disk("a.rs").unwrap().as_deref(), Some("disk\r\n"));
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

    fn tree(root: &Path) -> Vec<String> {
        let mut paths = Vec::new();
        for entry in std::fs::read_dir(root).unwrap() {
            let path = entry.unwrap().path();
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            if path.is_dir() {
                paths.extend(tree(&path).into_iter().map(|inner| format!("{name}/{inner}")));
                paths.push(format!("{name}/"));
            } else {
                paths.push(format!("{name}: {}", std::fs::read_to_string(&path).unwrap()));
            }
        }
        paths.sort();
        paths
    }

    fn plan(paths: &[&str]) -> Plan {
        Plan {
            changes: paths.iter().map(|path| change(path, Action::Update, false)).collect(),
            ..Plan::default()
        }
    }

    #[test]
    fn a_write_that_fails_changes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("src")).unwrap();
        std::fs::write(dir.path().join("src/a.rs"), "mine\n").unwrap();
        std::fs::write(dir.path().join("tests"), "a file\n").unwrap();
        let before = tree(dir.path());

        let plan = plan(&["src/a.rs", "src/new/b.rs", "src/new/c.rs", "tests/a.rs"]);
        let error = plan.apply(dir.path()).unwrap_err();
        assert!(error.to_string().starts_with("tests/a.rs: "), "{error}");
        assert_eq!(tree(dir.path()), before);
    }

    #[test]
    fn a_read_only_file_stops_the_run_before_the_first_change() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["a.rs", "b.rs"] {
            std::fs::write(dir.path().join(name), "mine\n").unwrap();
        }
        let before = tree(dir.path());
        let protected = dir.path().join("b.rs");
        let writable = std::fs::metadata(&protected).unwrap().permissions();
        let mut read_only = writable.clone();
        read_only.set_readonly(true);
        std::fs::set_permissions(&protected, read_only).unwrap();

        let error = plan(&["a.rs", "b.rs"]).apply(dir.path()).unwrap_err();
        std::fs::set_permissions(&protected, writable).unwrap();
        assert!(error.to_string().starts_with("b.rs: "), "{error}");
        assert_eq!(tree(dir.path()), before);
    }

    #[test]
    fn a_rename_that_fails_says_what_was_written_and_records_it() {
        let dir = tempfile::tempdir().unwrap();
        let mut plan = plan(&["a.rs", "b.rs", "c.rs", "c.rs/blocks_it.rs"]);
        plan.previous.record("b.rs", "Post", "model", "old\n");
        plan.previous.record("c.rs", "Post", "model", "old\n");
        for path in ["a.rs", "b.rs", "c.rs"] {
            plan.manifest.record(path, "Post", "model", &format!("{path}\n"));
        }
        let error = plan.apply(dir.path()).unwrap_err();
        assert_eq!(error.code(), "io_error");
        let message = error.to_string();
        assert!(message.starts_with("c.rs: "), "{message}");
        assert!(
            message.ends_with(", 2 files were written, run the command again"),
            "{message}"
        );

        let recorded = Manifest::load(dir.path()).unwrap().files;
        let hashes: Vec<(&str, &str)> = recorded
            .iter()
            .map(|(path, file)| (path.as_str(), file.hash.as_str()))
            .collect();
        assert_eq!(
            hashes,
            [
                ("a.rs", hash("a.rs\n").as_str()),
                ("b.rs", &hash("b.rs\n")),
                ("c.rs", &hash("old\n"))
            ]
        );
        std::fs::remove_dir_all(dir.path().join(".api-generator")).unwrap();
        assert_eq!(tree(dir.path()), ["a.rs: a.rs\n", "b.rs: b.rs\n"]);
    }

    #[test]
    fn the_shared_files_are_written_after_the_files_they_declare() {
        let dir = tempfile::tempdir().unwrap();
        let mut plan = plan(&["a.rs", "b.rs", "c.rs", "c.rs/blocks_it.rs"]);
        plan.changes[0].entity = None;
        assert!(plan.apply(dir.path()).is_err());
        std::fs::remove_dir_all(dir.path().join(".api-generator")).unwrap();
        assert_eq!(tree(dir.path()), ["b.rs: b.rs\n"]);
    }

    #[test]
    fn a_link_is_written_through_and_the_permissions_stay() {
        #[cfg(unix)]
        use std::os::unix::fs::symlink;
        #[cfg(windows)]
        use std::os::windows::fs::symlink_file as symlink;

        let dir = tempfile::tempdir().unwrap();
        let [real, link] = ["real.rs", "src/a.rs"].map(|path| dir.path().join(path));
        std::fs::create_dir(dir.path().join("src")).unwrap();
        std::fs::write(&real, "old\n").unwrap();
        #[cfg(unix)]
        std::fs::set_permissions(&real, std::os::unix::fs::PermissionsExt::from_mode(0o750)).unwrap();
        if symlink("../real.rs", &link).is_err() {
            return;
        }
        plan(&["src/a.rs"]).apply(dir.path()).unwrap();
        assert!(link.is_symlink());
        assert_eq!(std::fs::read_to_string(&real).unwrap(), "src/a.rs\n");
        #[cfg(unix)]
        {
            let mode = std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(&real).unwrap().permissions());
            assert_eq!(mode & 0o777, 0o750);
        }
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
