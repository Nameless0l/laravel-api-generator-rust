use heck::ToSnakeCase;
use serde_yaml_ng::{Mapping, Value};

use crate::fields::{check_field, check_key, parse_shorthand};
use crate::naming::{capitalized, is_identifier, model_name};
use crate::rules::split;
use crate::{Entity, Field, FieldType, GeneratorError, Relation, RelationKind, Warning};

#[derive(Debug)]
pub struct Schema {
    pub entities: Vec<Entity>,
    pub warnings: Vec<Warning>,
}

const SOFT_DELETES: [&str; 2] = ["soft_deletes", "softDeletes"];
const PHP_ONLY_OPTIONS: [[&str; 2]; 4] = [
    ["query_builder", "queryBuilder"],
    ["pest", "pest"],
    ["json_api", "jsonApi"],
    ["mcp", "mcp"],
];
const ROOT_KEYS: &[&str] = &["$schema", "options", "entities"];
const ENTITY_KEYS: &[&str] = &["fields", "relations", "relationships"];
const FIELD_KEYS: &[&str] = &["type", "nullable", "unique", "primary", "default", "rules", "enum"];
const RELATION_KEYS: &[&str] = &["type", "model", "relatedModel", "foreignKey", "pivotTable", "name"];

pub fn parse_schema(text: &str, source_name: &str) -> Result<Schema, GeneratorError> {
    let invalid = |message: String| GeneratorError::InvalidSchema {
        source_name: source_name.to_string(),
        message,
    };

    if text.trim().is_empty() {
        return Err(invalid("the document is empty".into()));
    }
    let root = read(text).map_err(invalid)?;
    let definitions = root
        .get("entities")
        .and_then(Value::as_mapping)
        .filter(|definitions| !definitions.is_empty())
        .ok_or_else(|| invalid("missing or empty 'entities' section".into()))?;

    let in_options = |reason: String| invalid(format!("options: {reason}"));
    section(&root, &["options"], "soft_deletes: true").map_err(invalid)?;
    let options = root.get("options").cloned().unwrap_or_default();
    let option_keys = [&SOFT_DELETES, PHP_ONLY_OPTIONS.as_flattened()].concat();
    let entity_keys = [ENTITY_KEYS, &option_keys].concat();
    let soft_deletes = option(&options, SOFT_DELETES).map_err(in_options)?;

    let mut warnings = unknown_keys(None, source_name, &root, ROOT_KEYS, "a section of a schema");
    warnings.extend(unknown_keys(None, "options", &options, &option_keys, "an option"));
    for message in php_only(&options).map_err(in_options)? {
        warnings.push(Warning::new("unsupported_option", message));
    }
    let mut entities: Vec<Entity> = Vec::new();

    for (name, definition) in definitions {
        let name = model_name(
            name.as_str()
                .ok_or_else(|| invalid("entity names must be strings".into()))?,
        )?;
        if entities.iter().any(|entity| entity.name == name) {
            return Err(invalid(format!("entity '{name}' is defined twice")));
        }
        let in_entity = |reason: String| invalid(format!("entity '{name}': {reason}"));
        let unknown = unknown_keys(Some(&name), &name, definition, &entity_keys, "a setting of an entity");
        warnings.extend(unknown);
        for message in php_only(definition).map_err(in_entity)? {
            let message = format!("{name}: {message}");
            warnings.push(Warning::about(&name, "unsupported_option", message));
        }

        let mut entity = Entity::new(&name, Vec::new());
        let own_choice = option(definition, SOFT_DELETES).map_err(in_entity)?;
        entity.soft_deletes = own_choice.or(soft_deletes).unwrap_or(false);
        let fields = section(definition, &["fields"], "title: string").map_err(in_entity)?;
        for (field, spec) in fields.into_iter().flatten() {
            let field = parse_field(&name, &scalar(field), spec, &mut warnings).map_err(|error| match error {
                GeneratorError::InvalidField { field, reason } => invalid(format!("field '{name}.{field}': {reason}")),
                other => other,
            });
            entity.fields.push(field?);
        }
        if entity.fields.is_empty() {
            return Err(invalid(format!("entity '{name}' has no fields")));
        }
        if let Err(GeneratorError::InvalidField { reason, .. }) = check_key(&entity.fields) {
            return Err(in_entity(reason));
        }
        let example = "category: belongsTo Category";
        let relations = section(definition, &["relations", "relationships"], example).map_err(in_entity)?;
        for (role, spec) in relations.into_iter().flatten() {
            let role = scalar(role);
            let label = format!("{name}.{role}");
            let unknown = unknown_keys(Some(&name), &label, spec, RELATION_KEYS, "a setting of a relation");
            warnings.extend(unknown);
            let relation = parse_relation(&role, spec);
            entity
                .relations
                .push(relation.map_err(|reason| invalid(format!("relation '{label}': {reason}")))?);
        }
        entities.push(entity);
    }

    Ok(Schema { entities, warnings })
}

fn read(text: &str) -> Result<Value, String> {
    let yaml = || {
        let root = serde_yaml_ng::from_str(text).map_err(|error| error.to_string())?;
        merged(root)
    };
    if text.trim_start().starts_with('{') {
        serde_json::from_str(text).or_else(|error| yaml().map_err(|_| error.to_string()))
    } else {
        yaml()
    }
}

fn merged(value: Value) -> Result<Value, String> {
    let entries = match value {
        Value::Mapping(entries) => entries,
        Value::Sequence(items) => return items.into_iter().map(merged).collect(),
        other => return Ok(other),
    };
    let mut mapping = Mapping::new();
    for (key, value) in entries {
        let value = merged(value)?;
        if key != "<<" {
            mapping.insert(key, value);
            continue;
        }
        let sources = match value {
            Value::Sequence(sources) => sources,
            source => vec![source],
        };
        for source in sources {
            let Value::Mapping(source) = source else {
                return Err("'<<' needs a mapping or a list of mappings".to_string());
            };
            for (key, value) in source {
                mapping.entry(key).or_insert(value);
            }
        }
    }
    Ok(Value::Mapping(mapping))
}

fn section<'a>(owner: &'a Value, names: &[&str], example: &str) -> Result<Option<&'a Mapping>, String> {
    for name in names {
        match owner.get(*name) {
            None | Some(Value::Null) => {}
            Some(Value::Sequence(items)) if items.is_empty() => {}
            Some(Value::Mapping(section)) => return Ok(Some(section)),
            Some(_) => return Err(format!("'{name}' must be a mapping, as in '{example}'")),
        }
    }
    Ok(None)
}

fn unknown_keys(entity: Option<&str>, place: &str, settings: &Value, known: &[&str], what: &str) -> Vec<Warning> {
    let keys = settings.as_mapping().into_iter().flatten().map(|(key, _)| scalar(key));
    keys.filter(|key| !known.contains(&key.as_str()))
        .map(|key| Warning {
            entity: entity.map(String::from),
            ..Warning::new("unknown_key", format!("{place}: '{key}' is not {what}, it was ignored"))
        })
        .collect()
}

fn flag(settings: &Value, key: &str) -> Result<bool, String> {
    let Some(value) = settings.get(key).map(scalar) else {
        return Ok(false);
    };
    match value.to_ascii_lowercase().as_str() {
        "true" | "yes" | "on" | "1" => Ok(true),
        "false" | "no" | "off" | "0" => Ok(false),
        _ => Err(format!("'{key}' must be true or false, not '{value}'")),
    }
}

fn option(options: &Value, spellings: [&str; 2]) -> Result<Option<bool>, String> {
    let written = spellings.into_iter().find(|name| options.get(*name).is_some());
    written.map(|name| flag(options, name)).transpose()
}

fn php_only(options: &Value) -> Result<Vec<String>, String> {
    let mut messages = Vec::new();
    for spellings in PHP_ONLY_OPTIONS {
        if option(options, spellings)? == Some(true) {
            let name = spellings[0];
            messages.push(format!(
                "the option '{name}' only applies to Laravel PHP and was ignored"
            ));
        }
    }
    Ok(messages)
}

fn parse_field(entity: &str, name: &str, spec: &Value, warnings: &mut Vec<Warning>) -> Result<Field, GeneratorError> {
    let fail = |reason: String| GeneratorError::InvalidField {
        field: name.to_string(),
        reason,
    };
    let label = format!("{entity}.{name}");
    let unknown = unknown_keys(Some(entity), &label, spec, FIELD_KEYS, "a setting of a field");
    warnings.extend(unknown);
    let mut typed = |shorthand: &str| match parse_shorthand(name, shorthand) {
        Err(GeneratorError::UnknownType { ty, .. }) => {
            let message = format!("{label}: unknown type '{ty}', generated as a string column");
            warnings.push(Warning::about(entity, "unknown_field_type", message));
            parse_shorthand(name, &shorthand.replacen(&ty, "string", 1))
        }
        parsed => parsed,
    };

    match spec {
        Value::String(shorthand) => typed(shorthand),
        Value::Mapping(_) => {
            let written = |key: &str| spec.get(key).filter(|value| !value.is_null());
            let mut field = match spec.get("enum") {
                Some(Value::Sequence(values)) => Field::new(name, FieldType::Enum(values.iter().map(scalar).collect())),
                Some(_) => return Err(fail("'enum' must be a list, as in '[draft, published]'".to_string())),
                None => typed(&written("type").map_or("string".to_string(), scalar))?,
            };
            field.nullable |= flag(spec, "nullable").map_err(fail)?;
            field.unique |= flag(spec, "unique").map_err(fail)?;
            field.primary |= flag(spec, "primary").map_err(fail)?;
            if let Some(default) = written("default") {
                field.default = Some(scalar(default));
            }
            field.rules = match written("rules") {
                None => Vec::new(),
                Some(Value::String(rules)) => split(rules),
                Some(Value::Sequence(rules)) if rules.iter().all(Value::is_string) => {
                    rules.iter().filter_map(Value::as_str).flat_map(split).collect()
                }
                Some(_) => {
                    let reason = "'rules' must be a text or a list of texts, as in 'min:3|max:40'";
                    return Err(fail(reason.to_string()));
                }
            };
            check_field(&field)?;
            Ok(field)
        }
        _ => Err(fail("expected a type or a mapping".to_string())),
    }
}

fn parse_relation(role: &str, spec: &Value) -> Result<Relation, String> {
    let text = |key: &str| match spec.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) => Ok(Some(text.as_str()).filter(|text| !text.is_empty())),
        Some(_) => Err(format!("'{key}' must be a text")),
    };
    let parts: Vec<&str> = match spec {
        Value::String(shorthand) => shorthand
            .split(|c: char| c.is_whitespace() || c == ':')
            .filter(|part| !part.is_empty())
            .collect(),
        Value::Mapping(_) => {
            let keyword = text("type")?.ok_or("'type' is missing")?;
            let target = text("model")?.or(text("relatedModel")?);
            [keyword].into_iter().chain(target).collect()
        }
        _ => Vec::new(),
    };
    let (keyword, target, name) = match parts.as_slice() {
        [keyword] => (*keyword, None, None),
        [keyword, target] => (*keyword, Some(*target), None),
        [keyword, target, name] => (*keyword, Some(*target), Some(*name)),
        _ => return Err("expected a form such as 'belongsTo Category'".to_string()),
    };
    let name = name.or(text("name")?);
    let kind = match keyword.to_ascii_lowercase().as_str() {
        "belongsto" | "manytoone" => RelationKind::BelongsTo,
        "hasone" | "onetoone" => RelationKind::HasOne,
        "hasmany" | "onetomany" => RelationKind::HasMany,
        "belongstomany" | "manytomany" => RelationKind::BelongsToMany,
        "morphto" => RelationKind::MorphTo,
        "morphone" => RelationKind::MorphOne,
        "morphmany" => RelationKind::MorphMany,
        _ => {
            return Err(format!(
                "unknown type '{keyword}' (expected belongsTo, hasOne, hasMany, belongsToMany, morphTo, morphOne or morphMany)"
            ));
        }
    };

    if kind == RelationKind::MorphTo {
        return Ok(Relation::new(
            &identifier(name.unwrap_or(role))?.to_snake_case(),
            kind,
            None,
        ));
    }
    let target = target.ok_or_else(|| format!("expected a model, as in '{keyword} Category'"))?;
    let mut relation = Relation::new(&identifier(role)?.to_snake_case(), kind, Some(capitalized(target)));
    match kind {
        RelationKind::BelongsTo | RelationKind::HasOne | RelationKind::HasMany => {
            relation.foreign_key = text("foreignKey")?.map(identifier).transpose()?;
        }
        RelationKind::BelongsToMany => relation.pivot_table = text("pivotTable")?.map(identifier).transpose()?,
        _ => relation.morph_name = name.map(identifier).transpose()?.map(|name| name.to_snake_case()),
    }
    Ok(relation)
}

fn identifier(name: &str) -> Result<String, String> {
    if is_identifier(name) {
        Ok(name.to_string())
    } else {
        Err(format!(
            "'{name}' must use letters, digits and underscores, starting with a letter"
        ))
    }
}

fn scalar(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Bool(flag) => u8::from(*flag).to_string(),
        Value::Number(number) => number.to_string(),
        other => serde_json::to_string(other).unwrap_or_default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BLOG: &str = include_str!("../../../fixtures/blog.yaml");

    fn parse(yaml: &str) -> Schema {
        parse_schema(yaml, "s.yaml").unwrap()
    }

    fn message(yaml: &str) -> String {
        parse_schema(yaml, "s.yaml").unwrap_err().to_string()
    }

    fn field<'a>(entity: &'a Entity, name: &str) -> &'a Field {
        entity.fields.iter().find(|field| field.name == name).unwrap()
    }

    fn names(entity: &Entity) -> Vec<&str> {
        entity.fields.iter().map(|field| field.name.as_str()).collect()
    }

    #[test]
    fn reads_the_blog_in_file_order() {
        let schema = parse(BLOG);
        let names: Vec<&str> = schema.entities.iter().map(|entity| entity.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "Category", "Post", "Tag", "Video", "Comment", "Image", "Country", "City"
            ]
        );
        assert_eq!(schema.warnings, []);
    }

    #[test]
    fn reads_both_forms_of_fields() {
        let schema = parse(BLOG);
        let post = &schema.entities[1];
        assert_eq!(
            field(post, "status").ty,
            FieldType::Enum(vec!["draft".into(), "published".into()])
        );
        assert_eq!(field(post, "status").default.as_deref(), Some("draft"));
        assert!(field(post, "content").nullable);
        assert_eq!(field(post, "views").default.as_deref(), Some("0"));
        assert_eq!(field(post, "views").rules, ["min:0"]);
    }

    #[test]
    fn reads_yaml_values_like_the_php_parser() {
        let schema = parse(
            "
entities:
  Plan:
    fields:
      active: { type: boolean, default: false }
      level: { enum: [1, 2], default: 2 }
      note: { type: text, default: null, nullable: true, rules: '' }
      code: { rules: [min:3, 'regex:/^a|b$/|max:9'], unique: true }
",
        );
        let plan = &schema.entities[0];
        assert_eq!(field(plan, "active").default.as_deref(), Some("0"));
        assert_eq!(field(plan, "level").ty, FieldType::Enum(vec!["1".into(), "2".into()]));
        assert_eq!(field(plan, "note").default, None);
        assert!(field(plan, "note").nullable && field(plan, "note").rules.is_empty());
        assert_eq!(field(plan, "code").ty, FieldType::String);
        assert_eq!(field(plan, "code").rules, ["min:3", "regex:/^a|b$/", "max:9"]);
        assert_eq!(schema.warnings, []);
    }

    #[test]
    fn reads_relations() {
        let schema = parse(BLOG);
        let tags = &schema.entities[1].relations[0];
        assert_eq!((tags.name.as_str(), tags.kind), ("tags", RelationKind::BelongsToMany));
        assert_eq!(tags.target.as_deref(), Some("Tag"));
        assert_eq!(
            schema.entities[4].relations,
            [Relation::new("commentable", RelationKind::MorphTo, None)]
        );
    }

    #[test]
    fn reads_the_other_spellings_of_relations() {
        let schema = parse(
            "
entities:
  Post:
    fields: { title: string }
    relationships:
      writer: { type: manyToOne, model: user, foreignKey: author_id }
      mainTags: { type: belongsToMany, relatedModel: Tag, pivotTable: main_tags }
      notes: morphMany Comment notable
      image: morphOne:Image
      owner: { type: morphTo, name: ownable }
",
        );
        let relations = &schema.entities[0].relations;
        let writer = Relation::new("writer", RelationKind::BelongsTo, Some("User".into()));
        assert_eq!(
            relations[0],
            Relation {
                foreign_key: Some("author_id".into()),
                ..writer
            }
        );
        assert_eq!(relations[1].name, "main_tags");
        assert_eq!(relations[1].pivot_table.as_deref(), Some("main_tags"));
        assert_eq!(relations[2].morph_name.as_deref(), Some("notable"));
        assert_eq!(
            relations[3],
            Relation::new("image", RelationKind::MorphOne, Some("Image".into()))
        );
        assert_eq!(relations[4], Relation::new("ownable", RelationKind::MorphTo, None));
    }

    #[test]
    fn merges_options_and_reports_the_php_only_ones() {
        let schema = parse(
            "
options: { soft_deletes: true, pest: true, mcp: false }
entities:
  Post: { fields: { title: string }, jsonApi: true }
  Tag: { fields: { name: string }, softDeletes: false }
",
        );
        assert!(schema.entities[0].soft_deletes && !schema.entities[1].soft_deletes);
        let messages: Vec<&str> = schema.warnings.iter().map(|warning| warning.message.as_str()).collect();
        assert_eq!(
            messages,
            [
                "the option 'pest' only applies to Laravel PHP and was ignored",
                "Post: the option 'json_api' only applies to Laravel PHP and was ignored",
            ]
        );
        assert!(
            parse("options:\nentities:\n  Post: { fields: { title: string } }\n")
                .warnings
                .is_empty()
        );
    }

    #[test]
    fn reads_a_flag_in_every_spelling() {
        for (spelling, expected) in [
            ("true", true),
            ("yes", true),
            ("On", true),
            ("1", true),
            ("'TRUE'", true),
            ("false", false),
            ("No", false),
            ("off", false),
            ("0", false),
            ("'false'", false),
        ] {
            let schema = parse(&format!(
                "
options: {{ soft_deletes: {spelling}, pest: {spelling} }}
entities:
  Post:
    fields: {{ title: {{ nullable: {spelling}, unique: {spelling} }}, code: {{ primary: {spelling} }} }}
"
            ));
            let post = &schema.entities[0];
            let (title, code) = (&post.fields[0], &post.fields[1]);
            assert_eq!(
                [post.soft_deletes, title.nullable, title.unique, code.primary],
                [expected; 4],
                "{spelling}"
            );
            assert_eq!(schema.warnings.len(), usize::from(expected), "{spelling}");
        }
    }

    #[test]
    fn rejects_values_of_the_wrong_type() {
        let post = |settings: &str| message(&format!("entities: {{ Post: {{ {settings} }} }}"));
        let title = |settings: &str| post(&format!("fields: {{ title: {{ {settings} }} }}"));
        for (settings, reason) in [
            ("unique: maybe", "'unique' must be true or false, not 'maybe'"),
            ("nullable: 2", "'nullable' must be true or false, not '2'"),
            ("primary:", "'primary' must be true or false, not 'null'"),
            ("enum: 'a,b'", "'enum' must be a list, as in '[draft, published]'"),
            (
                "rules: { min: 3 }",
                "'rules' must be a text or a list of texts, as in 'min:3|max:40'",
            ),
            (
                "rules: [min: 3]",
                "'rules' must be a text or a list of texts, as in 'min:3|max:40'",
            ),
        ] {
            assert_eq!(title(settings), format!("s.yaml: field 'Post.title': {reason}"));
        }
        for (settings, reason) in [
            (
                "soft_deletes: maybe, fields: { title: string }",
                "'soft_deletes' must be true or false, not 'maybe'",
            ),
            (
                "fields: [title, body]",
                "'fields' must be a mapping, as in 'title: string'",
            ),
            (
                "fields: { title: string }, relations: [belongsTo Category]",
                "'relations' must be a mapping, as in 'category: belongsTo Category'",
            ),
        ] {
            assert_eq!(post(settings), format!("s.yaml: entity 'Post': {reason}"));
        }
        for (options, reason) in [
            ("{ mcp: maybe }", "options: 'mcp' must be true or false, not 'maybe'"),
            (
                "soft_deletes",
                "'options' must be a mapping, as in 'soft_deletes: true'",
            ),
        ] {
            let schema = format!("options: {options}\nentities: {{ Post: {{ fields: {{ title: string }} }} }}");
            assert_eq!(message(&schema), format!("s.yaml: {reason}"));
        }
    }

    #[test]
    fn warns_about_the_keys_it_does_not_know() {
        let schema = parse(
            "
option: { soft_deletes: true }
options: { softDelete: true }
entities:
  Author: { fields: { name: string } }
  Post:
    softDelete: true
    relation: { author: belongsTo Author }
    fields: { title: { type: string, nulable: true } }
    relations: { writer: { type: belongsTo, model: Author, foreign_key: writer_id } }
",
        );
        let warnings: Vec<(&str, &str)> = schema
            .warnings
            .iter()
            .map(|warning| (warning.entity.as_deref().unwrap_or_default(), warning.message.as_str()))
            .collect();
        assert_eq!(
            warnings,
            [
                ("", "s.yaml: 'option' is not a section of a schema, it was ignored"),
                ("", "options: 'softDelete' is not an option, it was ignored"),
                (
                    "Post",
                    "Post: 'softDelete' is not a setting of an entity, it was ignored"
                ),
                ("Post", "Post: 'relation' is not a setting of an entity, it was ignored"),
                (
                    "Post",
                    "Post.title: 'nulable' is not a setting of a field, it was ignored"
                ),
                (
                    "Post",
                    "Post.writer: 'foreign_key' is not a setting of a relation, it was ignored"
                ),
            ]
        );
        assert!(schema.warnings.iter().all(|warning| warning.code == "unknown_key"));
    }

    #[test]
    fn knows_every_key_of_the_format() {
        let schema = parse(
            "
$schema: https://nameless0l.github.io/laravel-api-generator/schema/api-schema.json
options:
  { soft_deletes: no, softDeletes: no, query_builder: no, queryBuilder: no, pest: no, json_api: no, jsonApi: no, mcp: no }
entities:
  Tag:
    soft_deletes: no
    softDeletes: no
    query_builder: no
    queryBuilder: no
    pest: no
    json_api: no
    jsonApi: no
    mcp: no
    fields: { name: string }
    relations:
    relationships: { posts: belongsToMany Post }
  Page: { fields: { name: string }, relations: [] }
  Post:
    fields:
      title: { type: string, nullable: false, unique: false, primary: false, default: null, rules: null }
      kind: { enum: [a, b], default: a, rules: [required] }
    relations:
      tags: { type: belongsToMany, model: Tag, pivotTable: post_tag }
      main: { type: belongsTo, relatedModel: Tag, foreignKey: main_id }
      about: { type: morphTo, name: about }
",
        );
        assert_eq!(schema.warnings, []);
        assert_eq!(schema.entities[0].relations.len(), 1);
    }

    #[test]
    fn merges_mappings_like_the_php_parser() {
        let schema = parse(
            "
entities:
  Post:
    fields: &post
      title: &text { type: string, nullable: true }
      slug: { <<: *text, nullable: false, unique: true }
      note: { rules: 'max:9', <<: [{ type: text }, *text] }
  Page:
    fields: &page
      <<: *post
      body: text
      slug: string
  Draft:
    fields: { state: string, <<: *page }
",
        );
        let post = &schema.entities[0];
        assert!(field(post, "slug").unique && !field(post, "slug").nullable);
        assert!(field(post, "note").nullable && field(post, "note").ty == FieldType::Text);
        assert_eq!(names(&schema.entities[1]), ["title", "slug", "note", "body"]);
        assert!(!field(&schema.entities[1], "slug").unique);
        assert_eq!(names(&schema.entities[2]), ["state", "title", "slug", "note", "body"]);
        assert_eq!(schema.warnings, []);
        assert_eq!(
            message("entities: { Post: { fields: { title: { <<: text } } } }"),
            "s.yaml: '<<' needs a mapping or a list of mappings"
        );
    }

    #[test]
    fn turns_an_unknown_type_into_a_string_with_a_warning() {
        let schema = parse("entities:\n  Post:\n    fields: { title: strng nullable }\n");
        assert_eq!(schema.entities[0].fields[0].ty, FieldType::String);
        assert!(schema.entities[0].fields[0].nullable);
        assert_eq!(schema.warnings[0].code, "unknown_field_type");
        assert_eq!(
            schema.warnings[0].message,
            "Post.title: unknown type 'strng', generated as a string column"
        );
    }

    #[test]
    fn reads_json() {
        let schema =
            parse(r#"{"entities":{"tag":{"fields":{"name":"string unique","mood":{"default":"\ud83d\ude00"}}}}}"#);
        assert_eq!(schema.entities[0].name, "Tag");
        assert!(schema.entities[0].fields[0].unique);
        assert_eq!(schema.entities[0].fields[1].default.as_deref(), Some("😀"));
    }

    #[test]
    fn reads_yaml_that_starts_like_json() {
        let schema = parse("{ entities: { Post: { fields: { title: string } } } }");
        assert_eq!(schema.entities[0].name, "Post");
        assert_eq!(
            message(r#"{"entities":{"Post":{"fields":["#),
            "s.yaml: EOF while parsing a list at line 1 column 31"
        );
    }

    #[test]
    fn rejects_what_it_cannot_read() {
        assert_eq!(message(" \n"), "s.yaml: the document is empty");
        assert_eq!(message("options: {}\n"), "s.yaml: missing or empty 'entities' section");
        assert_eq!(message("entities: { Post: }\n"), "s.yaml: entity 'Post' has no fields");
        assert_eq!(
            message("entities: { post: { fields: { a: string } }, Post: { fields: { a: string } } }\n"),
            "s.yaml: entity 'Post' is defined twice"
        );
        assert_eq!(
            message("entities: { Post: { fields: { title: string shiny } } }\n"),
            "s.yaml: field 'Post.title': unknown modifier 'shiny'"
        );
        assert_eq!(
            message("entities: { Post: { fields: { title: } } }\n"),
            "s.yaml: field 'Post.title': expected a type or a mapping"
        );
        assert_eq!(
            message("entities: { Post: { fields: { t: string }, relations: { a: owns Tag } } }\n"),
            "s.yaml: relation 'Post.a': unknown type 'owns' (expected belongsTo, hasOne, hasMany, belongsToMany, morphTo, morphOne or morphMany)"
        );
        assert_eq!(
            message("entities: { Post: { fields: { t: string }, relations: { my-tag: belongsTo Tag } } }\n"),
            "s.yaml: relation 'Post.my-tag': 'my-tag' must use letters, digits and underscores, starting with a letter"
        );
        assert_eq!(
            message("entities: { Post: { fields: { t: string }, relations: { a: { model: User } } } }\n"),
            "s.yaml: relation 'Post.a': 'type' is missing"
        );
        assert_eq!(
            message("entities: { Post: { fields: { t: string }, relations: { a: { type: belongsTo, model: 5 } } } }\n"),
            "s.yaml: relation 'Post.a': 'model' must be a text"
        );
        assert_eq!(
            message("entities: { Line: { fields: { order_no: string pk, qty: integer, product_no: string pk } } }\n"),
            "s.yaml: entity 'Line': 'order_no' and 'product_no' are both primary, keep one and make the other unique"
        );
    }
}
