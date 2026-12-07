use heck::ToSnakeCase;
use serde_yaml_ng::Value;

use crate::fields::{check_field, parse_shorthand};
use crate::naming::{capitalized, is_identifier, model_name};
use crate::{Entity, Field, FieldType, GeneratorError, Relation, RelationKind, Warning};

#[derive(Debug)]
pub struct Schema {
    pub entities: Vec<Entity>,
    pub warnings: Vec<Warning>,
}

const PHP_ONLY_OPTIONS: [[&str; 2]; 4] = [
    ["query_builder", "queryBuilder"],
    ["pest", "pest"],
    ["json_api", "jsonApi"],
    ["mcp", "mcp"],
];

pub fn parse_schema(text: &str, source_name: &str) -> Result<Schema, GeneratorError> {
    let invalid = |message: String| GeneratorError::InvalidSchema {
        source_name: source_name.to_string(),
        message,
    };

    let trimmed = text.trim_start();
    if trimmed.is_empty() {
        return Err(invalid("the document is empty".into()));
    }
    let root: Value = if trimmed.starts_with('{') {
        serde_json::from_str(text).map_err(|error| invalid(error.to_string()))?
    } else {
        serde_yaml_ng::from_str(text).map_err(|error| invalid(error.to_string()))?
    };
    let definitions = root
        .get("entities")
        .and_then(Value::as_mapping)
        .filter(|definitions| !definitions.is_empty())
        .ok_or_else(|| invalid("missing or empty 'entities' section".into()))?;

    let options = root.get("options").cloned().unwrap_or_default();
    let mut warnings: Vec<Warning> = php_only(&options)
        .map(|message| Warning::new("unsupported_option", message))
        .collect();
    let mut entities: Vec<Entity> = Vec::new();

    for (name, definition) in definitions {
        let name = model_name(
            name.as_str()
                .ok_or_else(|| invalid("entity names must be strings".into()))?,
        )?;
        if entities.iter().any(|entity| entity.name == name) {
            return Err(invalid(format!("entity '{name}' is defined twice")));
        }
        warnings.extend(
            php_only(definition)
                .map(|message| Warning::about(&name, "unsupported_option", format!("{name}: {message}"))),
        );

        let mut entity = Entity::new(&name, Vec::new());
        entity.soft_deletes = option(definition, ["soft_deletes", "softDeletes"])
            .or_else(|| option(&options, ["soft_deletes", "softDeletes"]))
            .unwrap_or(false);
        for (field, spec) in section(definition, &["fields"]) {
            entity
                .fields
                .push(
                    parse_field(&name, &scalar(field), spec, &mut warnings).map_err(|error| match error {
                        GeneratorError::InvalidField { field, reason } => {
                            invalid(format!("field '{name}.{field}': {reason}"))
                        }
                        other => other,
                    })?,
                );
        }
        if entity.fields.is_empty() {
            return Err(invalid(format!("entity '{name}' has no fields")));
        }
        for (role, spec) in section(definition, &["relations", "relationships"]) {
            let role = scalar(role);
            let relation = parse_relation(&role, spec);
            entity
                .relations
                .push(relation.map_err(|reason| invalid(format!("relation '{name}.{role}': {reason}")))?);
        }
        entities.push(entity);
    }

    Ok(Schema { entities, warnings })
}

fn section<'a>(definition: &'a Value, names: &[&str]) -> impl Iterator<Item = (&'a Value, &'a Value)> {
    names
        .iter()
        .find_map(|name| definition.get(*name))
        .and_then(Value::as_mapping)
        .into_iter()
        .flatten()
}

fn option(options: &Value, spellings: [&str; 2]) -> Option<bool> {
    spellings
        .iter()
        .find_map(|name| options.get(*name))
        .and_then(Value::as_bool)
}

fn php_only(options: &Value) -> impl Iterator<Item = String> {
    PHP_ONLY_OPTIONS
        .into_iter()
        .filter(|spellings| option(options, *spellings) == Some(true))
        .map(|[name, _]| format!("the option '{name}' only applies to Laravel PHP and was ignored"))
}

fn parse_field(entity: &str, name: &str, spec: &Value, warnings: &mut Vec<Warning>) -> Result<Field, GeneratorError> {
    let mut typed = |shorthand: &str| match parse_shorthand(name, shorthand) {
        Err(GeneratorError::UnknownType { ty, .. }) => {
            let message = format!("{entity}.{name}: unknown type '{ty}', generated as a string column");
            warnings.push(Warning::about(entity, "unknown_field_type", message));
            parse_shorthand(name, &shorthand.replacen(&ty, "string", 1))
        }
        parsed => parsed,
    };

    match spec {
        Value::String(shorthand) => typed(shorthand),
        Value::Mapping(_) => {
            let mut field = match spec.get("enum").and_then(Value::as_sequence) {
                Some(values) => Field::new(name, FieldType::Enum(values.iter().map(scalar).collect())),
                None => typed(spec.get("type").and_then(Value::as_str).unwrap_or("string"))?,
            };
            let flag = |key: &str| spec.get(key).and_then(Value::as_bool).unwrap_or(false);
            field.nullable |= flag("nullable");
            field.unique |= flag("unique");
            field.primary |= flag("primary");
            if let Some(default) = spec.get("default").filter(|default| !default.is_null()) {
                field.default = Some(scalar(default));
            }
            let rules: Vec<String> = match spec.get("rules") {
                Some(Value::String(rules)) => rules.split('|').map(String::from).collect(),
                Some(Value::Sequence(rules)) => rules.iter().map(scalar).collect(),
                _ => Vec::new(),
            };
            field.rules = rules
                .iter()
                .map(|rule| rule.trim().to_string())
                .filter(|rule| !rule.is_empty())
                .collect();
            check_field(&field)?;
            Ok(field)
        }
        _ => Err(GeneratorError::InvalidField {
            field: name.to_string(),
            reason: "expected a type or a mapping".to_string(),
        }),
    }
}

fn parse_relation(role: &str, spec: &Value) -> Result<Relation, String> {
    let text = |key: &str| spec.get(key).and_then(Value::as_str).filter(|value| !value.is_empty());
    let parts: Vec<&str> = match spec {
        Value::String(shorthand) => shorthand
            .split(|c: char| c.is_whitespace() || c == ':')
            .filter(|part| !part.is_empty())
            .collect(),
        _ => text("type")
            .into_iter()
            .chain(text("model").or_else(|| text("relatedModel")))
            .collect(),
    };
    let (keyword, target, name) = match parts.as_slice() {
        [keyword] => (*keyword, None, None),
        [keyword, target] => (*keyword, Some(*target), None),
        [keyword, target, name] => (*keyword, Some(*target), Some(*name)),
        _ => return Err("expected a form such as 'belongsTo Category'".to_string()),
    };
    let name = name.or_else(|| text("name"));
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
            relation.foreign_key = text("foreignKey").map(identifier).transpose()?;
        }
        RelationKind::BelongsToMany => relation.pivot_table = text("pivotTable").map(identifier).transpose()?,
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
      code: { rules: [min:3, 'regex:/^a|b$/'], unique: true }
",
        );
        let plan = &schema.entities[0];
        assert_eq!(field(plan, "active").default.as_deref(), Some("0"));
        assert_eq!(field(plan, "level").ty, FieldType::Enum(vec!["1".into(), "2".into()]));
        assert_eq!(field(plan, "note").default, None);
        assert!(field(plan, "note").nullable && field(plan, "note").rules.is_empty());
        assert_eq!(field(plan, "code").ty, FieldType::String);
        assert_eq!(field(plan, "code").rules, ["min:3", "regex:/^a|b$/"]);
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
    }
}
