use std::collections::BTreeSet;
use std::path::Path;

use chrono::NaiveDateTime;

use crate::error::not_in_schema;
use crate::graph::{Graph, USER, resolve};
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
    pub whole_schema: bool,
    pub force: bool,
    pub dry_run: bool,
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
    let mut locks = root.ancestors().map(|folder| folder.join("Cargo.lock"));
    let lock = locks.find_map(|lock| std::fs::read_to_string(lock).ok());
    let lock = lock.unwrap_or_default();
    let mut lines = lock.lines().skip_while(|line| *line != r#"name = "laravel-rust""#);
    let version = lines.nth(1).and_then(|line| line.strip_prefix("version = "));
    Ok(version.map(|version| version.trim_matches('"').to_string()))
}

pub fn generate(root: &Path, request: GenerateRequest) -> Result<Plan, GeneratorError> {
    let version = detect(root)?;
    let mut manifest = Manifest::load(root)?;
    let mut previous = manifest.clone();
    let before = resolve(manifest.entities.values().cloned().collect()).ok();
    let targets: Vec<String> = request.entities.iter().map(|entity| entity.name.clone()).collect();
    for entity in request.entities {
        manifest.entities.insert(entity.name.clone(), entity);
    }
    let entities: Vec<Entity> = manifest.entities.values().cloned().collect();
    let outside: Vec<&Entity> = entities
        .iter()
        .filter(|entity| request.whole_schema && !targets.contains(&entity.name))
        .collect();
    let graph = resolve(entities.clone()).map_err(|error| explain(error, &entities, &outside))?;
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
    for entity in outside {
        let related = |name: &&String| {
            let mut relations = entity.relations.iter();
            *name != USER && relations.any(|relation| relation.target() == *name)
        };
        let related: Vec<&str> = targets.iter().filter(related).map(String::as_str).collect();
        if !related.is_empty() {
            let message = format!("{} to {}", not_in_schema(&entity.name), related.join(", "));
            warnings.push(Warning::new("entity_not_in_schema", message));
        }
    }

    let mut workspace = Workspace::new(root);
    let migrations = Migrations::read(&workspace)?;
    let tables: Vec<&Table> = output.files.iter().filter_map(|file| file.table.as_ref()).collect();
    let paths = migrations.place(&tables, &manifest, request.stamp);
    warnings.extend(migrations.check_order(&tables, &paths));
    for (table, path) in &paths {
        manifest.follow_migration(table, path);
        previous.follow_migration(table, path);
    }
    warnings.extend(migrations.unused(&manifest, &paths));

    let mut advised = BTreeSet::new();
    let mut changes = Vec::new();
    for file in output.files {
        let path = file
            .table
            .as_ref()
            .map_or(file.path, |table| paths[&table.name].clone());
        let entity = &file.owners[0];
        let targeted = file.owners.iter().any(|owner| targets.contains(owner));
        let force = targeted && request.force;
        let disk = workspace.disk(&path)?;
        let action = classify(disk.as_deref(), &file.content);
        let known = manifest.files.get(&path).map(|tracked| tracked.hash.as_str());
        let is_new = known != Some(hash(&file.content).as_str());
        let kept = match (&disk, known) {
            _ if action == Action::Unchanged => false,
            (Some(current), Some(known)) if force || known == hash(current) => false,
            (Some(_), Some(_)) if !targeted && !is_new => continue,
            (Some(_), Some(_)) => true,
            (None, Some(_)) | (Some(_), None) if !targeted => continue,
            _ => {
                if let Some(table) = &file.table
                    && let Some(existing) = migrations.creator_of(&table.name)
                {
                    return Err(GeneratorError::TableExists {
                        entity: entity.clone(),
                        table: table.name.clone(),
                        path: existing.to_string(),
                    });
                }
                if disk.is_some() && !force {
                    return Err(GeneratorError::UntrackedFile(path));
                }
                false
            }
        };
        if kept {
            let mut message = format!("{path} was edited by hand and kept");
            if is_new {
                message += ", so it misses the new version";
            }
            if advised.insert(entity.clone()) {
                message += if request.dry_run {
                    ". Run the command without --dry-run first, then "
                } else {
                    ". "
                };
                message += &format!(
                    "'cargo fullapi {entity} --force' replaces the files of {entity} and loses your edits, \
                     policies included. 'cargo fullapi {entity} --force --dry-run --json' shows the new content first"
                );
            }
            warnings.push(Warning::new("modified_file_kept", message));
        } else if file.table.is_some() && action == Action::Update {
            let message =
                format!("{path} changed, if it already ran, 'laravel migrate:fresh' applies it and drops all data");
            warnings.push(Warning::new("migration_changed", message));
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
        previous,
        manifest,
    })
}

fn explain(error: GeneratorError, entities: &[Entity], outside: &[&Entity]) -> GeneratorError {
    let message = error.to_string();
    let is_asked = |suspect: &Entity| {
        let mut run = entities.iter().filter(|entity| !outside.contains(entity));
        run.any(|entity| {
            entity
                .relations
                .iter()
                .any(|relation| relation.target() == suspect.name)
        })
    };
    let takes_part = |suspect: &&&Entity| {
        let others = entities.iter().filter(|entity| entity.name != suspect.name);
        let without = resolve(others.cloned().collect()).err();
        without.is_none_or(|error| error.to_string() != message)
    };
    match outside.iter().filter(|entity| !is_asked(entity)).find(takes_part) {
        Some(entity) => GeneratorError::NotInSchema {
            entity: entity.name.clone(),
            error: Box::new(error),
        },
        None => error,
    }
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
        if !self.warnings.contains(&warning) {
            self.warnings.push(warning);
        }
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
