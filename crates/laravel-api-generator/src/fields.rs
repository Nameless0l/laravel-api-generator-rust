use crate::naming::{is_identifier, variant_name};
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
    Ok(fields)
}

pub fn parse_shorthand(name: &str, spec: &str) -> Result<Field, GeneratorError> {
    parse_tokens(name, split_outside_parens(spec, char::is_whitespace))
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
    if let Some(default) = &field.default {
        let valid = match &field.ty {
            FieldType::Integer => default.parse::<i32>().is_ok(),
            FieldType::Bigint => default.parse::<i64>().is_ok(),
            FieldType::Float | FieldType::Decimal => default.parse::<f64>().is_ok_and(f64::is_finite),
            FieldType::Boolean => matches!(default.as_str(), "true" | "false" | "1" | "0"),
            FieldType::Enum(values) => values.contains(default),
            _ => true,
        };
        if !valid {
            return fail(&format!("'{default}' is not a valid default"));
        }
    }
    Ok(())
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
            lower if lower.starts_with("default=") => field.default = Some(token["default=".len()..].to_string()),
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
    split_outside_parens(spec, char::is_whitespace)
        .into_iter()
        .flat_map(|token| {
            if token.starts_with("default=") {
                vec![token]
            } else {
                split_outside_parens(&token, |c| c == ':')
            }
        })
        .collect()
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
            message("day:date:primary"),
            "field 'day': a primary key must be a string, an integer, a bigint or a uuid"
        );
    }
}
