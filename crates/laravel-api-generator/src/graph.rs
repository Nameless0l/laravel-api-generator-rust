use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;

use crate::naming::{self, RESERVED_TYPES, names, plural, rust_ident};
use crate::rules::{LONGEST_UNIQUE, needs_bigint};
use crate::{Entity, FieldType, GeneratorError, Relation, RelationKind, Warning};

pub const USER: &str = "User";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyType {
    U64,
    I32,
    I64,
    Uuid,
    Text,
}

impl KeyType {
    pub fn rust(self) -> &'static str {
        match self {
            Self::U64 => "u64",
            Self::I32 => "i32",
            Self::I64 => "i64",
            Self::Uuid => "Uuid",
            Self::Text => "String",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Key {
    pub name: String,
    pub ty: KeyType,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Morph {
    pub name: String,
    pub parents: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Link {
    Required,
    Optional,
    Loose,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Parent {
    pub relation: String,
    pub target: String,
    pub column: String,
    pub key: Key,
    pub link: Link,
}

type Keys = BTreeMap<String, Key>;

#[derive(Debug)]
pub struct Graph {
    pub entities: Vec<Entity>,
    pub warnings: Vec<Warning>,
    keys: Keys,
    morphs: BTreeMap<String, Morph>,
    optional: BTreeSet<String>,
}

impl Graph {
    pub fn entity(&self, name: &str) -> Option<&Entity> {
        self.entities.iter().find(|entity| entity.name == name)
    }

    pub fn key(&self, entity: &str) -> &Key {
        &self.keys[entity]
    }

    pub fn morph(&self, child: &str, relation: &Relation) -> &Morph {
        &self.morphs[&label(child, relation)]
    }

    pub fn precedes(&self, first: &str, second: &str) -> bool {
        let position = |name: &str| self.entities.iter().position(|entity| entity.name == name);
        position(first) < position(second)
    }

    pub fn parents(&self, entity: &Entity) -> Vec<Parent> {
        let parent = |relation: &Relation| {
            let target = relation.target();
            let link = if target != entity.name && !self.precedes(target, &entity.name) {
                Link::Loose
            } else if target == entity.name || self.optional.contains(&label(&entity.name, relation)) {
                Link::Optional
            } else {
                Link::Required
            };
            Parent {
                relation: relation.name.clone(),
                target: target.to_string(),
                column: relation.foreign_key.clone().unwrap_or_default(),
                key: self.key(target).clone(),
                link,
            }
        };
        of_kind(&entity.relations, RelationKind::BelongsTo)
            .map(parent)
            .collect()
    }

    pub fn exports(&self, entity: &Entity) -> Vec<String> {
        let mut types = own_types(entity);
        let morphs = of_kind(&entity.relations, RelationKind::MorphTo);
        types.extend(morphs.map(|relation| self.morph(&entity.name, relation).name.clone()));
        types.sort();
        types
    }
}

pub fn ids_field(relation: &Relation) -> String {
    format!("{}_ids", naming::singular(&naming::snake(&relation.name)))
}

pub fn resolve(entities: Vec<Entity>) -> Result<Graph, GeneratorError> {
    let mut warnings = Vec::new();
    let mut entities = admit_user(entities, &mut warnings);
    for field in entities.iter_mut().flat_map(|entity| &mut entity.fields) {
        if needs_bigint(field) {
            field.ty = FieldType::Bigint;
        }
        if field.unique && field.ty == FieldType::Text {
            field.ty = FieldType::String;
            field.rules.push(format!("max:{LONGEST_UNIQUE}"));
        }
    }
    let keys: Keys = entities
        .iter()
        .map(|entity| (entity.name.clone(), key_of(entity)))
        .collect();

    check_targets(&entities)?;
    name_foreign_keys(&mut entities, &keys);
    name_pivots(&mut entities);
    add_inverses(&mut entities);
    name_foreign_keys(&mut entities, &keys);
    pair_foreign_keys(&mut entities, &keys)?;
    warnings.extend(skipped_inverses(&entities));
    let optional = absorb_foreign_key_fields(&mut entities, &mut warnings)?;
    let morphs = resolve_morphs(&mut entities, &keys)?;

    entities.retain(|entity| entity.name != USER);
    let mut graph = Graph {
        entities: sort(entities, &morphs),
        warnings,
        keys,
        morphs,
        optional,
    };
    check_names(&graph)?;

    for entity in &graph.entities {
        for parent in graph
            .parents(entity)
            .into_iter()
            .filter(|parent| parent.link == Link::Loose)
        {
            let message = format!(
                "{}.{}: {} and {} depend on each other, so '{}' is nullable and has no database constraint",
                entity.name, parent.relation, entity.name, parent.target, parent.column
            );
            graph
                .warnings
                .push(Warning::about(&entity.name, "circular_relation", message));
        }
    }
    Ok(graph)
}

fn admit_user(mut entities: Vec<Entity>, warnings: &mut Vec<Warning>) -> Vec<Entity> {
    match entities.iter_mut().find(|entity| entity.name == USER) {
        Some(user) => {
            let message = "User: the application already has this model, add these fields to it by hand";
            warnings.push(Warning::about(USER, "user_not_generated", message));
            user.fields.clear();
            user.relations
                .retain(|relation| !matches!(relation.kind, RelationKind::BelongsTo | RelationKind::MorphTo));
        }
        None => entities.push(Entity::new(USER, Vec::new())),
    }
    for entity in &mut entities {
        entity.relations.retain(|relation| {
            let supported = relation.target() != USER
                || matches!(relation.kind, RelationKind::BelongsTo | RelationKind::BelongsToMany);
            if !supported {
                let message = format!(
                    "{}: the generator does not change the users table, add this relation by hand",
                    label(&entity.name, relation)
                );
                warnings.push(Warning::about(&entity.name, "user_not_generated", message));
            }
            supported
        });
    }
    entities
}

fn key_of(entity: &Entity) -> Key {
    match entity.fields.iter().find(|field| field.primary) {
        Some(field) => Key {
            name: field.name.clone(),
            ty: match field.ty {
                FieldType::Uuid => KeyType::Uuid,
                FieldType::Integer => KeyType::I32,
                FieldType::Bigint => KeyType::I64,
                _ => KeyType::Text,
            },
        },
        None => Key {
            name: "id".into(),
            ty: KeyType::U64,
        },
    }
}

fn check_targets(entities: &[Entity]) -> Result<(), GeneratorError> {
    for (owner, relation) in all_relations(entities) {
        let target = relation.target();
        if relation.kind != RelationKind::MorphTo && !entities.iter().any(|entity| entity.name == target) {
            let reason = format!("'{target}' is not defined, add it to the schema or fix its name");
            return Err(invalid(&owner, &relation, reason));
        }
        if relation.kind == RelationKind::BelongsToMany && target == owner {
            let reason = "a belongsToMany between an entity and itself is not supported, write it by hand";
            return Err(invalid(&owner, &relation, reason));
        }
    }
    Ok(())
}

fn name_foreign_keys(entities: &mut [Entity], keys: &Keys) {
    for relation in entities.iter_mut().flat_map(|entity| &mut entity.relations) {
        if relation.kind == RelationKind::BelongsTo && relation.foreign_key.is_none() {
            relation.foreign_key = Some(naming::foreign_key(&relation.name, &keys[relation.target()].name));
        }
    }
}

fn name_pivots(entities: &mut [Entity]) {
    let declared = all_relations(entities);
    for entity in entities {
        let own: Vec<Option<String>> = entity
            .relations
            .iter()
            .map(|relation| relation.pivot_table.clone())
            .collect();
        for relation in &mut entity.relations {
            if relation.kind != RelationKind::BelongsToMany || relation.pivot_table.is_some() {
                continue;
            }
            let other_side = declared.iter().find(|(owner, other)| {
                owner == relation.target() && other.target() == entity.name && !own.contains(&other.pivot_table)
            });
            relation.pivot_table = other_side
                .and_then(|(_, other)| other.pivot_table.clone())
                .or_else(|| Some(naming::pivot_table(&entity.name, relation.target())));
        }
    }
}

fn add_inverses(entities: &mut [Entity]) {
    for (owner, relation) in all_relations(entities) {
        let snake = naming::snake(&owner);
        let (name, kind) = match relation.kind {
            RelationKind::BelongsTo => (plural(&snake), RelationKind::HasMany),
            RelationKind::HasOne | RelationKind::HasMany => (snake, RelationKind::BelongsTo),
            RelationKind::BelongsToMany => (plural(&snake), RelationKind::BelongsToMany),
            _ => continue,
        };
        let Some(target) = entities.iter_mut().find(|entity| entity.name == relation.target()) else {
            continue;
        };
        let paired = target
            .relations
            .iter()
            .any(|other| other.target() == owner && is_inverse(&relation, other));
        let relations = target.relations.iter().map(|other| &other.name);
        let mut used = relations.chain(target.fields.iter().map(|field| &field.name));
        if !paired && !used.any(|used| rust_ident(used) == rust_ident(&name)) {
            target.relations.push(Relation {
                foreign_key: relation.foreign_key,
                pivot_table: relation.pivot_table,
                ..Relation::new(&name, kind, Some(owner))
            });
        }
    }
}

fn skipped_inverses(entities: &[Entity]) -> Vec<Warning> {
    let all = all_relations(entities);
    let mut warnings = Vec::new();
    for (owner, relation) in &all {
        let target = relation.target();
        let (kind, setting, value) = match relation.kind {
            RelationKind::BelongsTo => ("hasMany", "foreignKey", &relation.foreign_key),
            RelationKind::BelongsToMany => ("belongsToMany", "pivotTable", &relation.pivot_table),
            _ => continue,
        };
        let paired = all
            .iter()
            .any(|(entity, other)| entity == target && other.target() == owner && is_inverse(relation, other));
        if paired || target == USER {
            continue;
        }
        let name = format!("{}_{}", naming::singular(&relation.name), plural(&naming::snake(owner)));
        let message = format!(
            "{}: {target} has no relation back, add one to it such as '{name}: {{ type: {kind}, model: {owner}, {setting}: {} }}'",
            label(owner, relation),
            value.as_deref().unwrap_or_default()
        );
        warnings.push(Warning::about(owner, "skipped_inverse", message));
    }
    warnings
}

fn is_inverse(relation: &Relation, other: &Relation) -> bool {
    match (relation.kind, other.kind) {
        (RelationKind::BelongsTo, RelationKind::HasOne | RelationKind::HasMany) => {
            other.foreign_key.is_none() || relation.foreign_key == other.foreign_key
        }
        (RelationKind::HasOne | RelationKind::HasMany, RelationKind::BelongsTo) => {
            relation.foreign_key.is_none() || relation.foreign_key == other.foreign_key
        }
        (RelationKind::BelongsToMany, RelationKind::BelongsToMany) => relation.pivot_table == other.pivot_table,
        _ => false,
    }
}

fn pair_foreign_keys(entities: &mut [Entity], keys: &Keys) -> Result<(), GeneratorError> {
    let declared = all_relations(entities);
    for entity in entities {
        let default = naming::foreign_key(&naming::snake(&entity.name), &keys[&entity.name].name);
        for relation in &mut entity.relations {
            if !matches!(relation.kind, RelationKind::HasOne | RelationKind::HasMany) {
                continue;
            }
            let columns: Vec<&String> = declared
                .iter()
                .filter(|(child, back)| child == relation.target() && back.target() == entity.name)
                .filter(|(_, back)| back.kind == RelationKind::BelongsTo)
                .filter_map(|(_, back)| back.foreign_key.as_ref())
                .collect();
            let wanted = relation.foreign_key.as_ref().unwrap_or(&default);
            let fallback = columns.first().filter(|_| relation.foreign_key.is_none());
            let Some(column) = columns.iter().find(|column| **column == wanted).or(fallback) else {
                let child = relation.target();
                let reason = format!(
                    "add a belongsTo {} with the foreign key '{wanted}' to '{child}'",
                    entity.name
                );
                return Err(invalid(&entity.name, relation, reason));
            };
            relation.foreign_key = Some(column.to_string());
        }
    }
    Ok(())
}

fn absorb_foreign_key_fields(
    entities: &mut [Entity],
    warnings: &mut Vec<Warning>,
) -> Result<BTreeSet<String>, GeneratorError> {
    let mut optional = BTreeSet::new();
    for entity in entities {
        for (relation, column) in entity.relations.iter().flat_map(own_columns) {
            let Some(index) = entity.fields.iter().position(|field| field.name == column) else {
                continue;
            };
            let field = entity.fields.remove(index);
            if field.primary {
                let reason = format!("its foreign key '{column}' cannot also be the primary key");
                return Err(invalid(&entity.name, relation, reason));
            }
            if field.nullable && relation.kind == RelationKind::BelongsTo {
                optional.insert(label(&entity.name, relation));
            }
            let is_enum = matches!(field.ty, FieldType::Enum(_));
            if field.unique || field.default.is_some() || !field.rules.is_empty() || is_enum {
                let message = format!(
                    "{}.{column}: the relation '{}' creates this column, only 'nullable' was kept from the field",
                    entity.name, relation.name
                );
                warnings.push(Warning::about(&entity.name, "foreign_key_field", message));
            }
        }
    }
    Ok(optional)
}

fn own_columns(relation: &Relation) -> Vec<(&Relation, String)> {
    let columns = match relation.kind {
        RelationKind::BelongsTo => vec![relation.foreign_key.clone().unwrap_or_default()],
        RelationKind::MorphTo => ["type", "id"]
            .map(|part| format!("{}_{part}", naming::snake(&relation.name)))
            .to_vec(),
        _ => Vec::new(),
    };
    columns.into_iter().map(|column| (relation, column)).collect()
}

fn resolve_morphs(entities: &mut [Entity], keys: &Keys) -> Result<BTreeMap<String, Morph>, GeneratorError> {
    let mut children = all_relations(entities);
    children.retain(|(_, relation)| relation.kind == RelationKind::MorphTo);
    let mut types: Vec<String> = entities.iter().flat_map(own_types).collect();
    types.extend(RESERVED_TYPES.iter().map(|ty| ty.to_string()));
    types.extend(
        children
            .iter()
            .map(|(_, relation)| naming::morph_enum_name(&relation.name)),
    );

    let mut owners: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for entity in entities {
        for relation in &mut entity.relations {
            if !matches!(relation.kind, RelationKind::MorphOne | RelationKind::MorphMany) {
                continue;
            }
            let child = relation.target().to_string();
            let of_child = children.iter().filter(|(owner, _)| *owner == child);
            let found: Vec<&str> = of_child.map(|(_, morph)| morph.name.as_str()).collect();
            let wanted = relation
                .morph_name
                .clone()
                .unwrap_or_else(|| format!("{}able", naming::snake(&child)));
            let name = match found.as_slice() {
                [only] if relation.morph_name.is_none() => only.to_string(),
                names if names.contains(&wanted.as_str()) => wanted,
                [] => {
                    let reason = format!("add the relation '{wanted}: morphTo' to '{child}'");
                    return Err(invalid(&entity.name, relation, reason));
                }
                names => {
                    let reason = format!("'{child}' has no morphTo '{wanted}', name one of: {}", names.join(", "));
                    return Err(invalid(&entity.name, relation, reason));
                }
            };
            let parents = owners.entry(format!("{child}.{name}")).or_default();
            if !parents.contains(&entity.name) {
                parents.push(entity.name.clone());
            }
            relation.morph_name = Some(name);
        }
    }

    let mut morphs = BTreeMap::new();
    for (child, relation) in &children {
        let parents = owners.remove(&label(child, relation)).unwrap_or_default();
        let Some(first) = parents.first() else {
            let reason = format!("no entity points to it, add a morphOne or a morphMany toward '{child}'");
            return Err(invalid(child, relation, reason));
        };
        if parents.iter().any(|parent| keys[parent].ty != keys[first].ty) {
            let found: Vec<String> = parents
                .iter()
                .map(|name| format!("{name} has {}", keys[name].ty.rust()))
                .collect();
            let reason = format!("its parents need the same key type, {}", found.join(", "));
            return Err(invalid(child, relation, reason));
        }
        if naming::morph_ident(&relation.name).is_none() {
            let reason = "Laravel Rust already uses this name in every model, choose another one";
            return Err(invalid(child, relation, reason));
        }
        let base = naming::morph_enum_name(&relation.name);
        let shared = types.iter().filter(|ty| **ty == base).count() > 1;
        let name = if shared { format!("{child}{base}") } else { base };
        morphs.insert(label(child, relation), Morph { name, parents });
    }
    Ok(morphs)
}

fn sort(mut remaining: Vec<Entity>, morphs: &BTreeMap<String, Morph>) -> Vec<Entity> {
    let mut sorted = Vec::new();
    while !remaining.is_empty() {
        let position = |entity: &Entity, parent: &str| {
            remaining
                .iter()
                .position(|other| other.name == parent && other.name != entity.name)
        };
        let blocker = |entity: &Entity| {
            of_kind(&entity.relations, RelationKind::BelongsTo).find_map(|parent| position(entity, parent.target()))
        };
        let waits_for_morph = |entity: &Entity| {
            of_kind(&entity.relations, RelationKind::MorphTo).any(|relation| {
                let parents = &morphs[&label(&entity.name, relation)].parents;
                parents.iter().any(|parent| position(entity, parent).is_some())
            })
        };
        let cycle_from = |start: usize| {
            let mut path = vec![start];
            while let Some(next) = blocker(&remaining[path[path.len() - 1]]) {
                if path.contains(&next) {
                    return Some(next);
                }
                path.push(next);
            }
            None
        };
        let next = remaining
            .iter()
            .position(|entity| blocker(entity).is_none() && !waits_for_morph(entity))
            .or_else(|| (0..remaining.len()).find_map(cycle_from))
            .or_else(|| remaining.iter().position(|entity| blocker(entity).is_none()));
        sorted.push(remaining.remove(next.unwrap_or(0)));
    }
    sorted
}

fn check_names(graph: &Graph) -> Result<(), GeneratorError> {
    let mut tables: BTreeMap<String, String> = [("users", USER), ("migrations", "Laravel Rust")]
        .map(|(table, owner)| (table.to_string(), owner.to_string()))
        .into();
    let mut types: BTreeMap<String, String> = RESERVED_TYPES
        .iter()
        .map(|ty| (ty.to_string(), "Laravel Rust".to_string()))
        .collect();
    types.extend([USER.to_string(), format!("{USER}Factory")].map(|ty| (ty, USER.to_string())));

    for entity in &graph.entities {
        claim(&mut tables, names(&entity.name).table, &entity.name)?;
        let generated = generated_types(&entity.name, RelationKind::BelongsTo);
        for name in graph.exports(entity) {
            if generated.contains(&name) {
                let entity = entity.name.clone();
                return Err(GeneratorError::DuplicateName { entity, name });
            }
            claim(&mut types, name, &entity.name)?;
        }
        for relation in &entity.relations {
            let generated = generated_types(&entity.name, relation.kind);
            let related = match relation.kind {
                RelationKind::MorphTo => graph.morph(&entity.name, relation).parents.clone(),
                _ => vec![relation.target().to_string()],
            };
            if let Some(name) = related.iter().find(|name| generated.contains(name)) {
                let reason = format!(
                    "the code of '{}' already defines '{name}', rename that entity",
                    entity.name
                );
                return Err(invalid(&entity.name, relation, reason));
            }
        }
        let mut members = BTreeMap::new();
        for member in members_of(graph, entity) {
            claim(&mut members, rust_ident(&member), &entity.name)?;
        }
    }

    let mut pivots = BTreeSet::new();
    for entity in &graph.entities {
        let mut own = BTreeSet::new();
        for relation in of_kind(&entity.relations, RelationKind::BelongsToMany) {
            let table = relation.pivot_table.clone().unwrap_or_default();
            if !own.insert(table.clone()) {
                let reason =
                    format!("another relation uses the pivot table '{table}', set 'pivotTable' on one of them");
                return Err(invalid(&entity.name, relation, reason));
            }
            let mut sides = [entity.name.as_str(), relation.target()];
            sides.sort();
            let pair = sides.join(" and ");
            if pivots.insert((table.clone(), pair.clone())) {
                claim(&mut tables, table, &pair)?;
            }
        }
    }
    Ok(())
}

fn members_of(graph: &Graph, entity: &Entity) -> Vec<String> {
    let mut members = vec![
        graph.key(&entity.name).name.clone(),
        "created_at".to_string(),
        "updated_at".to_string(),
    ];
    members.extend(
        entity
            .fields
            .iter()
            .filter(|field| !field.primary)
            .map(|field| field.name.clone()),
    );
    for relation in &entity.relations {
        members.push(relation.name.clone());
        match relation.kind {
            RelationKind::BelongsTo => members.extend(relation.foreign_key.clone()),
            RelationKind::BelongsToMany => members.push(ids_field(relation)),
            RelationKind::MorphTo => members.extend(["type", "id"].map(|part| format!("{}_{part}", relation.name))),
            _ => {}
        }
    }
    members
}

fn claim(names: &mut BTreeMap<String, String>, name: String, owner: &str) -> Result<(), GeneratorError> {
    match names.insert(name.clone(), owner.to_string()) {
        None => Ok(()),
        Some(first) if first == owner => Err(GeneratorError::DuplicateName { entity: first, name }),
        Some(first) => Err(GeneratorError::NameCollision {
            name,
            first,
            second: owner.to_string(),
        }),
    }
}

fn generated_types(model: &str, kind: RelationKind) -> Vec<String> {
    let mut types = ["Create", "Row", "Update", "MassUpdate"]
        .map(|suffix| format!("{model}{suffix}"))
        .to_vec();
    if matches!(kind, RelationKind::BelongsTo | RelationKind::BelongsToMany) {
        types.extend([
            format!("{model}Index"),
            format!("Store{model}"),
            format!("Update{model}"),
        ]);
    }
    types
}

fn own_types(entity: &Entity) -> Vec<String> {
    let model = &entity.name;
    let mut types = vec![model.clone(), format!("{model}Factory"), format!("{model}Policy")];
    let enums = entity
        .fields
        .iter()
        .filter(|field| matches!(field.ty, FieldType::Enum(_)));
    types.extend(enums.map(|field| naming::enum_name(model, &field.name)));
    types
}

fn of_kind(relations: &[Relation], kind: RelationKind) -> impl Iterator<Item = &Relation> {
    relations.iter().filter(move |relation| relation.kind == kind)
}

fn all_relations(entities: &[Entity]) -> Vec<(String, Relation)> {
    let owned = |entity: &Entity| {
        entity
            .relations
            .iter()
            .map(|relation| (entity.name.clone(), relation.clone()))
            .collect()
    };
    entities.iter().flat_map::<Vec<_>, _>(owned).collect()
}

fn label(entity: &str, relation: &Relation) -> String {
    format!("{entity}.{}", relation.name)
}

fn invalid(entity: &str, relation: &Relation, reason: impl Into<String>) -> GeneratorError {
    GeneratorError::InvalidRelation {
        relation: label(entity, relation),
        reason: reason.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::parse_schema;

    const BLOG: &str = include_str!("../../../fixtures/blog.yaml");

    fn graph(yaml: &str) -> Graph {
        resolve(parse_schema(yaml, "s.yaml").unwrap().entities).unwrap()
    }

    fn message(yaml: &str) -> String {
        resolve(parse_schema(yaml, "s.yaml").unwrap().entities)
            .unwrap_err()
            .to_string()
    }

    fn relation<'a>(graph: &'a Graph, entity: &str, name: &str) -> &'a Relation {
        let found = graph
            .entity(entity)
            .unwrap()
            .relations
            .iter()
            .find(|relation| relation.name == name);
        found.unwrap_or_else(|| panic!("{entity} has no relation {name}"))
    }

    fn parent(graph: &Graph, entity: &str) -> Parent {
        graph.parents(graph.entity(entity).unwrap()).remove(0)
    }

    fn order(graph: &Graph) -> Vec<&str> {
        graph.entities.iter().map(|entity| entity.name.as_str()).collect()
    }

    fn codes(graph: &Graph) -> Vec<&str> {
        graph.warnings.iter().map(|warning| warning.code.as_str()).collect()
    }

    #[test]
    fn adds_the_missing_inverse_relations() {
        let graph = graph(BLOG);
        assert_eq!(relation(&graph, "Post", "category").kind, RelationKind::BelongsTo);
        assert_eq!(relation(&graph, "Tag", "posts").kind, RelationKind::BelongsToMany);
        assert_eq!(relation(&graph, "Country", "cities").kind, RelationKind::HasMany);
        assert_eq!(graph.warnings, []);
    }

    #[test]
    fn widens_an_integer_its_values_do_not_fit() {
        let graph = graph(
            "
entities:
  Item:
    fields:
      small: { type: integer, rules: 'max:2147483647' }
      large: { type: integer, rules: 'max:2147483648' }
      long: { type: integer, rules: 'digits:13' }
",
        );
        let types: Vec<&FieldType> = graph.entities[0].fields.iter().map(|field| &field.ty).collect();
        assert_eq!(types, [&FieldType::Integer, &FieldType::Bigint, &FieldType::Bigint]);
    }

    #[test]
    fn widens_an_integer_for_every_number_written_with_it() {
        for (settings, expected) in [
            ("default: 2147483647", FieldType::Integer),
            ("default: 3000000000", FieldType::Bigint),
            ("default: -3000000000", FieldType::Bigint),
            ("rules: 'multiple_of:12'", FieldType::Integer),
            ("rules: 'multiple_of:9999999999'", FieldType::Bigint),
            ("rules: 'lt:5000000000'", FieldType::Bigint),
            ("rules: 'lt:5000000000|max:9'", FieldType::Integer),
            ("rules: 'gte:other'", FieldType::Integer),
        ] {
            let graph = graph(&format!(
                "entities: {{ Item: {{ fields: {{ size: {{ type: integer, {settings} }} }} }} }}"
            ));
            assert_eq!(graph.entities[0].fields[0].ty, expected, "{settings}");
        }
    }

    #[test]
    fn a_unique_text_is_a_string_mysql_can_index() {
        let graph = graph(
            "
entities:
  Page:
    fields:
      path: text unique
      short: { type: text, unique: true, rules: 'max:300' }
      long: { type: text, unique: true, rules: 'max:5000' }
      body: text
",
        );
        let columns: Vec<String> = graph.entities[0].fields.iter().map(crate::mapping::column).collect();
        assert_eq!(
            columns,
            [
                r#"table.string("path").length(768).unique()"#,
                r#"table.string("short").length(300).unique()"#,
                r#"table.string("long").length(768).unique()"#,
                r#"table.text("body")"#,
            ]
        );
        let rules = crate::rules::rules("Page", &graph.entities[0].fields[0]);
        assert_eq!(rules.store, ["required", "max_length(768)", "unique(Page::path)"]);
        assert_eq!(rules.warnings, []);
    }

    #[test]
    fn names_every_key_column() {
        let graph = graph(BLOG);
        assert_eq!(
            graph.key("Post"),
            &Key {
                name: "id".into(),
                ty: KeyType::U64
            }
        );
        assert_eq!(
            graph.key("User"),
            &Key {
                name: "id".into(),
                ty: KeyType::U64
            }
        );
        let country = Key {
            name: "code".into(),
            ty: KeyType::Text,
        };
        assert_eq!(graph.key("Country"), &country);
        assert_eq!(
            parent(&graph, "City"),
            Parent {
                relation: "country".into(),
                target: "Country".into(),
                column: "country_code".into(),
                key: country,
                link: Link::Required,
            }
        );
        assert_eq!(
            relation(&graph, "Country", "cities").foreign_key.as_deref(),
            Some("country_code")
        );
        assert_eq!(
            relation(&graph, "Tag", "posts").pivot_table.as_deref(),
            Some("post_tag")
        );
        assert_eq!(ids_field(relation(&graph, "Post", "tags")), "tag_ids");
    }

    #[test]
    fn sorts_parents_first() {
        assert_eq!(
            order(&graph(BLOG)),
            [
                "Category", "Post", "Tag", "Video", "Comment", "Image", "Country", "City"
            ]
        );
        let reversed = graph(
            "
entities:
  Comment: { fields: { body: text }, relations: { commentable: morphTo } }
  Post: { fields: { title: string }, relations: { category: belongsTo Category, comments: morphMany Comment } }
  Category: { fields: { name: string } }
",
        );
        assert_eq!(order(&reversed), ["Category", "Post", "Comment"]);
    }

    #[test]
    fn pairs_several_relations_between_the_same_entities() {
        let people = |relations: &str| {
            format!(
                "
entities:
  Person: {{ fields: {{ name: string }}, relations: {{ {relations} }} }}
  Article:
    fields: {{ title: string }}
    relations: {{ author: belongsTo Person, editor: belongsTo Person }}
"
            )
        };
        let edited = "edited: { type: hasMany, model: Article, foreignKey: editor_id }";
        let reviewed = "reviewed: { type: hasMany, model: Article, foreignKey: reviewer_id }";
        let owned = "owned: { type: hasMany, model: Article, foreignKey: owner_id }";

        let graph = graph(&people(&format!("{edited}, {reviewed}, written: hasMany Article")));
        assert_eq!(
            relation(&graph, "Person", "edited").foreign_key.as_deref(),
            Some("editor_id")
        );
        assert_eq!(
            relation(&graph, "Person", "written").foreign_key.as_deref(),
            Some("author_id")
        );
        assert_eq!(
            relation(&graph, "Article", "person").foreign_key.as_deref(),
            Some("reviewer_id")
        );
        assert_eq!(
            message(&people(&format!("{reviewed}, {owned}"))),
            "relation 'Person.owned': add a belongsTo Person with the foreign key 'owner_id' to 'Article'"
        );
    }

    #[test]
    fn shares_the_pivot_table_named_on_one_side() {
        let graph = graph(
            "
entities:
  Post:
    fields: { title: string }
    relations: { tags: { type: belongsToMany, model: Tag, pivotTable: labels }, topics: belongsToMany Tag }
  Tag:
    fields: { name: string }
    relations: { articles: belongsToMany Post }
",
        );
        assert_eq!(
            relation(&graph, "Tag", "articles").pivot_table.as_deref(),
            Some("labels")
        );
        assert_eq!(
            relation(&graph, "Tag", "posts").pivot_table.as_deref(),
            Some("post_tag")
        );
        assert_eq!(ids_field(relation(&graph, "Post", "tags")), "tag_ids");
        assert_eq!(ids_field(relation(&graph, "Post", "topics")), "topic_ids");
        assert_eq!(ids_field(relation(&graph, "Tag", "articles")), "article_ids");
    }

    #[test]
    fn reports_the_relations_without_another_side() {
        let messages = |yaml: &str| -> Vec<String> {
            let warnings = graph(yaml).warnings.into_iter();
            warnings
                .map(|warning| {
                    format!(
                        "{} {} {}",
                        warning.entity.unwrap_or_default(),
                        warning.code,
                        warning.message
                    )
                })
                .collect()
        };
        let flights = |airport: &str| {
            format!(
                "
entities:
  Airport: {{ fields: {{ name: string }}, relations: {{ {airport} }} }}
  Flight: {{ fields: {{ code: string }}, relations: {{ origin: belongsTo Airport, destination: belongsTo Airport }} }}
"
            )
        };
        let arrivals = "destination_flights: { type: hasMany, model: Flight, foreignKey: destination_id }";
        let departures = "departures: { type: hasOne, model: Flight, foreignKey: origin_id }";
        let skipped = [format!(
            "Flight skipped_inverse Flight.destination: Airport has no relation back, add one to it such as '{arrivals}'"
        )];
        assert_eq!(messages(&flights("")), skipped);
        assert_eq!(messages(&flights("departures: hasMany Flight")), skipped);
        assert_eq!(messages(&flights(&format!("{arrivals}, {departures}"))), [""; 0]);
        assert_eq!(messages(&flights(arrivals)), [""; 0]);
        assert_eq!(
            relation(&graph(&flights(arrivals)), "Airport", "flights")
                .foreign_key
                .as_deref(),
            Some("origin_id")
        );

        let posts = |post: &str, category: &str| {
            format!(
                "
entities:
  Category: {{ fields: {{ name: string }}, relations: {{ {category} }} }}
  Post: {{ fields: {{ title: string }}, relations: {{ {post} }} }}
"
            )
        };
        let (one, many) = ("category: belongsTo Category", "categories: belongsToMany Category");
        for (relations, owner, advice) in [
            (
                format!("{many}, {one}"),
                "Post.category",
                "category_posts: { type: hasMany, model: Post, foreignKey: category_id }",
            ),
            (
                format!("{one}, {many}"),
                "Post.categories",
                "category_posts: { type: belongsToMany, model: Post, pivotTable: category_post }",
            ),
        ] {
            assert_eq!(
                messages(&posts(&relations, "")),
                [format!(
                    "Post skipped_inverse {owner}: Category has no relation back, add one to it such as '{advice}'"
                )]
            );
            assert_eq!(messages(&posts(&relations, advice)), [""; 0]);
        }
        assert_eq!(
            messages(
                "entities: { Task: { fields: { name: string }, relations: { author: belongsTo User, judge: belongsTo User } } }"
            ),
            [""; 0]
        );
    }

    #[test]
    fn a_declared_foreign_key_only_decides_if_the_relation_is_optional() {
        let yaml = "
entities:
  Category: { fields: { name: string } }
  Post:
    fields: { title: string, category_id: bigint nullable }
    relations: { category: belongsTo Category }
";
        let optional = graph(yaml);
        assert_eq!(parent(&optional, "Post").link, Link::Optional);
        assert_eq!(optional.entity("Post").unwrap().fields.len(), 1);
        assert_eq!(codes(&optional), [""; 0]);
        for settings in ["unique", "default=1"] {
            assert_eq!(
                codes(&graph(&yaml.replace("nullable", settings))),
                ["foreign_key_field"]
            );
        }
        assert_eq!(
            codes(&graph(&yaml.replace("bigint nullable", "enum(a)"))),
            ["foreign_key_field"]
        );
    }

    #[test]
    fn declared_morph_columns_leave_the_entity() {
        let yaml = "
entities:
  Post: { fields: { title: string }, relations: { remarks: morphMany Remark } }
  Remark:
    fields: { body: text, remarkable_id: bigint nullable, remarkable_type: string nullable }
    relations: { remarkable: morphTo }
";
        let absorbed = graph(yaml);
        assert_eq!(absorbed.entity("Remark").unwrap().fields.len(), 1);
        assert_eq!(codes(&absorbed), [""; 0]);
        assert_eq!(
            codes(&graph(&yaml.replace("string nullable", "enum(post)"))),
            ["foreign_key_field"]
        );
    }

    #[test]
    fn loosens_circular_relations() {
        let tree =
            graph("entities: { Category: { fields: { n: string }, relations: { parent: belongsTo Category } } }");
        assert_eq!(parent(&tree, "Category").link, Link::Optional);
        assert_eq!(
            relation(&tree, "Category", "categories").foreign_key.as_deref(),
            Some("parent_id")
        );

        let cycle = graph(
            "
entities:
  Review: { fields: { body: text }, relations: { author: belongsTo Author } }
  Author: { fields: { name: string }, relations: { favorite: belongsTo Book } }
  Book: { fields: { title: string }, relations: { writer: belongsTo Author } }
",
        );
        assert_eq!(order(&cycle), ["Author", "Review", "Book"]);
        assert_eq!(parent(&cycle, "Author").link, Link::Loose);
        assert_eq!(parent(&cycle, "Review").link, Link::Required);
        assert_eq!(parent(&cycle, "Book").link, Link::Required);
        assert_eq!(codes(&cycle), ["circular_relation"]);
    }

    #[test]
    fn never_generates_the_user_model() {
        let graph = graph(
            "
entities:
  User:
    fields: { nickname: string primary }
    relations: { posts: hasMany Post, roles: belongsToMany Role, notes: morphMany Note, team: belongsTo Role }
  Post: { fields: { title: string } }
  Role: { fields: { name: string }, relations: { owner: hasOne User } }
  Note: { fields: { body: text }, relations: { notable: morphTo } }
",
        );
        assert_eq!(order(&graph), ["Post", "Role", "Note"]);
        assert_eq!(parent(&graph, "Post").column, "user_id");
        assert_eq!(parent(&graph, "Post").link, Link::Required);
        assert_eq!(
            relation(&graph, "Role", "users").pivot_table.as_deref(),
            Some("role_user")
        );
        assert_eq!(
            graph.morph("Note", relation(&graph, "Note", "notable")).parents,
            ["User"]
        );
        assert_eq!(graph.entity("Role").unwrap().relations.len(), 1);
        assert_eq!(codes(&graph), ["user_not_generated", "user_not_generated"]);
    }

    #[test]
    fn resolves_the_parents_of_each_morph() {
        let blog = graph(BLOG);
        let commentable = blog.morph("Comment", relation(&blog, "Comment", "commentable"));
        assert_eq!(
            commentable,
            &Morph {
                name: "Commentable".into(),
                parents: vec!["Post".into(), "Video".into()]
            }
        );

        let several = graph(
            "
entities:
  Post: { fields: { title: string }, relations: { comments: morphMany Comment, about: morphOne Comment subject } }
  Comment: { fields: { body: text }, relations: { subject: morphTo, commentable: morphTo } }
  Note: { fields: { body: text }, relations: { subject: morphTo } }
  Page: { fields: { title: string }, relations: { notes: morphMany Note } }
",
        );
        assert_eq!(
            relation(&several, "Post", "comments").morph_name.as_deref(),
            Some("commentable")
        );
        assert_eq!(
            relation(&several, "Page", "notes").morph_name.as_deref(),
            Some("subject")
        );
        assert_eq!(
            several.morph("Comment", relation(&several, "Comment", "subject")).name,
            "CommentSubject"
        );
        assert_eq!(
            several.morph("Note", relation(&several, "Note", "subject")).name,
            "NoteSubject"
        );
    }

    #[test]
    fn rejects_relations_it_cannot_resolve() {
        let post = |relation: &str, others: &str| {
            message(&format!(
                "entities: {{ Post: {{ fields: {{ t: string }}, relations: {{ {relation} }} }}{others} }}"
            ))
        };
        assert_eq!(
            post("tag: belongsTo Tag", ""),
            "relation 'Post.tag': 'Tag' is not defined, add it to the schema or fix its name"
        );
        assert_eq!(
            post("related: belongsToMany Post", ""),
            "relation 'Post.related': a belongsToMany between an entity and itself is not supported, write it by hand"
        );
        assert_eq!(
            post("notes: hasMany Note", ", Note: { fields: { post: string } }"),
            "relation 'Post.notes': add a belongsTo Post with the foreign key 'post_id' to 'Note'"
        );
        assert_eq!(
            post("notes: morphMany Note", ", Note: { fields: { body: text } }"),
            "relation 'Post.notes': add the relation 'noteable: morphTo' to 'Note'"
        );
        assert_eq!(
            post(
                "notes: morphMany Note",
                ", Note: { fields: { b: text }, relations: { a: morphTo, c: morphTo } }"
            ),
            "relation 'Post.notes': 'Note' has no morphTo 'noteable', name one of: a, c"
        );
        assert_eq!(
            post("owner: morphTo", ""),
            "relation 'Post.owner': no entity points to it, add a morphOne or a morphMany toward 'Post'"
        );
        assert_eq!(
            post(
                "notes: morphMany Note",
                ", Country: { fields: { code: string primary }, relations: { notes: morphMany Note } },
                Note: { fields: { body: text }, relations: { notable: morphTo } }"
            ),
            "relation 'Note.notable': its parents need the same key type, Post has u64, Country has String"
        );
        assert_eq!(
            post(
                "notes: morphMany Note",
                ", Note: { fields: { body: text }, relations: { load: morphTo } }"
            ),
            "relation 'Note.load': Laravel Rust already uses this name in every model, choose another one"
        );
    }

    #[test]
    fn rejects_names_that_collide() {
        assert_eq!(
            message("entities: { Person: { fields: { a: string } }, People: { fields: { a: string } } }"),
            "'Person' and 'People' both define 'people', rename one of them"
        );
        assert_eq!(
            message(
                "
entities:
  Post: { fields: { title: string }, relations: { tags: { type: belongsToMany, model: Tag, pivotTable: migrations } } }
  Tag: { fields: { name: string } }
"
            ),
            "'Laravel Rust' and 'Post and Tag' both define 'migrations', rename one of them"
        );
        assert_eq!(
            message("entities: { Post: { fields: { status: 'enum(a,b)' } }, PostStatus: { fields: { a: string } } }"),
            "'Post' and 'PostStatus' both define 'PostStatus', rename one of them"
        );
        assert_eq!(
            message("entities: { Order: { fields: { row: 'enum(a,b)' } } }"),
            "entity 'Order': 'OrderRow' is generated or declared twice, remove or rename it"
        );
        assert_eq!(
            message(
                "
entities:
  Order: { fields: { code: string }, relations: { rows: hasMany OrderRow } }
  OrderRow: { fields: { label: string } }
"
            ),
            "relation 'Order.rows': the code of 'Order' already defines 'OrderRow', rename that entity"
        );
        assert_eq!(
            message("entities: { Post: { fields: { created_at: datetime } } }"),
            "entity 'Post': 'created_at' is generated or declared twice, remove or rename it"
        );
        assert_eq!(
            message(
                "
entities:
  Post: { fields: { title: string }, relations: { tags: belongsToMany Tag, topics: belongsToMany Tag } }
  Tag: { fields: { name: string } }
"
            ),
            "relation 'Post.topics': another relation uses the pivot table 'post_tag', set 'pivotTable' on one of them"
        );
    }
}
