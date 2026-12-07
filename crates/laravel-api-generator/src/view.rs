use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;

use crate::graph::{Graph, KeyType, Link, Morph, USER, ids_field};
use crate::naming::{self, Names, enum_name, names, rust_ident, variant_name};
use crate::rules::{has_rule, rules};
use crate::samples::{is_shown_as_sent, sample};
use crate::{Entity, Field, FieldType, Relation, RelationKind, Warning, mapping};

const FRAMEWORK_TYPES: [(&str, &str); 7] = [
    ("Date", "laravel::time::civil"),
    ("Decimal", "laravel::numeric"),
    ("MorphType", "laravel::model"),
    ("Sometimes", "laravel::validation"),
    ("Time", "laravel::time::civil"),
    ("Timestamp", "laravel::time"),
    ("Uuid", "laravel::str"),
];

#[derive(Debug, Clone, Serialize)]
pub struct Table {
    pub name: String,
    pub columns: Vec<String>,
    #[serde(skip)]
    pub owners: Vec<String>,
    #[serde(skip)]
    pub references: Vec<String>,
}

#[derive(Serialize)]
pub struct View {
    #[serde(flatten)]
    pub names: Names,
    key: KeyView,
    model_imports: Vec<String>,
    handler_imports: Vec<String>,
    test_imports: Vec<String>,
    enums: Vec<EnumView>,
    morphs: Vec<Morph>,
    fields: Vec<Member>,
    relations: Vec<Member>,
    fake: &'static str,
    factory: Vec<String>,
    store: Vec<Member>,
    update: Vec<Member>,
    syncs: Vec<Sync>,
    checks: Vec<Check>,
    filters: Vec<Entry>,
    sorts: String,
    tests: Tests,
}

#[derive(Serialize)]
struct KeyView {
    name: String,
    ident: String,
    is_text: bool,
    is_quoted: bool,
    missing: &'static str,
}

#[derive(Serialize)]
struct EnumView {
    name: String,
    variants: Vec<Variant>,
}

#[derive(Serialize)]
struct Variant {
    name: String,
    rename: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
struct Member {
    attrs: Vec<String>,
    ident: String,
    ty: String,
}

#[derive(Debug, Clone, Serialize)]
struct Entry {
    name: String,
    value: String,
}

#[derive(Debug, Clone, Serialize)]
struct Sync {
    relation: String,
    field: String,
    model: String,
    key: String,
    table: String,
    column: String,
}

#[derive(Serialize)]
struct Check {
    name: String,
    ident: String,
    model: String,
    label: String,
    type_key: String,
    id_key: String,
    kind: String,
    last: String,
    last_kind: String,
    last_key: String,
    missing: String,
    id: &'static str,
    borrow: &'static str,
    present: &'static str,
    owned: &'static str,
}

#[derive(Default, Serialize)]
struct Tests {
    parents: Vec<Entry>,
    payload: Option<Vec<Entry>>,
    shown: Option<Vec<String>>,
    required: Vec<String>,
    unknown_parent: Option<Entry>,
    choice: Option<String>,
    unique: Vec<String>,
    keeps_unique: bool,
    update: Option<Entry>,
    start: Option<Entry>,
    new_parent: Option<String>,
    invalid_update: Option<Entry>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Shape {
    Text,
    Integer,
    Flag,
    Choice,
    Morph,
    Json,
    Other,
}

#[derive(Default)]
struct Column {
    name: String,
    ident: String,
    ty: String,
    nullable: bool,
    default: bool,
    required: bool,
    store: Option<Vec<String>>,
    update: Option<Vec<String>>,
    in_payload: bool,
    sample: Option<String>,
    is_shown_as_sent: bool,
    changed: Option<String>,
    start: Option<String>,
}

impl Entry {
    fn new(name: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            value: value.into(),
        }
    }
}

impl Column {
    fn new(name: &str, ty: impl Into<String>) -> Self {
        Self {
            name: name.to_string(),
            ident: rust_ident(name),
            ty: ty.into(),
            is_shown_as_sent: true,
            ..Self::default()
        }
    }

    fn shape(&self) -> Shape {
        match self.ty.as_str() {
            "String" => Shape::Text,
            "u64" | "i32" | "i64" => Shape::Integer,
            "bool" => Shape::Flag,
            "serde_json::Value" => Shape::Json,
            "f64" | "Decimal" | "Date" | "Time" | "Timestamp" | "Uuid" => Shape::Other,
            ty if ty.starts_with("MorphType") => Shape::Morph,
            _ => Shape::Choice,
        }
    }

    fn base(&self) -> String {
        if self.nullable {
            format!("Option<{}>", self.ty)
        } else {
            self.ty.clone()
        }
    }

    fn field(&self, is_key: bool) -> Member {
        let renamed = self.ident != self.name;
        let attrs = [
            (is_key && self.ident != "id").then(|| "#[key]".to_string()),
            renamed.then(|| format!("#[column({:?})]", self.name)),
            self.default.then(|| "#[default]".to_string()),
            renamed.then(|| format!("#[serde(rename = {:?})]", self.name)),
        ];
        Member {
            attrs: attrs.into_iter().flatten().collect(),
            ident: self.ident.clone(),
            ty: self.base(),
        }
    }

    fn input(&self, rules: &[String], can_be_absent: bool) -> Member {
        let is_morph = self.shape() == Shape::Morph;
        let base = if is_morph {
            "Option<String>".to_string()
        } else {
            self.base()
        };
        let attrs = [
            is_morph.then(|| "#[fill(skip)]".to_string()),
            (!rules.is_empty()).then(|| format!("#[validate({})]", rules.join(", "))),
            (self.ident != self.name).then(|| format!("#[serde(rename = {:?})]", self.name)),
        ];
        Member {
            attrs: attrs.into_iter().flatten().collect(),
            ident: self.ident.clone(),
            ty: if can_be_absent {
                format!("Sometimes<{base}>")
            } else {
                base
            },
        }
    }

    fn condition(&self, model: &str) -> Option<String> {
        let column = format!("{model}::{}", self.ident);
        let ty = match self.ty.as_str() {
            "u64" => "i64",
            ty => ty,
        };
        Some(match self.shape() {
            Shape::Json => return None,
            Shape::Text => format!("Some({column}.eq(text))"),
            Shape::Flag => format!(
                r#"match text {{ "1" | "true" => Some({column}.eq(true)), "0" | "false" => Some({column}.eq(false)), _ => None }}"#
            ),
            Shape::Integer | Shape::Other => format!("text.parse().ok().map(|value: {ty}| {column}.eq(value))"),
            Shape::Choice | Shape::Morph => {
                format!("serde_json::from_value(value.clone()).ok().map(|value: {ty}| {column}.eq(value))")
            }
        })
    }
}

#[derive(Default)]
struct Imports(BTreeMap<&'static str, BTreeSet<String>>);

impl Imports {
    fn add<I: Into<String>>(&mut self, module: &'static str, items: impl IntoIterator<Item = I>) {
        let items = items.into_iter().map(Into::into);
        self.0.entry(module).or_default().extend(items);
    }

    fn add_types<'a>(&mut self, members: impl IntoIterator<Item = &'a Member>) {
        for member in members {
            for word in member.ty.split(|c: char| !c.is_alphanumeric()) {
                if let Some((name, module)) = FRAMEWORK_TYPES.iter().find(|(name, _)| *name == word) {
                    self.add(module, [*name]);
                }
            }
        }
    }

    fn lines(mut self) -> Vec<String> {
        let line = |(module, items): (&str, BTreeSet<String>)| {
            let items: Vec<String> = items.into_iter().collect();
            match items.as_slice() {
                [single] => format!("use {module}::{single};"),
                _ => format!("use {module}::{{{}}};", items.join(", ")),
            }
        };
        let own = self.0.remove_entry("crate::models");
        let mut lines: Vec<String> = self
            .0
            .into_iter()
            .filter(|(_, items)| !items.is_empty())
            .map(line)
            .collect();
        if let Some(own) = own {
            lines.extend([String::new(), line(own)]);
        }
        lines
    }
}

pub fn view(graph: &Graph, entity: &Entity, warnings: &mut Vec<Warning>) -> View {
    let model = &entity.name;
    let names = names(model);
    let key = graph.key(model);
    let columns = columns(graph, entity, warnings);
    let enums = enums(entity);
    let morphs: Vec<Morph> = related(entity, RelationKind::MorphTo)
        .map(|relation| graph.morph(model, relation).clone())
        .collect();

    let mut fields: Vec<Member> = Vec::new();
    for (index, column) in columns.iter().enumerate() {
        fields.push(column.field(index == 0));
    }
    fields.extend(["created_at", "updated_at"].map(|name| Column::new(name, "Timestamp").field(false)));
    let relations: Vec<Member> = entity
        .relations
        .iter()
        .map(|relation| relation_field(graph, entity, relation))
        .collect();
    let factory = factory(graph, entity);

    let mut store = Vec::new();
    let mut update = Vec::new();
    for column in &columns {
        if let Some(rules) = &column.store {
            store.push(column.input(rules, column.default && !column.required));
        }
        if let Some(rules) = &column.update {
            update.push(column.input(rules, true));
        }
    }
    let checks = checks(graph, entity);
    let syncs = syncs(graph, entity);
    for sync in &syncs {
        let ids = Member {
            attrs: vec![
                "#[fill(skip)]".to_string(),
                format!(
                    "#[validate(bail, max_items(100), each(exists({}::{})))]",
                    sync.model, sync.key
                ),
            ],
            ident: sync.field.clone(),
            ty: format!("Sometimes<Vec<{}>>", graph.key(&sync.model).ty.rust()),
        };
        store.push(ids.clone());
        update.push(ids);
    }

    let filters: Vec<Entry> = columns
        .iter()
        .filter_map(|column| Some(Entry::new(&column.name, column.condition(model)?)))
        .collect();
    let sorts: Vec<&str> = filters
        .iter()
        .map(|filter| filter.name.as_str())
        .chain(["created_at", "updated_at"])
        .collect();
    let sorts = format!("{sorts:?}");
    let tests = tests(graph, entity, &columns, warnings);

    let mut imports = Imports::default();
    imports.add("laravel::auth", ["policy"]);
    imports.add("laravel::model", ["Faker", "IntoCreate", "create", "factory", "model"]);
    imports.add(
        "laravel::model",
        entity.relations.iter().map(|relation| wrapper(relation.kind)),
    );
    imports.add("laravel::model", morphs.first().map(|_| "morph"));
    imports.add_types(&fields);
    if !enums.is_empty() {
        imports.add("laravel::prelude", ["*"]);
        imports.add("serde", ["Deserialize", "Serialize"]);
    } else if factory.iter().any(|line| line.contains(".days()")) {
        imports.add("laravel::time", ["ToSpan"]);
    }
    let targets = entity.relations.iter().filter_map(|relation| relation.target.as_ref());
    let related_models = targets.chain(morphs.iter().flat_map(|morph| &morph.parents));
    imports.add("crate::models", related_models.filter(|name| *name != model));
    imports.add("crate::models", [USER]);
    let model_imports = imports.lines();

    let mut imports = Imports::default();
    imports.add("laravel::db", ["col"]);
    imports.add("laravel::http", ["Created", "NoContent"]);
    if !syncs.is_empty() {
        imports.add("laravel::db", ["self"]);
    }
    if checks.is_empty() {
        imports.add("laravel::model", ["create", "update"]);
    } else {
        imports.add("laravel::model", ["MorphType", "create"]);
        imports.add("laravel::validation", ["invalid"]);
    }
    imports.add("laravel::pagination", ["Paginator"]);
    imports.add("laravel::prelude", ["*"]);
    imports.add_types(fields.first().into_iter().chain(&store).chain(&update));
    imports.add("crate::models", [model.clone(), format!("{model}Policy")]);
    imports.add("crate::models", enums.iter().map(|item| &item.name));
    imports.add("crate::models", morphs.iter().map(|morph| &morph.name));
    imports.add(
        "crate::models",
        graph.parents(entity).into_iter().map(|parent| parent.target),
    );
    imports.add("crate::models", syncs.iter().map(|sync| &sync.model));
    let handler_imports = imports.lines();

    let mut imports = Imports::default();
    imports.add("app::models", [model]);
    if tests.payload.is_some() {
        imports.add("app::models", tests.parents.iter().map(|parent| &parent.value));
        imports.add("app::models", syncs.iter().map(|sync| &sync.model));
    }
    imports.add("app::models", checks.iter().map(|check| &check.last));
    if let Some(start) = &tests.start {
        imports.add("app::models", start.value.split_once("::").map(|(choice, _)| choice));
        imports.add("laravel::model", ["create"]);
    }
    imports.add("laravel::testing::prelude", ["*"]);
    let test_imports = imports.lines();

    View {
        key: KeyView {
            name: key.name.clone(),
            ident: rust_ident(&key.name),
            is_text: key.ty == KeyType::Text,
            is_quoted: matches!(key.ty, KeyType::Uuid | KeyType::Text),
            missing: missing(key.ty),
        },
        names,
        model_imports,
        handler_imports,
        test_imports,
        enums,
        morphs,
        fields,
        relations,
        fake: if factory.iter().any(|line| line.contains("fake.")) {
            "fake"
        } else {
            "_fake"
        },
        factory,
        store,
        update,
        syncs,
        checks,
        filters,
        sorts,
        tests,
    }
}

pub fn tables(graph: &Graph) -> Vec<Table> {
    let mut tables: Vec<Table> = graph.entities.iter().map(|entity| table(graph, entity)).collect();
    for entity in &graph.entities {
        for relation in related(entity, RelationKind::BelongsToMany) {
            let name = relation.pivot_table.as_deref().unwrap_or_default();
            if tables.iter().all(|table| table.name != name) {
                tables.push(pivot(graph, name, [&entity.name, relation.target()]));
            }
        }
    }
    tables
}

fn table(graph: &Graph, entity: &Entity) -> Table {
    let (key, plain): (Vec<&Field>, Vec<&Field>) = entity.fields.iter().partition(|field| field.primary);
    let mut columns = vec![
        key.first()
            .map_or_else(|| "table.id()".to_string(), |field| mapping::column(field)),
    ];
    let mut references = Vec::new();
    for parent in graph.parents(entity) {
        let table = names(&parent.target).table;
        columns.extend(mapping::foreign_columns(
            &parent.column,
            &table,
            &parent.key,
            parent.link,
        ));
        if parent.link != Link::Loose && parent.target != entity.name {
            references.push(table);
        }
    }
    columns.extend(plain.into_iter().map(mapping::column));
    for relation in related(entity, RelationKind::MorphTo) {
        let parent = &graph.morph(&entity.name, relation).parents[0];
        columns.extend(mapping::morph_columns(&relation.name, graph.key(parent).ty));
    }
    columns.push("table.timestamps()".to_string());
    Table {
        name: names(&entity.name).table,
        columns,
        owners: vec![entity.name.clone()],
        references,
    }
}

fn pivot(graph: &Graph, name: &str, mut sides: [&str; 2]) -> Table {
    sides.sort();
    let keys = sides.map(|side| join_key(graph, side));
    let mut columns = Vec::new();
    for (side, column) in sides.iter().zip(&keys) {
        columns.extend(mapping::foreign_columns(
            column,
            &names(side).table,
            graph.key(side),
            Link::Required,
        ));
    }
    columns.push(format!("table.unique({keys:?})"));
    Table {
        name: name.to_string(),
        columns,
        owners: sides
            .into_iter()
            .filter(|side| *side != USER)
            .map(String::from)
            .collect(),
        references: sides.map(|side| names(side).table).to_vec(),
    }
}

fn join_key(graph: &Graph, entity: &str) -> String {
    naming::foreign_key(&naming::snake(entity), &graph.key(entity).name)
}

fn related(entity: &Entity, kind: RelationKind) -> impl Iterator<Item = &Relation> {
    entity.relations.iter().filter(move |relation| relation.kind == kind)
}

fn columns(graph: &Graph, entity: &Entity, warnings: &mut Vec<Warning>) -> Vec<Column> {
    let model = &entity.name;
    let key = graph.key(model);
    let mut columns = vec![Column::new(&key.name, key.ty.rust())];
    for parent in graph.parents(entity) {
        let parent_key = rust_ident(&parent.key.name);
        let required = parent.link == Link::Required;
        let rules = [
            required.then(|| "required".to_string()),
            Some(format!("exists({}::{parent_key})", parent.target)),
        ];
        let rules: Vec<String> = rules.into_iter().flatten().collect();
        columns.push(Column {
            nullable: !required,
            required,
            store: Some(rules.clone()),
            update: Some(rules),
            in_payload: required,
            sample: Some(format!("{}.{parent_key}", rust_ident(&parent.relation))),
            ..Column::new(&parent.column, parent.key.ty.rust())
        });
    }
    for field in &entity.fields {
        let rules = rules(model, field);
        if !field.primary {
            let choice = enum_name(model, &field.name);
            let sample = payload_sample(field);
            let shown = |sample: &String| is_shown_as_sent(field, sample);
            let changed = changed_sample(field).filter(shown);
            columns.push(Column {
                nullable: field.nullable,
                default: field.default.is_some(),
                required: field.is_required(),
                store: Some(rules.store),
                update: Some(rules.update),
                in_payload: field.is_required() || sample.is_some(),
                is_shown_as_sent: sample.as_ref().is_some_and(shown),
                sample,
                start: changed
                    .as_ref()
                    .and_then(|changed| other_value(field, &choice, changed)),
                changed,
                ..Column::new(&field.name, mapping::rust_type(field, &choice))
            });
        } else if key.ty == KeyType::Text {
            columns[0].required = true;
            columns[0].store = Some(rules.store);
            columns[0].in_payload = true;
            columns[0].sample = sample(field, false);
        } else if !field.rules.is_empty() {
            let message = format!("{model}.{}: this key is generated, its rules were skipped", field.name);
            warnings.push(Warning::about(model, "unsupported_rule", message));
            continue;
        }
        warnings.extend(rules.warnings);
    }
    for relation in related(entity, RelationKind::MorphTo) {
        let ident = naming::snake(&relation.name);
        let morph = graph.morph(model, relation);
        let parent = morph_parent(graph, entity, relation);
        let id = graph.key(&morph.parents[0]).ty;
        let kinds: Vec<String> = morph
            .parents
            .iter()
            .map(|parent| format!("{:?}", naming::snake(parent)))
            .collect();
        let limit = match id {
            KeyType::U64 => Some(format!("max_value({})", i64::MAX)),
            KeyType::Text => Some("max_length(255)".to_string()),
            KeyType::I32 | KeyType::I64 | KeyType::Uuid => None,
        };
        let parts = [
            (
                "type",
                format!("MorphType<{}>", morph.name),
                vec![
                    format!("required_with({ident}_id)"),
                    format!("one_of({})", kinds.join(", ")),
                ],
                parent.map(|parent| format!("{:?}", naming::snake(parent))),
            ),
            (
                "id",
                id.rust().to_string(),
                [Some(format!("required_with({ident}_type)")), limit]
                    .into_iter()
                    .flatten()
                    .collect(),
                parent.map(|parent| {
                    let key = rust_ident(&graph.key(parent).name);
                    format!("{}.{key}", relation_ident(relation))
                }),
            ),
        ];
        columns.extend(parts.map(|(part, ty, rules, sample)| Column {
            ident: format!("{ident}_{part}"),
            nullable: true,
            store: Some(rules.clone()),
            update: Some(rules),
            in_payload: sample.is_some(),
            sample,
            ..Column::new(&format!("{}_{part}", relation.name), ty)
        }));
    }
    columns
}

fn relation_ident(relation: &Relation) -> String {
    match relation.kind {
        RelationKind::MorphTo => naming::morph_ident(&relation.name).unwrap_or_default(),
        _ => rust_ident(&relation.name),
    }
}

fn checks(graph: &Graph, entity: &Entity) -> Vec<Check> {
    let check = |relation: &Relation| {
        let morph = graph.morph(&entity.name, relation);
        let key = graph.key(&morph.parents[0]).ty;
        let last = &morph.parents[morph.parents.len() - 1];
        let ident = naming::snake(&relation.name);
        let field = |part: &str| {
            let (name, ident) = (format!("{}_{part}", relation.name), format!("{ident}_{part}"));
            if name == ident { ident } else { format!("{name:?}") }
        };
        let (id, borrow, present, owned) = match key {
            KeyType::Text => ("&str", ".as_deref()", ".and_then(Option::as_deref)", ".to_owned()"),
            _ => (key.rust(), "", ".copied().flatten()", ""),
        };
        Check {
            name: relation.name.clone(),
            model: morph.name.clone(),
            label: ident.replace('_', " "),
            type_key: field("type"),
            id_key: field("id"),
            kind: naming::snake(&morph.parents[0]),
            last: last.clone(),
            last_kind: naming::snake(last),
            last_key: rust_ident(&graph.key(last).name),
            missing: missing_literal(key),
            ident,
            id,
            borrow,
            present,
            owned,
        }
    };
    related(entity, RelationKind::MorphTo).map(check).collect()
}

fn is_default(field: &Field, sample: &str) -> bool {
    let Some(default) = &field.default else { return false };
    match field.ty {
        FieldType::Float | FieldType::Decimal => {
            sample.trim_matches('"').parse::<f64>().ok() == default.parse::<f64>().ok()
        }
        _ => mapping::default_literal(field, default) == sample,
    }
}

fn payload_sample(field: &Field) -> Option<String> {
    let first = sample(field, false)?;
    let second = sample(field, true).filter(|_| is_default(field, &first));
    second.or(Some(first))
}

fn changed_sample(field: &Field) -> Option<String> {
    let samples = [sample(field, true), sample(field, false)];
    let confirmed = has_rule(field, "confirmed");
    samples
        .into_iter()
        .flatten()
        .find(|sample| !confirmed && !is_default(field, sample))
}

fn other_value(field: &Field, choice: &str, changed: &str) -> Option<String> {
    match &field.ty {
        FieldType::Boolean => Some((changed != "true").to_string()),
        FieldType::Enum(values) => {
            let other = values.iter().find(|value| format!("{value:?}") != changed)?;
            Some(format!("{choice}::{}", variant_name(other)))
        }
        _ => None,
    }
}

fn morph_parent<'a>(graph: &'a Graph, entity: &Entity, relation: &Relation) -> Option<&'a String> {
    let parents = &graph.morph(&entity.name, relation).parents;
    parents.iter().find(|parent| graph.precedes(parent, &entity.name))
}

fn enums(entity: &Entity) -> Vec<EnumView> {
    let variant = |value: &String| {
        let name = variant_name(value);
        Variant {
            rename: (naming::snake(&name) != *value).then(|| format!("{value:?}")),
            name,
        }
    };
    let choices = |field: &Field| match &field.ty {
        FieldType::Enum(values) => Some(EnumView {
            name: enum_name(&entity.name, &field.name),
            variants: values.iter().map(variant).collect(),
        }),
        _ => None,
    };
    entity.fields.iter().filter_map(choices).collect()
}

fn wrapper(kind: RelationKind) -> &'static str {
    match kind {
        RelationKind::BelongsTo => "BelongsTo",
        RelationKind::HasOne => "HasOne",
        RelationKind::HasMany => "HasMany",
        RelationKind::BelongsToMany => "BelongsToMany",
        RelationKind::MorphTo => "MorphTo",
        RelationKind::MorphOne => "MorphOne",
        RelationKind::MorphMany => "MorphMany",
    }
}

fn relation_field(graph: &Graph, entity: &Entity, relation: &Relation) -> Member {
    let ident = relation_ident(relation);
    let target = relation.target();
    let foreign_key = rust_ident(relation.foreign_key.as_deref().unwrap_or_default());
    let morph = || {
        let name = relation.morph_name.as_deref().and_then(naming::morph_ident);
        vec![format!("{target}::{}", name.unwrap_or_default())]
    };
    let options = |options: &[(&str, &str, String)]| -> Vec<String> {
        let differs = options.iter().filter(|(_, value, default)| value != default);
        differs.map(|(name, value, _)| format!("{name} = {value:?}")).collect()
    };
    let [owner_id, target_id] = [&entity.name, target].map(|entity| format!("{}_id", naming::snake(entity)));
    let optional = format!("Option<{target}>");
    let (attr, ty, options) = match relation.kind {
        RelationKind::BelongsTo => {
            let parents = graph.parents(entity);
            let parent = parents.iter().find(|parent| parent.relation == relation.name);
            let required = parent.is_some_and(|parent| parent.link == Link::Required);
            let ty = if required { target.to_string() } else { optional };
            (
                "belongs_to",
                ty,
                options(&[("foreign_key", &foreign_key, format!("{ident}_id"))]),
            )
        }
        RelationKind::HasOne => ("has_one", optional, options(&[("foreign_key", &foreign_key, owner_id)])),
        RelationKind::HasMany => (
            "has_many",
            target.to_string(),
            options(&[("foreign_key", &foreign_key, owner_id)]),
        ),
        RelationKind::BelongsToMany => {
            let table = relation.pivot_table.as_deref().unwrap_or_default();
            let options = options(&[
                ("table", table, naming::pivot_table(&entity.name, target)),
                ("foreign_join_key", &join_key(graph, &entity.name), owner_id),
                ("related_join_key", &join_key(graph, target), target_id),
            ]);
            ("belongs_to_many", target.to_string(), options)
        }
        RelationKind::MorphTo => {
            let morph = &graph.morph(&entity.name, relation).name;
            ("morph_to", format!("Option<{morph}>"), Vec::new())
        }
        RelationKind::MorphOne => ("morph_one", optional, morph()),
        RelationKind::MorphMany => ("morph_many", target.to_string(), morph()),
    };
    let attr = if options.is_empty() {
        format!("#[{attr}]")
    } else {
        format!("#[{attr}({})]", options.join(", "))
    };
    Member {
        attrs: vec![attr],
        ident,
        ty: format!("{}<{ty}>", wrapper(relation.kind)),
    }
}

fn syncs(graph: &Graph, entity: &Entity) -> Vec<Sync> {
    let sync = |relation: &Relation| Sync {
        relation: rust_ident(&relation.name),
        field: ids_field(relation),
        model: relation.target().to_string(),
        key: rust_ident(&graph.key(relation.target()).name),
        table: relation.pivot_table.clone().unwrap_or_default(),
        column: join_key(graph, relation.target()),
    };
    related(entity, RelationKind::BelongsToMany).map(sync).collect()
}

fn factory(graph: &Graph, entity: &Entity) -> Vec<String> {
    let fake = |field: &Field| {
        let value = mapping::faker(field, &enum_name(&entity.name, &field.name))?;
        Some(format!("{}: {value}", rust_ident(&field.name)))
    };
    let (key, plain): (Vec<&Field>, Vec<&Field>) = entity.fields.iter().partition(|field| field.primary);
    let mut lines: Vec<String> = key.into_iter().filter_map(fake).collect();
    for parent in graph
        .parents(entity)
        .iter()
        .filter(|parent| parent.link == Link::Required)
    {
        lines.push(format!(
            "{}: {}::factory()",
            rust_ident(&parent.relation),
            parent.target
        ));
    }
    lines.extend(plain.into_iter().filter_map(fake));
    for relation in related(entity, RelationKind::MorphTo) {
        if let Some(parent) = morph_parent(graph, entity, relation) {
            lines.push(format!("{}: {parent}::factory()", relation_ident(relation)));
        }
    }
    lines
}

fn missing_literal(key: KeyType) -> String {
    match key {
        KeyType::Uuid | KeyType::Text => format!("{:?}", missing(key)),
        KeyType::U64 | KeyType::I32 | KeyType::I64 => missing(key).to_string(),
    }
}

fn missing(key: KeyType) -> &'static str {
    match key {
        KeyType::U64 | KeyType::I32 | KeyType::I64 => "0",
        KeyType::Uuid => "00000000-0000-0000-0000-000000000000",
        KeyType::Text => "missing",
    }
}

fn tests(graph: &Graph, entity: &Entity, columns: &[Column], warnings: &mut Vec<Warning>) -> Tests {
    let model = &entity.name;
    let parents = graph.parents(entity);
    let unique = format!("unique({model}::");
    let names_of =
        |columns: Vec<&Column>| -> Vec<String> { columns.into_iter().map(|column| column.name.clone()).collect() };
    let changed = |shapes: [Shape; 2]| {
        let mut editable = columns.iter().filter(|column| column.changed.is_some());
        editable.find(|column| shapes.contains(&column.shape()))
    };
    let updated = changed([Shape::Text, Shape::Integer])
        .or_else(|| changed([Shape::Choice, Shape::Flag]))
        .or_else(|| changed([Shape::Json, Shape::Other]));

    let sent: Vec<&Column> = columns.iter().filter(|column| column.in_payload).collect();
    let unknown: Vec<&Column> = sent.iter().copied().filter(|column| column.sample.is_none()).collect();
    let shown: Vec<&Column> = sent.iter().copied().filter(|column| column.is_shown_as_sent).collect();
    let mut payload = Vec::new();
    for column in &sent {
        let Some(sample) = &column.sample else { continue };
        payload.push(Entry::new(&column.name, sample));
        if column.store.iter().flatten().any(|rule| rule == "confirmed") {
            payload.push(Entry::new(format!("{}_confirmation", column.name), sample));
        }
    }
    let unique: Vec<&Column> = sent
        .iter()
        .copied()
        .filter(|column| column.store.iter().flatten().any(|rule| rule.starts_with(&unique)))
        .collect();
    if !unknown.is_empty() {
        let table = names(model).table;
        let message = format!(
            "{model}: no valid value was found for '{}', add the tests that create {table} to tests/{table}.rs",
            names_of(unknown.clone()).join("', '")
        );
        warnings.push(Warning::about(model, "incomplete_tests", message));
    }

    let mut created: Vec<Entry> = parents
        .iter()
        .filter(|parent| parent.link == Link::Required)
        .map(|parent| Entry::new(rust_ident(&parent.relation), &parent.target))
        .collect();
    created.extend(related(entity, RelationKind::MorphTo).filter_map(|relation| {
        let parent = morph_parent(graph, entity, relation)?;
        Some(Entry::new(relation_ident(relation), parent))
    }));

    let required_parent = || parents.iter().find(|parent| parent.link == Link::Required);

    Tests {
        parents: created,
        shown: (shown.len() < payload.len()).then(|| names_of(shown)),
        payload: unknown.is_empty().then_some(payload),
        required: names_of(columns.iter().filter(|column| column.required).collect()),
        unknown_parent: parents
            .first()
            .map(|parent| Entry::new(&parent.column, missing_literal(parent.key.ty))),
        choice: columns
            .iter()
            .find(|column| column.shape() == Shape::Choice)
            .map(|column| column.name.clone()),
        keeps_unique: unique.iter().any(|column| column.update.is_some()),
        unique: names_of(unique),
        update: updated.and_then(|column| Some(Entry::new(&column.name, column.changed.as_ref()?))),
        start: updated.and_then(|column| Some(Entry::new(&column.ident, column.start.as_ref()?))),
        new_parent: required_parent()
            .filter(|_| updated.is_none() && unknown.is_empty())
            .map(|parent| parent.column.clone()),
        invalid_update: columns
            .iter()
            .filter(|column| column.update.is_some())
            .find_map(|column| {
                let value = match column.shape() {
                    _ if column.required => "null",
                    Shape::Choice => r#""not-a-choice""#,
                    Shape::Integer | Shape::Flag | Shape::Json | Shape::Other => r#""invalid""#,
                    Shape::Text | Shape::Morph => return None,
                };
                Some(Entry::new(&column.name, value))
            }),
    }
}
