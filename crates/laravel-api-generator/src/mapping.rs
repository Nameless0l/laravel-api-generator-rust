use crate::graph::{Key, KeyType, Link};
use crate::naming::{rust_ident, variant_name};
use crate::rules::{LONGEST_STRING, decimal_size, lengths};
use crate::{Field, FieldType};

const LONGEST_TEXT: usize = 16_383;

pub fn rust_type(field: &Field, enum_name: &str) -> String {
    match &field.ty {
        FieldType::String | FieldType::Text => "String",
        FieldType::Integer => "i32",
        FieldType::Bigint => "i64",
        FieldType::Float => "f64",
        FieldType::Decimal => "Decimal",
        FieldType::Boolean => "bool",
        FieldType::Json => "serde_json::Value",
        FieldType::Date => "Date",
        FieldType::Time => "Time",
        FieldType::Datetime => "Timestamp",
        FieldType::Uuid => "Uuid",
        FieldType::Enum(_) => enum_name,
    }
    .to_string()
}

pub fn column(field: &Field) -> String {
    let name = &field.name;
    let mut column = match &field.ty {
        FieldType::Integer if field.primary => return format!("table.increments({name:?})"),
        FieldType::Bigint if field.primary => return format!("table.big_increments({name:?})"),
        FieldType::String | FieldType::Text => match lengths(field).1 {
            Some(length) if length > LONGEST_TEXT => format!("table.long_text({name:?})"),
            Some(length) if field.ty == FieldType::String && length <= 255 => format!("table.string({name:?})"),
            Some(length) if field.ty == FieldType::String && length <= LONGEST_STRING => {
                format!("table.string({name:?}).length({length})")
            }
            _ => format!("table.text({name:?})"),
        },
        FieldType::Integer => format!("table.integer({name:?})"),
        FieldType::Bigint => format!("table.big_integer({name:?})"),
        FieldType::Float => format!("table.double({name:?})"),
        FieldType::Decimal => {
            let (total, places) = decimal_size(field);
            format!("table.decimal({name:?}, {total}, {places})")
        }
        FieldType::Boolean => format!("table.boolean({name:?})"),
        FieldType::Json => format!("table.json({name:?})"),
        FieldType::Date => format!("table.date({name:?})"),
        FieldType::Time => format!("table.time({name:?})"),
        FieldType::Datetime => format!("table.timestamp({name:?})"),
        FieldType::Uuid => format!("table.uuid({name:?})"),
        FieldType::Enum(values) => format!("table.enumeration({name:?}, {values:?})"),
    };
    if field.primary {
        return column + ".primary()";
    }
    if field.nullable {
        column.push_str(".nullable()");
    }
    if field.unique {
        column.push_str(".unique()");
    }
    if let Some(default) = &field.default {
        column.push_str(&format!(".default({})", default_literal(field, default)));
    }
    column
}

pub(crate) fn integer_literal(number: i64) -> String {
    if i32::try_from(number).is_ok() {
        number.to_string()
    } else {
        format!("{number}_i64")
    }
}

pub(crate) fn default_literal(field: &Field, default: &str) -> String {
    let whole = default.parse::<i64>().map(integer_literal);
    match field.ty {
        FieldType::Boolean => matches!(default, "true" | "1").to_string(),
        FieldType::Integer | FieldType::Bigint => whole.unwrap_or_default(),
        FieldType::Float | FieldType::Decimal => {
            whole.unwrap_or_else(|_| format!("{:?}", default.parse::<f64>().unwrap_or_default()))
        }
        _ => format!("{default:?}"),
    }
}

pub fn foreign_columns(column: &str, table: &str, key: &Key, link: Link) -> Vec<String> {
    let nullable = if link == Link::Required { "" } else { ".nullable()" };
    let definition = match key.ty {
        KeyType::U64 | KeyType::I64 => format!("table.foreign_id({column:?}){nullable}"),
        KeyType::Uuid => format!("table.foreign_uuid({column:?}){nullable}"),
        KeyType::I32 => format!("table.integer({column:?}).unsigned(){nullable}"),
        KeyType::Text => format!("table.string({column:?}){nullable}"),
    };
    let on_delete = match link {
        Link::Required => "cascade_on_delete()",
        Link::Optional => "null_on_delete()",
        Link::Loose => return vec![definition],
    };
    match key.ty {
        KeyType::I32 | KeyType::Text => vec![
            definition,
            format!(
                "table.foreign([{column:?}]).references({table:?}, [{:?}]).{on_delete}",
                key.name
            ),
        ],
        _ if key.name == "id" => vec![format!("{definition}.references({table:?}).{on_delete}")],
        _ => vec![format!(
            "{definition}.references({table:?}).column({:?}).{on_delete}",
            key.name
        )],
    }
}

pub fn morph_columns(name: &str, key: KeyType) -> Vec<String> {
    let (ty, id) = (format!("{name}_type"), format!("{name}_id"));
    let id_column = match key {
        KeyType::U64 | KeyType::I64 => return vec![format!("table.nullable_morphs({name:?})")],
        KeyType::Uuid => return vec![format!("table.nullable_uuid_morphs({name:?})")],
        KeyType::I32 => format!("table.integer({id:?}).unsigned().nullable()"),
        KeyType::Text => format!("table.string({id:?}).nullable()"),
    };
    vec![
        format!("table.string({ty:?}).nullable()"),
        id_column,
        format!("table.index([{ty:?}, {id:?}])"),
    ]
}

pub fn faker(field: &Field, enum_name: &str) -> Option<String> {
    if field.primary {
        return (field.ty == FieldType::String).then(|| "fake.unique().alphanumeric(10).to_lowercase()".to_string());
    }
    let name = rust_ident(&field.name);
    let value = match &field.ty {
        FieldType::String | FieldType::Text if field.unique => format!("fake.unique().{}()", unique_text(&name)),
        FieldType::String => format!("fake.{}()", text(&name)),
        FieldType::Text => "fake.paragraph()".to_string(),
        FieldType::Integer | FieldType::Bigint if field.unique => "fake.unique().number(1..=1_000_000)".to_string(),
        FieldType::Integer | FieldType::Bigint => "fake.number(1..=1000)".to_string(),
        FieldType::Float => "fake.float(0.0..=1000.0)".to_string(),
        FieldType::Decimal => "fake.decimal(1..=999, 2)".to_string(),
        FieldType::Boolean => "fake.boolean(50)".to_string(),
        FieldType::Json => "serde_json::json!({})".to_string(),
        FieldType::Date if field.unique => "fake.past_date(36_500.days())".to_string(),
        FieldType::Date => "fake.past_date(365.days())".to_string(),
        FieldType::Time => {
            "laravel::time::civil::time(fake.number(0..=23), fake.number(0..=59), fake.number(0..=59), 0)".to_string()
        }
        FieldType::Datetime => "fake.past(30.days())".to_string(),
        FieldType::Uuid => "fake.uuid()".to_string(),
        FieldType::Enum(values) => {
            let variants: Vec<String> = values
                .iter()
                .map(|value| format!("{enum_name}::{}", variant_name(value)))
                .collect();
            format!("fake.pick(&[{}])", variants.join(", "))
        }
    };
    Some(value)
}

fn text(name: &str) -> &'static str {
    match name {
        "title" => "sentence",
        "city" => "city",
        "state" => "state",
        "country" => "country",
        "country_code" => "country_code",
        "postal_code" | "zip_code" | "zip" => "postal_code",
        name if name.contains("address") && !name.contains("email") => "street_address",
        name => unique_text(name),
    }
}

fn unique_text(name: &str) -> &'static str {
    match name {
        "full_name" | "author_name" | "customer_name" | "contact_name" => "name",
        "first_name" => "first_name",
        "last_name" => "last_name",
        "username" | "user_name" => "user_name",
        "slug" => "slug",
        "company" | "company_name" => "company",
        "url" | "website" => "url",
        name if name.ends_with("_url") => "url",
        name if name.contains("email") => "email",
        name if name.contains("phone") => "phone_number",
        _ => "word",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fields::parse_shorthand;

    fn field(name: &str, spec: &str) -> Field {
        parse_shorthand(name, spec).unwrap()
    }

    fn column_of(name: &str, spec: &str) -> String {
        column(&field(name, spec))
    }

    fn fake(name: &str, spec: &str) -> String {
        faker(&field(name, spec), "PostStatus").unwrap_or_default()
    }

    #[test]
    fn maps_types() {
        assert_eq!(rust_type(&field("title", "string"), ""), "String");
        assert_eq!(rust_type(&field("price", "decimal nullable"), ""), "Decimal");
        assert_eq!(rust_type(&field("seen_at", "timestamp"), ""), "Timestamp");
        assert_eq!(rust_type(&field("status", "enum(a,b)"), "PostStatus"), "PostStatus");
    }

    #[test]
    fn writes_columns() {
        assert_eq!(
            column_of("status", "enum(draft,published) default=draft"),
            r#"table.enumeration("status", ["draft", "published"]).default("draft")"#
        );
        assert_eq!(
            column_of("price", "decimal nullable"),
            r#"table.decimal("price", 8, 2).nullable()"#
        );
        assert_eq!(column_of("name", "string unique"), r#"table.string("name").unique()"#);
        assert_eq!(column_of("code", "string primary"), r#"table.string("code").primary()"#);
        assert_eq!(column_of("number", "integer primary"), r#"table.increments("number")"#);
        assert_eq!(
            column_of("number", "bigint primary"),
            r#"table.big_increments("number")"#
        );
    }

    #[test]
    fn columns_hold_every_value_the_rules_accept() {
        for (spec, rule, expected) in [
            ("string", "max:255", r#"table.string("size")"#),
            ("string", "between:1,500", r#"table.string("size").length(500)"#),
            ("string", "max:2000", r#"table.text("size")"#),
            ("string", "max:20000", r#"table.long_text("size")"#),
            (
                "string default=new",
                "max:20000",
                r#"table.string("size").length(1000).default("new")"#,
            ),
            (
                "string unique",
                "max:2000",
                r#"table.string("size").length(768).unique()"#,
            ),
            ("string primary", "max:2000", r#"table.string("size").primary()"#),
            ("text", "max:2000", r#"table.text("size")"#),
            ("text", "max:20000", r#"table.long_text("size")"#),
            ("decimal", "between:0,100", r#"table.decimal("size", 8, 2)"#),
            ("decimal", "max:100000000", r#"table.decimal("size", 11, 2)"#),
            ("decimal", "decimal:0,4", r#"table.decimal("size", 10, 4)"#),
            ("decimal", "multiple_of:0.125", r#"table.decimal("size", 9, 3)"#),
            (
                "decimal default=2500000",
                "min:0",
                r#"table.decimal("size", 9, 2).default(2500000)"#,
            ),
        ] {
            let mut size = field("size", spec);
            size.rules.push(rule.to_string());
            assert_eq!(column(&size), expected, "{rule}");
        }
    }

    #[test]
    fn writes_defaults() {
        assert_eq!(
            column_of("featured", "boolean default=0"),
            r#"table.boolean("featured").default(false)"#
        );
        assert_eq!(
            column_of("views", "integer default=0"),
            r#"table.integer("views").default(0)"#
        );
        assert_eq!(
            column_of("stock", "bigint default=5000000000"),
            r#"table.big_integer("stock").default(5000000000_i64)"#
        );
        assert_eq!(
            column_of("price", "decimal default=0"),
            r#"table.decimal("price", 8, 2).default(0)"#
        );
        assert_eq!(
            column_of("rate", "float default=1.50"),
            r#"table.double("rate").default(1.5)"#
        );
        assert_eq!(
            column_of("opens", "time default=09:00"),
            r#"table.time("opens").default("09:00")"#
        );
        assert_eq!(
            column_of("meta", "json default=[]"),
            r#"table.json("meta").default("[]")"#
        );
    }

    #[test]
    fn writes_foreign_keys() {
        let key = |name: &str, ty: KeyType| Key { name: name.into(), ty };
        assert_eq!(
            foreign_columns("category_id", "categories", &key("id", KeyType::U64), Link::Required),
            [r#"table.foreign_id("category_id").references("categories").cascade_on_delete()"#]
        );
        assert_eq!(
            foreign_columns("parent_id", "categories", &key("id", KeyType::U64), Link::Optional),
            [r#"table.foreign_id("parent_id").nullable().references("categories").null_on_delete()"#]
        );
        assert_eq!(
            foreign_columns("book_id", "books", &key("id", KeyType::U64), Link::Loose),
            [r#"table.foreign_id("book_id").nullable()"#]
        );
        assert_eq!(
            foreign_columns("team_uuid", "teams", &key("uuid", KeyType::Uuid), Link::Required),
            [r#"table.foreign_uuid("team_uuid").references("teams").column("uuid").cascade_on_delete()"#]
        );
        assert_eq!(
            foreign_columns("country_code", "countries", &key("code", KeyType::Text), Link::Required),
            [
                r#"table.string("country_code")"#,
                r#"table.foreign(["country_code"]).references("countries", ["code"]).cascade_on_delete()"#,
            ]
        );
    }

    #[test]
    fn writes_morph_columns() {
        assert_eq!(
            morph_columns("commentable", KeyType::U64),
            [r#"table.nullable_morphs("commentable")"#]
        );
        assert_eq!(
            morph_columns("commentable", KeyType::Uuid),
            [r#"table.nullable_uuid_morphs("commentable")"#]
        );
        assert_eq!(
            morph_columns("taggable", KeyType::Text),
            [
                r#"table.string("taggable_type").nullable()"#,
                r#"table.string("taggable_id").nullable()"#,
                r#"table.index(["taggable_type", "taggable_id"])"#,
            ]
        );
    }

    #[test]
    fn picks_fake_values() {
        assert_eq!(fake("email", "string"), "fake.email()");
        assert_eq!(fake("title", "string"), "fake.sentence()");
        assert_eq!(fake("name", "string"), "fake.word()");
        assert_eq!(fake("body", "text"), "fake.paragraph()");
        assert_eq!(
            fake("code", "string primary"),
            "fake.unique().alphanumeric(10).to_lowercase()"
        );
        assert_eq!(
            fake("status", "enum(draft,published)"),
            "fake.pick(&[PostStatus::Draft, PostStatus::Published])"
        );
        assert_eq!(fake("content", "text nullable"), "fake.paragraph()");
        assert_eq!(fake("views", "integer default=0"), "fake.number(1..=1000)");
        assert_eq!(faker(&field("number", "integer primary"), ""), None);
    }

    #[test]
    fn picks_unique_values_among_the_helpers_that_have_them() {
        assert_eq!(fake("email", "string unique"), "fake.unique().email()");
        assert_eq!(fake("title", "string unique"), "fake.unique().word()");
        assert_eq!(fake("body", "text unique"), "fake.unique().word()");
        assert_eq!(fake("number", "bigint unique"), "fake.unique().number(1..=1_000_000)");
        assert_eq!(fake("day", "date unique"), "fake.past_date(36_500.days())");
    }
}
