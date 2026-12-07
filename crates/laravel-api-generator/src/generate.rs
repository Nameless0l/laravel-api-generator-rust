use std::path::Path;

use chrono::NaiveDateTime;

use crate::graph::{Graph, resolve};
use crate::manifest::{Manifest, hash};
use crate::migrations::Migrations;
use crate::naming::names;
use crate::patch::{Patch, register_handler, register_model, register_resource, register_seeder};
use crate::render::{format_rust, render};
use crate::view::Table;
use crate::workspace::{Action, FileChange, Plan, Workspace, classify};
use crate::{Entity, GeneratorError, Warning};

const MODELS: &str = "src/models/mod.rs";
const HANDLERS: &str = "src/http/handlers/mod.rs";
const ROUTES: &str = "src/routes/api.rs";
const SEEDERS: &str = "database/seeders/mod.rs";

#[derive(Debug)]
pub struct GenerateRequest {
    pub entities: Vec<Entity>,
    pub warnings: Vec<Warning>,
    pub force: bool,
    pub stamp: NaiveDateTime,
}

pub fn detect(root: &Path) -> Result<Option<String>, GeneratorError> {
    let not_an_app = || GeneratorError::NotALaravelRustApp(root.to_path_buf());
    let cargo = std::fs::read_to_string(root.join("Cargo.toml")).map_err(|_| not_an_app())?;
    let is_dependency = |line: &str| {
        let line = line.replace(' ', "");
        let key = line.strip_prefix("laravel-rust");
        key.is_some_and(|rest| rest.starts_with(['=', '.']))
            || line.starts_with("[dependencies.laravel-rust]")
            || line.contains(r#"package="laravel-rust""#)
    };
    if !cargo.lines().any(is_dependency) {
        return Err(not_an_app());
    }
    let lock = std::fs::read_to_string(root.join("Cargo.lock")).unwrap_or_default();
    let mut lines = lock.lines().skip_while(|line| *line != r#"name = "laravel-rust""#);
    let version = lines.nth(1).and_then(|line| line.strip_prefix("version = "));
    Ok(version.map(|version| version.trim_matches('"').to_string()))
}

pub fn generate(root: &Path, request: GenerateRequest) -> Result<Plan, GeneratorError> {
    let version = detect(root)?;
    let mut manifest = Manifest::load(root)?;
    let before = resolve(manifest.entities.values().cloned().collect()).ok();
    let targets: Vec<String> = request.entities.iter().map(|entity| entity.name.clone()).collect();
    for entity in request.entities {
        manifest.entities.insert(entity.name.clone(), entity);
    }
    let graph = resolve(manifest.entities.values().cloned().collect())?;
    let output = render(&graph, root)?;

    let mut warnings = request.warnings;
    if let Some(version) = version.as_ref().filter(|version| !version.starts_with("0.2.")) {
        let message = format!(
            "laravel-rust {version} is installed and cargo fullapi {} writes code for 0.2, check that it compiles",
            env!("CARGO_PKG_VERSION")
        );
        warnings.push(Warning::new("unsupported_version", message));
    }
    let concerns_run = |warning: &&Warning| warning.entity.as_ref().is_none_or(|entity| targets.contains(entity));
    warnings.extend(
        graph
            .warnings
            .iter()
            .chain(&output.warnings)
            .filter(concerns_run)
            .cloned(),
    );

    let mut workspace = Workspace::new(root);
    let migrations = Migrations::read(&workspace)?;
    let tables: Vec<&Table> = output.files.iter().filter_map(|file| file.table.as_ref()).collect();
    let paths = migrations.place(&tables, &manifest, request.stamp);
    warnings.extend(migrations.check_order(&tables, &paths));
    for (table, path) in &paths {
        manifest.follow_migration(table, path);
    }

    let mut changes = Vec::new();
    for file in output.files {
        let path = file
            .table
            .as_ref()
            .map_or(file.path, |table| paths[&table.name].clone());
        let entity = &file.owners[0];
        let targeted = file.owners.iter().any(|owner| targets.contains(owner));
        let disk = workspace.disk(&path)?;
        let action = classify(disk.as_deref(), &file.content);
        let known = manifest.files.get(&path).map(|tracked| tracked.hash.as_str());
        let kept = match (&disk, known) {
            (None, Some(_)) if !targeted => continue,
            (Some(current), known) if action == Action::Update && !(targeted && request.force) => match known {
                Some(known) if known == hash(current) => false,
                Some(known) if !targeted && known == hash(&file.content) => continue,
                Some(_) => true,
                None if targeted => return Err(GeneratorError::UntrackedFile(path)),
                None => continue,
            },
            _ => false,
        };
        if kept {
            let message = format!("{path} was edited by hand and kept, 'cargo fullapi {entity} --force' replaces it");
            warnings.push(Warning::new("modified_file_kept", message));
        } else if let Some(table) = &file.table {
            let table = &table.name;
            if action == Action::Update {
                let message =
                    format!("{path} changed, if it already ran, 'laravel migrate:fresh' applies it and drops all data");
                warnings.push(Warning::new("migration_changed", message));
            }
            if let Some(existing) = migrations.creator_of(table).filter(|_| action == Action::Create) {
                return Err(GeneratorError::TableExists {
                    entity: entity.clone(),
                    table: table.clone(),
                    path: existing.to_string(),
                });
            }
        }
        manifest.record(&path, entity, file.kind, &file.content);
        if !kept {
            workspace.stage(&path, file.content.clone());
        }
        if targeted || action != Action::Unchanged {
            changes.push(FileChange {
                path,
                kind: file.kind.to_string(),
                entity: Some(entity.clone()),
                action,
                kept,
                content: file.content,
            });
        }
    }

    let mut shared = Shared {
        root,
        workspace,
        warnings,
    };
    shared.register(&graph, before.as_ref(), &targets, &changes)?;
    changes.extend(shared.changes()?);
    changes.sort_by(|a, b| a.path.cmp(&b.path));
    manifest.laravel_rust = version;
    Ok(Plan {
        changes,
        warnings: shared.warnings,
        manifest,
    })
}

struct Shared<'a> {
    root: &'a Path,
    workspace: Workspace,
    warnings: Vec<Warning>,
}

impl Shared<'_> {
    fn register(
        &mut self,
        graph: &Graph,
        before: Option<&Graph>,
        targets: &[String],
        changes: &[FileChange],
    ) -> Result<(), GeneratorError> {
        let root = self.root;
        for entity in &graph.entities {
            let names = names(&entity.name);
            let targeted = targets.contains(&entity.name);
            let exports = graph.exports(entity);
            let mut stale = before
                .and_then(|graph| Some(graph.exports(graph.entity(&entity.name)?)))
                .unwrap_or_default();
            let model = format!("src/models/{}.rs", names.file);
            if targeted || (stale != exports && self.workspace.read(&model)?.is_some()) {
                let kept = changes.iter().any(|change| change.path == model && change.kept);
                stale.retain(|name| !kept && !exports.contains(name));
                self.patch(MODELS, |content| {
                    register_model(content, &names.file, &exports, &stale, |statement| {
                        format_rust(statement, root)
                    })
                })?;
            }
            if targeted {
                self.patch(HANDLERS, |content| register_handler(content, &names.table))?;
                self.patch(ROUTES, |content| {
                    register_resource(content, &names.table, &names.resource())
                })?;
                self.patch(SEEDERS, |content| register_seeder(content, &names.table))?;
            }
        }
        Ok(())
    }

    fn patch(&mut self, path: &str, apply: impl Fn(&str) -> Patch) -> Result<(), GeneratorError> {
        let content = self.workspace.read(path)?;
        let instruction = match apply(content.as_deref().unwrap_or_default()) {
            Patch::Present => return Ok(()),
            Patch::Applied(next) if content.is_some() => {
                self.workspace.stage(path, next);
                return Ok(());
            }
            Patch::Applied(next) => {
                let lines: Vec<&str> = next.split_whitespace().collect();
                format!("the file is missing, declare `{}` in its place", lines.join(" "))
            }
            Patch::Missing(instruction) => instruction,
        };
        let warning = Warning::new("anchor_not_found", format!("{path}: {instruction}"));
        self.warnings.push(warning);
        Ok(())
    }

    fn changes(&self) -> Result<Vec<FileChange>, GeneratorError> {
        let mut changes = Vec::new();
        for path in [MODELS, HANDLERS, ROUTES, SEEDERS] {
            if let Some(content) = self.workspace.read(path)? {
                changes.push(FileChange {
                    path: path.to_string(),
                    kind: "shared".to_string(),
                    entity: None,
                    action: classify(self.workspace.disk(path)?.as_deref(), &content),
                    kept: false,
                    content,
                });
            }
        }
        Ok(changes)
    }
}
