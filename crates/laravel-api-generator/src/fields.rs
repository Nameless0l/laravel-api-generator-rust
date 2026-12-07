use chrono::{FixedOffset, NaiveDate, NaiveTime};

use crate::naming::{is_identifier, variant_name};
use crate::rules::{lengths, too_precise};
use crate::{Field, FieldType, GeneratorError};

pub fn parse_fields(input: &str) -> Result<Vec<Field>, GeneratorError> {
    if input.trim().is_empty() {
        return Err(GeneratorError::InvalidRequest("fields cannot be empty".into()));
    }

    let mut fields: Vec<Field> = Vec::new();
    for token in split_outside_parens(input, |c| c == ',') {
        let token = token.trim();
        let Some((name, spec)) = token.split_once(':').map(|(name, spec)| (name.trim(), spec.trim())) else {
            return Err(invalid(token, "expected name:type"));
        };
        if name.is_empty() || spec.is_empty() {
            return Err(invalid(token, "expected name:type"));
        }
        if fields.iter().any(|field| field.name == name) {
            return Err(invalid(name, "defined twice"));
        }
        fields.push(parse_tokens(name, inline_tokens(spec))?);
    }
    check_key(&fields)?;
    Ok(fields)
}

pub fn parse_shorthand(name: &str, spec: &str) -> Result<Field, GeneratorError> {
    parse_tokens(name, split_outside_parens(spec, char::is_whitespace))
}

pub(crate) fn check_key(fields: &[Field]) -> Result<(), GeneratorError> {
    let keys: Vec<&str> = fields
        .iter()
        .filter(|field| field.primary)
        .map(|field| field.name.as_str())
        .collect();
    let [first, second, ..] = keys[..] else {
        return Ok(());
    };
    let reason = format!("'{first}' and '{second}' are both primary, keep one and make the other unique");
    Err(invalid(second, &reason))
}

pub fn check_field(field: &Field) -> Result<(), GeneratorError> {
    let fail = |reason: &str| Err(invalid(&field.name, reason));

    if !is_identifier(&field.name) {
        return fail("use letters, digits and underscores, starting with a letter");
    }
    if let FieldType::Enum(values) = &field.ty {
        let variants: Vec<String> = values.iter().map(|value| variant_name(value)).collect();
        if variants.is_empty() {
            return fail("an enum needs at least one value");
        }
        for (index, variant) in variants.iter().enumerate() {
            if variant.is_empty() {
                return fail(&format!("the enum value '{}' needs a letter or a digit", values[index]));
            }
            if let Some(earlier) = variants[..index].iter().position(|other| other == variant) {
                return fail(&format!(
                    "the enum values '{}' and '{}' give the same Rust variant '{variant}'",
                    values[earlier], values[index]
                ));
            }
        }
    }
    if field.primary
        && !matches!(
            field.ty,
            FieldType::String | FieldType::Integer | FieldType::Bigint | FieldType::Uuid
        )
    {
        return fail("a primary key must be a string, an integer, a bigint or a uuid");
    }
    let values = match &field.ty {
        FieldType::Enum(values) => Some(values.len()),
        FieldType::Boolean => Some(2),
        _ => None,
    };
    if let Some(count) = values.filter(|_| field.unique) {
        return fail(&format!("'unique' allows one row per value, {count} in all, remove it"));
    }
    if field.unique && field.ty == FieldType::Json {
        return fail("a json column cannot be unique, remove 'unique'");
    }
    if let Some(number) = too_precise(field) {
        return fail(&format!("'{number}' has more than 15 significant digits, round it"));
    }
    if let Some(default) = &field.default {
        let valid = match &field.ty {
            FieldType::String | FieldType::Text => {
                let longest = lengths(field).1;
                longest.is_none_or(|longest| default.chars().count() <= longest)
            }
            FieldType::Integer if field.primary => default.parse::<i32>().is_ok(),
            FieldType::Integer | FieldType::Bigint => default.parse::<i64>().is_ok(),
            FieldType::Float | FieldType::Decimal => default.parse::<f64>().is_ok_and(f64::is_finite),
            FieldType::Boolean => matches!(default.as_str(), "true" | "false" | "1" | "0"),
            FieldType::Json => serde_json::from_str::<serde_json::Value>(default).is_ok(),
            FieldType::Date => is_date(default),
            FieldType::Datetime => is_datetime(default),
            FieldType::Time => is_time(default),
            FieldType::Uuid => is_uuid(default),
            FieldType::Enum(values) => values.contains(default),
        };
        let example = match &field.ty {
            FieldType::Date => Some("2026-12-31"),
            FieldType::Datetime => Some("2026-12-31 09:00"),
            FieldType::Time => Some("09:00"),
            _ => None,
        };
        match example.filter(|_| default.starts_with(char::is_alphabetic)) {
            _ if valid => {}
            Some(example) => {
                return fail(&format!(
                    "the default '{default}' must be a fixed value, such as '{example}'"
                ));
            }
            None => return fail(&format!("'{default}' is not a valid default")),
        }
    }
    Ok(())
}

fn is_date(text: &str) -> bool {
    NaiveDate::parse_from_str(text, "%Y-%m-%d").is_ok_and(|date| date.to_string() == text)
}

fn is_time(text: &str) -> bool {
    let full = if text.len() == 5 {
        format!("{text}:00")
    } else {
        text.to_string()
    };
    NaiveTime::parse_from_str(&full, "%H:%M:%S").is_ok_and(|time| time.to_string() == full)
}

fn is_datetime(text: &str) -> bool {
    let Some((date, time)) = text.split_once(['T', ' ']) else {
        return false;
    };
    let (time, zone) = time.split_at(time.find(['Z', '+', '-']).unwrap_or(time.len()));
    is_date(date) && is_time(time) && (matches!(zone, "" | "Z") || is_offset(zone))
}

fn is_offset(text: &str) -> bool {
    let digits = |text: &str| text.replace(':', "");
    let offset = text.parse::<FixedOffset>();
    offset.is_ok_and(|offset| digits(&offset.to_string()) == digits(text))
}

fn is_uuid(text: &str) -> bool {
    let groups: Vec<&str> = text.split('-').collect();
    groups.iter().map(|group| group.len()).eq([8, 4, 4, 4, 12])
        && groups.concat().chars().all(|c| c.is_ascii_hexdigit())
}

fn parse_tokens(name: &str, tokens: Vec<String>) -> Result<Field, GeneratorError> {
    let mut tokens = tokens.into_iter().filter(|token| !token.is_empty());
    let ty = tokens.next().ok_or_else(|| invalid(name, "the definition is empty"))?;
    let mut field = Field::new(name, parse_type(name, &ty)?);

    for token in tokens {
        match token.to_ascii_lowercase().as_str() {
            "nullable" => field.nullable = true,
            "required" => field.nullable = false,
            "unique" => field.unique = true,
            "primary" | "pk" => field.primary = true,
            lower if lower.starts_with("default=") => {
                field.default = Some(token["default=".len()..].trim().to_string());
            }
            lower if lower.starts_with("enum(") => field.ty = parse_type(name, &token)?,
            _ => return Err(invalid(name, &format!("unknown modifier '{token}'"))),
        }
    }
    check_field(&field)?;
    Ok(field)
}

fn parse_type(field: &str, raw: &str) -> Result<FieldType, GeneratorError> {
    let lower = raw.to_ascii_lowercase();
    if lower.starts_with("enum(") && lower.ends_with(')') {
        let values = raw["enum(".len()..raw.len() - 1]
            .split(',')
            .map(|value| value.trim().to_string());
        return Ok(FieldType::Enum(values.filter(|value| !value.is_empty()).collect()));
    }

    Ok(match lower.as_str() {
        "string" | "str" | "varchar" | "char" | "enum" | "set" | "java.time.offsetdatetime" | "java.time.localdate" => {
            FieldType::String
        }
        "text" | "longtext" | "mediumtext" | "tinytext" | "clob" => FieldType::Text,
        "integer" | "int" | "long" | "tinyint" | "smallint" | "mediumint" | "short" | "byte" => FieldType::Integer,
        "bigint" | "biginteger" => FieldType::Bigint,
        "float" | "double" | "real" | "number" => FieldType::Float,
        "decimal" | "java.math.bigdecimal" | "money" => FieldType::Decimal,
        "boolean" | "bool" => FieldType::Boolean,
        "json" | "jsonb" | "array" | "list" | "map" | "object" | "java.util.map" | "java.util.list" => FieldType::Json,
        "date" | "localdate" => FieldType::Date,
        "datetime" | "timestamp" | "localdatetime" => FieldType::Datetime,
        "time" | "localtime" => FieldType::Time,
        "uuid" => FieldType::Uuid,
        list if list.starts_with("list_") => FieldType::Json,
        _ => {
            return Err(GeneratorError::UnknownType {
                field: field.to_string(),
                ty: raw.to_string(),
            });
        }
    })
}

fn inline_tokens(spec: &str) -> Vec<String> {
    let mut tokens: Vec<(usize, usize)> = Vec::new();
    let mut start = 0;
    for word in split_outside_parens(spec, |c| c == ':' || c.is_whitespace()) {
        let end = start + word.len();
        match tokens.last_mut() {
            Some((first, last)) if is_default(&spec[*first..*last]) && !is_modifier(&word) => *last = end,
            _ => tokens.push((start, end)),
        }
        start = end + spec[end..].chars().next().map_or(0, char::len_utf8);
    }
    tokens
        .into_iter()
        .map(|(start, end)| spec[start..end].to_string())
        .collect()
}

fn is_modifier(word: &str) -> bool {
    let word = word.to_ascii_lowercase();
    matches!(word.as_str(), "nullable" | "required" | "unique" | "primary" | "pk")
        || word.starts_with("enum(")
        || is_default(&word)
}

fn is_default(token: &str) -> bool {
    token.to_ascii_lowercase().starts_with("default=")
}

fn split_outside_parens(input: &str, is_separator: impl Fn(char) -> bool) -> Vec<String> {
    let mut parts = vec![String::new()];
    let mut depth = 0usize;
    for ch in input.chars() {
        match ch {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            _ => {}
        }
        if depth == 0 && is_separator(ch) {
            parts.push(String::new());
        } else if let Some(part) = parts.last_mut() {
            part.push(ch);
        }
    }
    parts
}

fn invalid(field: &str, reason: &str) -> GeneratorError {
    GeneratorError::InvalidField {
        field: field.to_string(),
        reason: reason.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(input: &str) -> String {
        parse_fields(input).unwrap_err().to_string()
    }

    #[test]
    fn parses_name_type_pairs() {
        let fields = parse_fields("title:string, views:integer").unwrap();
        assert_eq!(
            fields,
            [
                Field::new("title", FieldType::String),
                Field::new("views", FieldType::Integer)
            ]
        );
    }

    #[test]
    fn keeps_enum_values_that_contain_commas_and_colons() {
        let fields = parse_fields("status:enum(draft,Published):nullable,ratio:enum(16:9,4:3)").unwrap();
        assert_eq!(fields[0].ty, FieldType::Enum(vec!["draft".into(), "Published".into()]));
        assert!(fields[0].nullable);
        assert_eq!(fields[1].ty, FieldType::Enum(vec!["16:9".into(), "4:3".into()]));
    }

    #[test]
    fn reads_modifiers_after_a_colon_or_a_space() {
        let fields = parse_fields("code:string:pk,email:string:unique:nullable,opens:time default=09:00").unwrap();
        assert!(fields[0].primary);
        assert!(fields[1].unique && fields[1].nullable);
        assert_eq!(fields[2].default.as_deref(), Some("09:00"));
    }

    #[test]
    fn an_inline_default_ends_at_the_next_modifier() {
        let default = |spec: &str| {
            let field = parse_fields(&format!("x:{spec}")).unwrap().remove(0);
            (field.default.unwrap_or_default(), field.nullable)
        };
        assert_eq!(default("time:default=09:00"), ("09:00".into(), false));
        assert_eq!(default("time:default=09:00:30:nullable"), ("09:00:30".into(), true));
        assert_eq!(
            default("datetime:nullable:default=2026-12-31 09:00"),
            ("2026-12-31 09:00".into(), true)
        );
        assert_eq!(
            default("string default=Hello:  you  Nullable"),
            ("Hello:  you".into(), true)
        );
        assert_eq!(default("string:default=Total:"), ("Total:".into(), false));
        assert_eq!(default("enum(a:b,c):default=a:b:NULLABLE"), ("a:b".into(), true));
        let fields = parse_fields("opens:time:default=09:00,closes:time:default=18:00:unique").unwrap();
        assert_eq!(fields[0].default.as_deref(), Some("09:00"));
        assert_eq!(fields[1].default.as_deref(), Some("18:00"));
        assert!(fields[1].unique);
    }

    #[test]
    fn accepts_the_php_aliases() {
        let types = |names: &[&str]| -> Vec<FieldType> {
            names
                .iter()
                .map(|name| parse_shorthand("x", name).unwrap().ty)
                .collect()
        };
        assert_eq!(types(&["int", "long", "tinyint", "byte"]), vec![FieldType::Integer; 4]);
        assert_eq!(types(&["biginteger", "BIGINT"]), vec![FieldType::Bigint; 2]);
        assert_eq!(types(&["varchar", "char", "set"]), vec![FieldType::String; 3]);
        assert_eq!(types(&["timestamp", "localdatetime"]), vec![FieldType::Datetime; 2]);
        assert_eq!(types(&["jsonb", "list", "list_uuid"]), vec![FieldType::Json; 3]);
        assert_eq!(
            types(&["bool", "money", "UUID"]),
            [FieldType::Boolean, FieldType::Decimal, FieldType::Uuid]
        );
    }

    #[test]
    fn reads_the_shorthand_of_schema_files() {
        let status = parse_shorthand("status", "enum(draft, published) default=draft").unwrap();
        assert_eq!(status.ty, FieldType::Enum(vec!["draft".into(), "published".into()]));
        assert_eq!(status.default.as_deref(), Some("draft"));
        let status = parse_shorthand("status", "string enum(on,off) required").unwrap();
        assert_eq!(status.ty, FieldType::Enum(vec!["on".into(), "off".into()]));
        assert_eq!(
            parse_shorthand("opens", "time default=09:00")
                .unwrap()
                .default
                .as_deref(),
            Some("09:00")
        );
    }

    #[test]
    fn rejects_empty_and_malformed_input() {
        assert_eq!(message("  "), "fields cannot be empty");
        assert_eq!(message("title"), "field 'title': expected name:type");
        assert_eq!(message("title:"), "field 'title:': expected name:type");
        assert_eq!(message("title:string,title:text"), "field 'title': defined twice");
        assert_eq!(
            message("2fa:string"),
            "field '2fa': use letters, digits and underscores, starting with a letter"
        );
    }

    #[test]
    fn rejects_unknown_types_and_modifiers() {
        assert_eq!(message("title:strng"), "field 'title': unknown type 'strng'");
        assert_eq!(message("title:string:shiny"), "field 'title': unknown modifier 'shiny'");
    }

    #[test]
    fn rejects_values_the_column_could_not_hold() {
        assert_eq!(
            message("views:integer:default=many"),
            "field 'views': 'many' is not a valid default"
        );
        assert_eq!(
            message("status:enum(a,b):default=c"),
            "field 'status': 'c' is not a valid default"
        );
        assert_eq!(
            message("sign:enum(+,-)"),
            "field 'sign': the enum value '+' needs a letter or a digit"
        );
        assert_eq!(
            message("status:enum(draft,Draft)"),
            "field 'status': the enum values 'draft' and 'Draft' give the same Rust variant 'Draft'"
        );
        assert_eq!(
            message("unit:enum(½)"),
            "field 'unit': the enum value '½' needs a letter or a digit"
        );
        assert_eq!(
            message("unit:enum(m,m²)"),
            "field 'unit': the enum values 'm' and 'm²' give the same Rust variant 'M'"
        );
        assert_eq!(
            message("day:date:primary"),
            "field 'day': a primary key must be a string, an integer, a bigint or a uuid"
        );
        assert_eq!(
            message("order_no:string:primary,qty:integer,product_no:string:primary"),
            "field 'product_no': 'order_no' and 'product_no' are both primary, keep one and make the other unique"
        );
    }

    #[test]
    fn a_default_fits_its_column() {
        let check = |ty: &FieldType, default: &str, rules: &[&str]| {
            check_field(&Field {
                default: Some(default.to_string()),
                rules: rules.iter().map(|rule| rule.to_string()).collect(),
                ..Field::new("x", ty.clone())
            })
        };
        let uuid = "0190d1e4-8f3a-7c2b-9d4e-5f6a7b8c9d0E";
        let [longest, too_long] = [255, 256].map(|length| "é".repeat(length));
        for (ty, valid, refused) in [
            (
                FieldType::Date,
                vec!["2026-12-31", "2028-02-29"],
                vec!["2026-02-29", "2026-1-5", "2026-12-31 09:00", "+2026-12-31", ""],
            ),
            (
                FieldType::Time,
                vec!["09:00", "23:59:59"],
                vec!["9:00", "24:00", "09:60", "09:00:5", "09", "09:00Z"],
            ),
            (
                FieldType::Datetime,
                vec![
                    "2026-12-31 09:00",
                    "2026-12-31T09:00:30",
                    "2026-12-31 09:00:30Z",
                    "2026-12-31T09:00+02:00",
                    "2026-12-31T09:00:30-0530",
                ],
                vec![
                    "2026-12-31",
                    "2026-12-31  09:00",
                    "2026-13-31 09:00",
                    "2026-12-31 25:00",
                    "2026-12-31T09:00+2",
                    "2026-12-31T09:00+02:00:00",
                    "2026-12-31T09:00Zulu",
                ],
            ),
            (
                FieldType::Uuid,
                vec![uuid],
                vec![
                    "abc",
                    &uuid[1..],
                    "0190d1e48f3a7c2b9d4e5f6a7b8c9d0e",
                    "0190d1e4-8f3a-7c2b-9d4e-5f6a7b8c9d0z",
                ],
            ),
            (
                FieldType::Json,
                vec!["{}", "[1, 2]", "\"text\""],
                vec!["{bad", "text", ""],
            ),
            (FieldType::String, vec!["", &longest], vec![&too_long]),
            (
                FieldType::Integer,
                vec!["-5", "3000000000"],
                vec!["1.5", "99999999999999999999"],
            ),
        ] {
            for default in valid {
                assert!(check(&ty, default, &[]).is_ok(), "{ty:?} {default}");
            }
            for default in refused {
                assert_eq!(
                    check(&ty, default, &[]).unwrap_err().to_string(),
                    format!("field 'x': '{default}' is not a valid default"),
                    "{ty:?}"
                );
            }
        }
        assert!(check(&FieldType::String, &too_long, &["max:500"]).is_ok());
        assert!(check(&FieldType::Text, &too_long, &[]).is_ok());
        for ty in [FieldType::String, FieldType::Text] {
            assert!(check(&ty, "much too long", &["max:3"]).is_err(), "{ty:?}");
        }
        assert_eq!(
            message("number:integer:primary:default=3000000000"),
            "field 'number': '3000000000' is not a valid default"
        );
    }

    #[test]
    fn rejects_unique_where_it_cannot_work() {
        assert_eq!(
            message("plan:enum(free,pro,team):unique"),
            "field 'plan': 'unique' allows one row per value, 3 in all, remove it"
        );
        assert_eq!(
            message("active:boolean:unique"),
            "field 'active': 'unique' allows one row per value, 2 in all, remove it"
        );
        assert_eq!(
            message("data:json:unique"),
            "field 'data': a json column cannot be unique, remove 'unique'"
        );
    }

    #[test]
    fn rejects_the_numbers_a_decimal_rule_would_round() {
        let check = |ty: FieldType, rule: &str| {
            check_field(&Field {
                rules: vec![rule.to_string()],
                ..Field::new("price", ty)
            })
        };
        for (rule, number) in [
            ("max:99999999999999999999", "99999999999999999999"),
            ("between:-0.1234567890123456,5", "-0.1234567890123456"),
            ("multiple_of:0.0012345678901234567", "0.0012345678901234567"),
        ] {
            assert_eq!(
                check(FieldType::Decimal, rule).unwrap_err().to_string(),
                format!("field 'price': '{number}' has more than 15 significant digits, round it")
            );
        }
        for rule in [
            "max:100000000000000000000",
            "min:-123456789012.345",
            "size:0.000000000000000001",
            "lt:99999999999999999999",
            "max:other",
        ] {
            assert!(check(FieldType::Decimal, rule).is_ok(), "{rule}");
        }
        assert!(check(FieldType::Bigint, "max:9223372036854775807").is_ok());
    }

    #[test]
    fn a_default_is_a_fixed_value() {
        for (field, default, example) in [
            ("at:datetime", "now", "2026-12-31 09:00"),
            ("day:date", "CURRENT_DATE", "2026-12-31"),
            ("opens:time", "noon", "09:00"),
        ] {
            let name = field.split(':').next().unwrap();
            assert_eq!(
                message(&format!("{field}:default={default}")),
                format!("field '{name}': the default '{default}' must be a fixed value, such as '{example}'")
            );
        }
    }
}
