use heck::{ToSnakeCase, ToUpperCamelCase};
use serde::Serialize;

use crate::GeneratorError;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Names {
    pub model: String,
    pub snake: String,
    pub table: String,
    pub route: String,
    pub file: String,
    pub param: String,
}

const KEYWORDS: &[&str] = &[
    "abstract", "as", "async", "await", "become", "box", "break", "const", "continue", "crate", "do", "dyn", "else",
    "enum", "extern", "false", "final", "fn", "for", "gen", "if", "impl", "in", "let", "loop", "macro", "match", "mod",
    "move", "mut", "override", "priv", "pub", "ref", "return", "self", "static", "struct", "super", "trait", "true",
    "try", "type", "typeof", "unsafe", "unsized", "use", "virtual", "where", "while", "yield",
];

const MODEL_FUNCTIONS: &[&str] = &[
    "all",
    "create",
    "decrement",
    "delete",
    "delete_quietly",
    "destroy",
    "factory",
    "fill",
    "find",
    "find_many",
    "find_or_fail",
    "first_or_create",
    "first_where",
    "fresh",
    "has",
    "increment",
    "insert",
    "is",
    "is_not",
    "load",
    "load_avg",
    "load_count",
    "load_exists",
    "load_max",
    "load_min",
    "load_missing",
    "load_sum",
    "query",
    "quietly",
    "recycle",
    "refresh",
    "replicate",
    "update",
    "update_or_create",
    "update_values",
    "upsert",
    "without_relations",
];

const RESERVED_TABLES: &[&str] = &["handlers", "migrations", "seeders"];

const LOCALS: &[&str] = &["app", "auth", "changes", "ids", "input", "payload", "related"];

pub(crate) const RESERVED_TYPES: &[&str] = &[
    "Application",
    "Auth",
    "BelongsTo",
    "BelongsToMany",
    "Box",
    "Created",
    "Date",
    "Decimal",
    "Deserialize",
    "Enum",
    "Err",
    "Faker",
    "HasMany",
    "HasOne",
    "IntoCreate",
    "Json",
    "MorphMany",
    "MorphOne",
    "MorphTo",
    "MorphType",
    "NoContent",
    "None",
    "Ok",
    "Option",
    "Paginator",
    "Query",
    "Result",
    "Router",
    "Self",
    "Serialize",
    "Some",
    "Sometimes",
    "String",
    "Time",
    "Timestamp",
    "ToSpan",
    "Uuid",
    "Valid",
    "Vec",
];

impl Names {
    pub fn resource(&self) -> String {
        if singular(&self.route).replace('-', "_") == self.snake {
            format!("resource!({});", self.table)
        } else {
            format!(
                "resource!({}).parameters([({:?}, {:?})]);",
                self.table, self.table, self.snake
            )
        }
    }
}

pub fn names(entity: &str) -> Names {
    let snake = snake(entity);
    let table = plural(&snake);
    let file = if KEYWORDS.contains(&snake.as_str()) {
        format!("{snake}_")
    } else {
        snake.clone()
    };
    let param = if LOCALS.contains(&snake.as_str()) {
        format!("{snake}_")
    } else {
        file.clone()
    };
    Names {
        model: entity.to_string(),
        route: table.replace('_', "-"),
        table,
        file,
        param,
        snake,
    }
}

pub fn model_name(raw: &str) -> Result<String, GeneratorError> {
    let name = capitalized(raw.trim());
    let invalid = |reason: &str| {
        Err(GeneratorError::InvalidEntityName {
            name: name.clone(),
            reason: reason.to_string(),
        })
    };
    if !name.starts_with(|c: char| c.is_ascii_uppercase()) || !name.chars().all(|c| c.is_ascii_alphanumeric()) {
        return invalid("use letters and digits only, starting with a letter");
    }
    let table = plural(&snake(&name));
    if RESERVED_TYPES.contains(&name.as_str()) || RESERVED_TABLES.contains(&table.as_str()) {
        return invalid("the generated code already uses this name, choose another one");
    }
    if KEYWORDS.contains(&table.as_str()) {
        return invalid("its plural is a Rust keyword, choose another name");
    }
    Ok(name)
}

pub fn capitalized(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_ascii_uppercase().to_string() + chars.as_str()
    })
}

pub fn is_identifier(name: &str) -> bool {
    name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        && name.to_snake_case().starts_with(|c: char| c.is_ascii_alphabetic())
}

pub fn snake(name: &str) -> String {
    let mut snake = String::new();
    for (index, ch) in name.char_indices() {
        if index > 0 && ch.is_uppercase() {
            snake.push('_');
        }
        snake.push(ch.to_ascii_lowercase());
    }
    snake
}

pub fn plural(snake: &str) -> String {
    inflect(snake, snake.rfind('_'), 2)
}

pub fn singular(text: &str) -> String {
    inflect(text, text.rfind(|c: char| !c.is_ascii_alphabetic()), 1)
}

fn inflect(text: &str, separator: Option<usize>, count: isize) -> String {
    let (stem, word) = text.split_at(separator.map_or(0, |index| index + 1));
    if word.is_empty() {
        return text.to_string();
    }
    format!("{stem}{}", pluralizer::pluralize(word, count, false))
}

pub fn rust_ident(name: &str) -> String {
    let snake = name.to_snake_case();
    let reserved = KEYWORDS.contains(&snake.as_str()) || MODEL_FUNCTIONS.contains(&snake.as_str());
    if reserved { format!("{snake}_") } else { snake }
}

pub fn morph_ident(name: &str) -> Option<String> {
    let snake = name.to_snake_case();
    let has_no_raw_form = matches!(snake.as_str(), "crate" | "self" | "super");
    if has_no_raw_form || MODEL_FUNCTIONS.contains(&snake.as_str()) {
        None
    } else if KEYWORDS.contains(&snake.as_str()) {
        Some(format!("r#{snake}"))
    } else {
        Some(snake)
    }
}

pub fn pivot_table(a: &str, b: &str) -> String {
    let mut pair = [snake(a), snake(b)];
    pair.sort();
    pair.join("_")
}

pub fn enum_name(model: &str, field: &str) -> String {
    format!("{model}{}", field.to_upper_camel_case())
}

pub fn variant_name(value: &str) -> String {
    let words = value.replace(|c: char| !(c.is_alphabetic() || c.is_ascii_digit()), " ");
    let name = words.to_upper_camel_case();
    if name.starts_with(|c: char| c.is_ascii_digit()) || name == "Self" {
        format!("V{name}")
    } else {
        name
    }
}

pub fn morph_enum_name(relation: &str) -> String {
    relation.to_upper_camel_case()
}

pub fn foreign_key(snake: &str, key: &str) -> String {
    format!("{snake}_{key}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn derives_every_name_from_the_entity() {
        assert_eq!(
            names("BlogPost"),
            Names {
                model: "BlogPost".into(),
                snake: "blog_post".into(),
                table: "blog_posts".into(),
                route: "blog-posts".into(),
                file: "blog_post".into(),
                param: "blog_post".into(),
            }
        );
    }

    #[test]
    fn keeps_keywords_and_local_variables_free() {
        let names_of = |entity: &str| {
            let names = names(entity);
            (names.snake, names.file, names.param)
        };
        assert_eq!(names_of("Type"), ("type".into(), "type_".into(), "type_".into()));
        assert_eq!(names_of("App"), ("app".into(), "app".into(), "app_".into()));
        assert_eq!(
            names_of("Factory"),
            ("factory".into(), "factory".into(), "factory".into())
        );
    }

    #[test]
    fn pluralizes_like_laravel() {
        assert_eq!(names("Category").table, "categories");
        assert_eq!(names("City").table, "cities");
        assert_eq!(names("Person").table, "people");
        assert_eq!(names("OrderItem").table, "order_items");
        assert_eq!(singular("main_categories"), "main_category");
    }

    #[test]
    fn follows_the_names_the_framework_gives_its_route_parameters() {
        assert_eq!(names("APIKey").snake, "a_p_i_key");
        assert_eq!(names("BlogPost").resource(), "resource!(blog_posts);");
        assert_eq!(
            names("Leave").resource(),
            r#"resource!(leaves).parameters([("leaves", "leave")]);"#
        );
    }

    #[test]
    fn checks_entity_names() {
        assert_eq!(model_name("post").unwrap(), "Post");
        assert_eq!(model_name("APIKey").unwrap(), "APIKey");
        assert!(model_name("blog-post").is_err());
        assert!(model_name("2fa").is_err());
        assert_eq!(
            model_name("Option").unwrap_err().to_string(),
            "entity 'Option': the generated code already uses this name, choose another one"
        );
        assert_eq!(
            model_name("a").unwrap_err().to_string(),
            "entity 'A': its plural is a Rust keyword, choose another name"
        );
        for name in ["Handler", "Handlers", "Migration", "Seeder"] {
            assert_eq!(
                model_name(name).unwrap_err().to_string(),
                format!("entity '{name}': the generated code already uses this name, choose another one")
            );
        }
    }

    #[test]
    fn renames_what_rust_or_the_model_macro_reserves() {
        assert_eq!(rust_ident("title"), "title");
        assert_eq!(rust_ident("type"), "type_");
        assert_eq!(rust_ident("query"), "query_");
        assert_eq!(rust_ident("has"), "has_");
        assert_eq!(rust_ident("recycle"), "recycle_");
        assert_eq!(rust_ident("updateValues"), "update_values_");
        assert_eq!(rust_ident("firstName"), "first_name");
        assert_eq!(morph_ident("mainParent").as_deref(), Some("main_parent"));
        assert_eq!(morph_ident("type").as_deref(), Some("r#type"));
        assert_eq!(morph_ident("self"), None);
        assert_eq!(morph_ident("load"), None);
        assert!(is_identifier("first_name") && is_identifier("_hidden") && is_identifier("address2"));
        assert!(!is_identifier("2fa") && !is_identifier("_") && !is_identifier("my-tag") && !is_identifier("prénom"));
    }

    #[test]
    fn names_pivots_enums_and_keys() {
        assert_eq!(pivot_table("Tag", "Post"), "post_tag");
        assert_eq!(enum_name("Post", "status"), "PostStatus");
        assert_eq!(variant_name("in_progress"), "InProgress");
        assert_eq!(variant_name("2fa"), "V2fa");
        assert_eq!(variant_name("self"), "VSelf");
        assert_eq!(variant_name("m²"), "M");
        assert_eq!(variant_name("kWh/m³ brut"), "KWhMBrut");
        assert_eq!(variant_name("à payer"), "ÀPayer");
        assert_eq!(variant_name("②"), "");
        assert_eq!(snake("InProgress"), "in_progress");
        assert_ne!(snake(&variant_name("écrit")), "écrit");
        assert_eq!(morph_enum_name("commentable"), "Commentable");
        assert_eq!(foreign_key("country", "code"), "country_code");
    }
}
