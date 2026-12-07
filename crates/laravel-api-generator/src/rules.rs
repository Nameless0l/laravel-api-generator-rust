use heck::ToSnakeCase;

use crate::naming::{is_identifier, names, rust_ident};
use crate::{Field, FieldType, Warning};

pub(crate) const LONGEST_STRING: usize = 1_000;
pub(crate) const LONGEST_UNIQUE: usize = 768;
const BOUNDS: [&str; 5] = ["min", "max", "size", "between", "multiple_of"];
const COMPARISONS: [&str; 4] = ["gt", "gte", "lt", "lte"];

#[derive(Debug, Default)]
pub struct Rules {
    pub store: Vec<String>,
    pub update: Vec<String>,
    pub warnings: Vec<Warning>,
}

pub(crate) type Range<T> = (Option<T>, Option<T>);

pub fn rules(entity: &str, field: &Field) -> Rules {
    let names = names(entity);
    let on_own_column = |args: &str| args.is_empty() || lookup(field, args) == Some([&names.table, &field.name]);
    let declared_unique = parsed(field).any(|(name, args)| name == "unique" && on_own_column(args));
    let unique = field.unique || field.primary || declared_unique;

    let mut translated: Vec<String> = Vec::new();
    let mut warnings = Vec::new();
    for (rule, (name, args)) in field.rules.iter().zip(parsed(field)) {
        let new = match name {
            "unique" if on_own_column(args) => Some(Vec::new()),
            "unique" if unique => None,
            _ => translate(field, name, args),
        };
        let repeats = |new: &String| {
            translated
                .iter()
                .any(|old| old != new && rule_name(old) == rule_name(new))
        };
        if let Some(new) = new.filter(|new| !new.iter().any(repeats)) {
            for rule in new {
                if !translated.contains(&rule) {
                    translated.push(rule);
                }
            }
        } else {
            let message = format!(
                "{entity}.{}: rule '{rule}' was skipped, add its equivalent to Store{entity} and Update{entity}",
                field.name
            );
            warnings.push(Warning::about(entity, "unsupported_rule", message));
        }
    }

    let (mut store, others): (Vec<String>, Vec<String>) = translated.into_iter().partition(|rule| rule == "bail");
    if field.is_required() {
        store.push("required".to_string());
    }
    store.extend(bounds(field));
    store.extend(others);
    let mut update = store.clone();
    if unique {
        let ident = rust_ident(&field.name);
        store.push(format!("unique({entity}::{ident})"));
        update.push(format!("unique({entity}::{ident}, ignore = route({:?}))", names.snake));
    }
    Rules {
        store,
        update,
        warnings,
    }
}

pub(crate) fn has_rule(field: &Field, wanted: &str) -> bool {
    args_of(field, wanted).is_some()
}

pub(crate) fn args_of<'a>(field: &'a Field, wanted: &str) -> Option<&'a str> {
    applied(field).find(|(name, _)| *name == wanted).map(|(_, args)| args)
}

pub(crate) fn applied(field: &Field) -> impl Iterator<Item = (&str, &str)> {
    parsed(field).filter(|(name, args)| translate(field, name, args).is_some())
}

pub(crate) fn list(args: &str) -> Vec<&str> {
    let mut values = Vec::new();
    let (mut start, mut quoted) = (0, false);
    for (index, ch) in args.char_indices() {
        if ch == '"' && args[start..].trim_start().starts_with('"') {
            quoted = !quoted;
        } else if ch == ',' && !quoted {
            values.push(&args[start..index]);
            start = index + 1;
        }
    }
    values.push(&args[start..]);
    values.into_iter().map(unquoted).collect()
}

fn unquoted(value: &str) -> &str {
    let value = value.trim();
    match value.strip_prefix('"') {
        Some(quoted) => quoted.strip_suffix('"').unwrap_or(quoted),
        None => value,
    }
}

pub(crate) fn lengths(field: &Field) -> Range<usize> {
    let (low, high) = intersection(parsed(field).filter_map(|(name, args)| range(name, args)));
    let high = high.or((field.ty == FieldType::String).then_some(255));
    let longest = match field.ty {
        FieldType::String if field.primary => 255,
        FieldType::String if field.unique => LONGEST_UNIQUE,
        FieldType::String if field.default.is_some() => LONGEST_STRING,
        _ => usize::MAX,
    };
    (low, high.map(|high| high.min(longest)))
}

pub(crate) fn needs_bigint(field: &Field) -> bool {
    let (low, high) = intersection(parsed(field).filter_map(|(name, args)| integer_range(as_bound(name), args)));
    let step = args_of(field, "multiple_of").and_then(|args| args.parse().ok());
    let default = field.default.as_ref().and_then(|default| default.parse().ok());
    let mut numbers = [low, high, step, default].into_iter().flatten();
    field.ty == FieldType::Integer && !field.primary && numbers.any(|number| i32::try_from(number).is_err())
}

pub(crate) fn integers(field: &Field) -> Range<i64> {
    intersection(parsed(field).filter_map(|(name, args)| integer_range(name, args)))
}

pub(crate) fn reals(field: &Field) -> Range<f64> {
    let (low, high) = declared_reals(field);
    if field.ty != FieldType::Decimal {
        return (low, high);
    }
    let edge: f64 = format!("1e{}", whole_digits(field)).parse().unwrap_or(f64::MAX);
    let limit = (edge - 0.01).min(edge.next_down());
    (low.or(Some(-limit)), high.or(Some(limit)))
}

pub(crate) fn too_precise(field: &Field) -> Option<&str> {
    let significant = |number: &str| {
        let mantissa = number.split(['e', 'E']).next().unwrap_or_default().replace('.', "");
        mantissa.trim_start_matches(['+', '-', '0']).trim_end_matches('0').len()
    };
    let mut numbers = numbers(field, &BOUNDS);
    numbers.find(|number| field.ty == FieldType::Decimal && significant(number) > 15)
}

pub(crate) fn decimal_size(field: &Field) -> (usize, usize) {
    let written = numbers(field, &BOUNDS)
        .chain(numbers(field, &COMPARISONS))
        .chain(field.default.as_deref());
    let allowed = args_of(field, "decimal").and_then(|args| list(args).last()?.parse().ok());
    let places = written.map(written_places).chain(allowed).max();
    let places = places.unwrap_or_default().clamp(2, 30);
    (whole_digits(field) + places, places)
}

pub(crate) fn written_places(number: &str) -> usize {
    let (mantissa, exponent) = number.split_once(['e', 'E']).unwrap_or((number, "0"));
    let places = mantissa.split_once('.').map_or(0, |(_, places)| places.len());
    let exponent: i16 = exponent.parse().unwrap_or(0);
    places.saturating_add_signed(-isize::from(exponent))
}

fn numbers<'a>(field: &'a Field, rules: &[&str]) -> impl Iterator<Item = &'a str> {
    parsed(field)
        .filter(|(name, _)| rules.contains(name))
        .flat_map(|(_, args)| list(args))
        .filter(|number| number.parse::<f64>().is_ok_and(f64::is_finite))
}

fn as_bound(name: &str) -> &str {
    match name {
        "gt" | "gte" => "min",
        "lt" | "lte" => "max",
        _ => name,
    }
}

fn whole_digits(field: &Field) -> usize {
    let (low, high) = intersection(parsed(field).filter_map(|(name, args)| real_range(as_bound(name), args)));
    let default = field.default.as_ref().and_then(|default| default.parse().ok());
    let digits = |number: f64| format!("{:.0}", number.trunc().abs()).len();
    let needed = [low, high, default].into_iter().flatten().map(digits);
    let allowed = parsed(field).filter_map(|(name, args)| match name {
        "digits" | "max_digits" => list(args).first()?.parse().ok(),
        "digits_between" => list(args).get(1)?.parse().ok(),
        _ => None,
    });
    needed.chain(allowed).max().unwrap_or_default().clamp(6, 35)
}

fn declared_reals(field: &Field) -> Range<f64> {
    intersection(parsed(field).filter_map(|(name, args)| real_range(name, args)))
}

fn parsed(field: &Field) -> impl Iterator<Item = (&str, &str)> {
    field
        .rules
        .iter()
        .map(|rule| rule.split_once(':').unwrap_or((rule, "")))
}

fn rule_name(rule: &str) -> &str {
    rule.split('(').next().unwrap_or(rule)
}

fn lookup<'a>(field: &'a Field, args: &'a str) -> Option<[&'a str; 2]> {
    let names = match list(args)[..] {
        [table] => [table, &field.name],
        [table, column] => [table, column],
        _ => return None,
    };
    names.iter().all(|name| is_identifier(name)).then_some(names)
}

fn bounds(field: &Field) -> Vec<String> {
    let write = |name: &str, value: Option<String>| value.map(|value| format!("{name}({value})"));
    let between = |low: Option<String>, high: Option<String>, ordered: bool| match (low, high) {
        (Some(low), Some(high)) if ordered => [Some(format!("between({low}, {high})")), None],
        (low, high) => [write("min_value", low), write("max_value", high)],
    };
    let rules = match field.ty {
        FieldType::String | FieldType::Text => {
            let (low, high) = lengths(field);
            [
                write("min_length", low.map(|low| low.to_string())),
                write("max_length", high.map(|high| high.to_string())),
            ]
        }
        FieldType::Integer | FieldType::Bigint => {
            let (low, high) = integers(field);
            let literal = |value: i64| value.to_string();
            between(low.map(literal), high.map(literal), low <= high)
        }
        FieldType::Float | FieldType::Decimal => {
            let (low, high) = reals(field);
            let literal = |value: f64| real_literal(field, value);
            between(low.map(literal), high.map(literal), low <= high)
        }
        FieldType::Json => [Some("min_items(0)".to_string()), None],
        _ => [None, None],
    };
    rules.into_iter().flatten().collect()
}

fn translate(field: &Field, name: &str, args: &str) -> Option<Vec<String>> {
    let implied = || Some(Vec::new());
    let same = || Some(vec![name.to_string()]);
    match (name, &field.ty) {
        ("required" | "nullable" | "sometimes", _) => implied(),
        ("bail" | "filled" | "present", _) => same(),
        ("exists" | "unique", _) => {
            let [table, column] = lookup(field, args)?;
            Some(vec![format!("{name}({table:?}, {column:?})")])
        }
        (_, FieldType::String | FieldType::Text) => text_rule(name, args),
        (_, FieldType::Integer | FieldType::Bigint | FieldType::Float | FieldType::Decimal) => {
            number_rule(field, name, args)
        }
        ("boolean", FieldType::Boolean) => implied(),
        ("accepted" | "declined", FieldType::Boolean) => same(),
        ("array" | "json", FieldType::Json) => implied(),
        ("date", FieldType::Date | FieldType::Datetime) => implied(),
        ("date_format", FieldType::Date) if args == "Y-m-d" => implied(),
        ("date_format", FieldType::Time) if matches!(args, "H:i" | "H:i:s") => implied(),
        ("after", FieldType::Date) if args == "today" => Some(vec!["after_today".into()]),
        ("after_or_equal", FieldType::Date) if args == "today" => Some(vec!["today_or_after".into()]),
        ("before", FieldType::Date) if args == "today" => Some(vec!["before_today".into()]),
        ("before_or_equal", FieldType::Date) if args == "today" => Some(vec!["today_or_before".into()]),
        ("uuid" | "string", FieldType::Uuid) | ("string", FieldType::Enum(_)) => implied(),
        ("in", FieldType::Enum(values)) if values.iter().all(|value| list(args).contains(&value.as_str())) => implied(),
        _ => None,
    }
}

fn text_rule(name: &str, args: &str) -> Option<Vec<String>> {
    if name == "string" || range::<usize>(name, args).is_some() {
        return Some(Vec::new());
    }
    let list = list(args);
    let count = |index: usize| list.get(index)?.parse::<u32>().ok();
    let quoted = |values: &[String]| {
        let values: Vec<String> = values.iter().map(|value| format!("{value:?}")).collect();
        values.join(", ")
    };
    let values: Vec<String> = list.iter().map(|value| value.to_string()).collect();
    let rule = match name {
        "alpha" | "alpha_num" | "alpha_dash" if args == "ascii" => {
            return Some(vec![name.to_string(), "ascii".to_string()]);
        }
        "email" => name.to_string(),
        "alpha" | "alpha_num" | "alpha_dash" | "ascii" | "lowercase" | "uppercase" | "confirmed" | "url" | "uuid"
        | "ulid" | "ip" | "ipv4" | "ipv6" | "mac_address" | "hex_color" | "json" | "date" | "timezone"
            if args.is_empty() =>
        {
            name.to_string()
        }
        "uuid" => format!("uuid({})", count(0).filter(|version| (1..=8).contains(version))?),
        "digits" | "min_digits" | "max_digits" => format!("{name}({})", count(0)?),
        "digits_between" if count(0)? <= count(1)? => format!("{name}({}, {})", count(0)?, count(1)?),
        "regex" | "not_regex" => format!("{name}({})", raw_string(&pattern(args)?)),
        "date_format" => {
            let formats: Option<Vec<String>> = list.iter().map(|format| strftime(format)).collect();
            format!("{name}({})", quoted(&formats?))
        }
        "url" if list.iter().all(|scheme| is_scheme(scheme)) => format!("{name}({})", quoted(&values)),
        _ if args.is_empty() || list.iter().any(|value| value.contains("\"\"")) => return None,
        "in" => format!("one_of({})", quoted(&values)),
        "not_in" => format!("not_one_of({})", quoted(&values)),
        "starts_with" | "ends_with" | "doesnt_start_with" | "doesnt_end_with" => {
            format!("{name}({})", quoted(&values))
        }
        _ => return None,
    };
    Some(vec![rule])
}

fn number_rule(field: &Field, name: &str, args: &str) -> Option<Vec<String>> {
    let integer = matches!(field.ty, FieldType::Integer | FieldType::Bigint);
    let is_bound = if integer {
        integer_range(name, args).is_some()
    } else {
        real_range(name, args).is_some()
    };
    if is_bound || name == "numeric" || (name == "integer" && integer) {
        return Some(Vec::new());
    }
    let argument = match name {
        "multiple_of" if integer => args.parse::<i64>().ok().filter(|step| *step > 0)?.to_string(),
        "multiple_of" => {
            let step = args
                .parse::<f64>()
                .ok()
                .filter(|step| step.is_finite() && *step > 0.0)?;
            real_literal(field, step)
        }
        "decimal" if !integer => {
            let places: Option<Vec<u32>> = list(args).iter().map(|arg| arg.parse().ok()).collect();
            match places?[..] {
                [places] => places.to_string(),
                [low, high] if low <= high => format!("{low}, {high}"),
                _ => return None,
            }
        }
        _ => return None,
    };
    Some(vec![format!("{name}({argument})")])
}

fn range<T: std::str::FromStr>(name: &str, args: &str) -> Option<Range<T>> {
    let list = list(args);
    let value = |index: usize| list.get(index)?.parse::<T>().ok();
    Some(match name {
        "min" => (Some(value(0)?), None),
        "max" => (None, Some(value(0)?)),
        "size" => (Some(value(0)?), Some(value(0)?)),
        "between" => (Some(value(0)?), Some(value(1)?)),
        _ => return None,
    })
}

fn real_range(name: &str, args: &str) -> Option<Range<f64>> {
    range(name, args)
        .filter(|(low, high): &Range<f64>| [low, high].into_iter().flatten().all(|bound| bound.is_finite()))
}

fn integer_range(name: &str, args: &str) -> Option<Range<i64>> {
    let list = list(args);
    let digits = |index: usize| list.get(index)?.parse::<u32>().ok();
    let first_with = |digits: u32| {
        if digits < 2 {
            0
        } else {
            10i64.saturating_pow(digits - 1)
        }
    };
    let last_with = |digits: u32| 10i64.saturating_pow(digits).saturating_sub(1);
    Some(match name {
        "digits" => (Some(first_with(digits(0)?)), Some(last_with(digits(0)?))),
        "digits_between" => (Some(first_with(digits(0)?)), Some(last_with(digits(1)?))),
        "min_digits" => (Some(first_with(digits(0)?)), None),
        "max_digits" => (None, Some(last_with(digits(0)?))),
        _ => range(name, args)?,
    })
}

fn intersection<T: Copy + PartialOrd>(ranges: impl Iterator<Item = Range<T>>) -> Range<T> {
    ranges.fold((None, None), |(low, high), (next_low, next_high)| {
        (
            next_low.filter(|next| low.is_none_or(|low| *next > low)).or(low),
            next_high.filter(|next| high.is_none_or(|high| *next < high)).or(high),
        )
    })
}

fn real_literal(field: &Field, value: f64) -> String {
    if field.ty == FieldType::Float {
        format!("{value:?}")
    } else {
        value.to_string()
    }
}

fn is_scheme(scheme: &str) -> bool {
    scheme.starts_with(|c: char| c.is_ascii_alphabetic())
        && scheme
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '.' | '-'))
}

pub(crate) fn split(rules: &str) -> Vec<String> {
    let mut split: Vec<String> = Vec::new();
    for part in rules.split('|') {
        match split.last_mut() {
            Some(rule) if is_cut_pattern(rule) => *rule = format!("{rule}|{part}"),
            _ => split.push(part.to_string()),
        }
    }
    let rules = split.iter().map(|rule| rule.trim()).filter(|rule| !rule.is_empty());
    rules
        .map(|rule| match rule.split_once(':') {
            Some((name, args)) => format!("{}:{args}", name.to_snake_case()),
            None => rule.to_snake_case(),
        })
        .collect()
}

fn is_cut_pattern(rule: &str) -> bool {
    let (name, args) = rule.split_once(':').unwrap_or((rule, ""));
    matches!(name.to_snake_case().as_str(), "regex" | "not_regex") && delimited(args.trim()).is_none()
}

fn delimited(args: &str) -> Option<(char, &str, &str)> {
    let open = args.chars().next()?;
    let close = match open {
        '(' => ')',
        '[' => ']',
        '{' => '}',
        '<' => '>',
        other => other,
    };
    let (body, flags) = args[open.len_utf8()..].rsplit_once(close)?;
    let mut depth = 0usize;
    let mut chars = body.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            chars.next()?;
        } else if open != close && ch == open {
            depth += 1;
        } else if open != close && ch == close {
            depth = depth.checked_sub(1)?;
        }
    }
    (depth == 0 && flags.chars().all(|flag| flag.is_ascii_alphabetic())).then_some((open, body, flags))
}

pub(crate) fn pattern(args: &str) -> Option<String> {
    let (open, body, flags) = delimited(args)?;
    let inline: String = flags.chars().filter(|flag| !matches!(flag, 'u' | 'D')).collect();
    if !inline.chars().all(|flag| matches!(flag, 'i' | 'm' | 's' | 'x')) {
        return None;
    }
    let body = if open == '/' {
        body.replace(r"\/", "/")
    } else {
        body.to_string()
    };
    let pattern = if inline.is_empty() {
        body
    } else {
        format!("(?{inline}){body}")
    };
    regex::Regex::new(&pattern).ok().map(|_| pattern)
}

fn raw_string(text: &str) -> String {
    if text.chars().any(char::is_control) {
        return format!("{text:?}");
    }
    let mut hashes = String::new();
    while text.contains(&format!("\"{hashes}")) {
        hashes.push('#');
    }
    format!("r{hashes}\"{text}\"{hashes}")
}

pub(crate) fn strftime(format: &str) -> Option<String> {
    let mut output = String::new();
    let mut chars = format.chars();
    while let Some(ch) = chars.next() {
        match ch {
            'd' | 'm' | 'Y' | 'y' | 'H' => output.extend(['%', ch]),
            'i' => output.push_str("%M"),
            's' => output.push_str("%S"),
            '\\' => output.push(chars.next().filter(|escaped| *escaped != '%')?),
            _ if ch.is_ascii_alphabetic() || ch == '%' => return None,
            _ => output.push(ch),
        }
    }
    let has = |part: &str| output.contains(part);
    let date = [has("%Y") || has("%y"), has("%m"), has("%d")];
    let complete = if date.contains(&true) {
        !date.contains(&false)
    } else {
        has("%H")
    };
    let ordered = (has("%H") || !has("%M")) && (has("%M") || !has("%S"));
    (complete && ordered).then_some(output)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fields::parse_shorthand;

    fn rules_of(spec: &str, list: &[&str]) -> Rules {
        let mut field = parse_shorthand("code", spec).unwrap();
        field.rules = list.iter().map(|rule| rule.to_string()).collect();
        rules("Item", &field)
    }

    fn store(spec: &str, list: &str) -> String {
        let rules = rules_of(spec, &list.split('|').collect::<Vec<_>>());
        assert_eq!(rules.warnings, [], "{list}");
        rules.store.join(", ")
    }

    #[test]
    fn requires_and_limits_by_default() {
        assert_eq!(rules_of("string", &[]).store, ["required", "max_length(255)"]);
        assert_eq!(rules_of("text nullable", &[]).store, [""; 0]);
        assert_eq!(
            rules_of("decimal nullable", &[]).store,
            ["between(-999999.99, 999999.99)"]
        );
        assert_eq!(store("integer default=0", "min:0"), "min_value(0)");
        assert_eq!(store("text nullable", "required|bail"), "bail, required");
    }

    #[test]
    fn ignores_the_current_row_on_update() {
        let expected = [
            "required",
            "max_length(255)",
            "unique(Item::code, ignore = route(\"item\"))",
        ];
        assert_eq!(rules_of("string unique", &[]).update, expected);
        assert_eq!(rules_of("string unique", &[]).store[2], "unique(Item::code)");
        assert_eq!(rules_of("string unique", &["max:2000"]).store[1], "max_length(768)");
        for rule in ["unique", "unique:items", "unique:items,code"] {
            assert_eq!(rules_of("string", &[rule]).update, expected);
        }
    }

    #[test]
    fn looks_up_the_tables_it_is_given() {
        assert_eq!(
            store("text", "exists:countries,iso"),
            r#"required, exists("countries", "iso")"#
        );
        assert_eq!(
            store("text", "exists:countries"),
            r#"required, exists("countries", "code")"#
        );
        assert_eq!(
            store("text", "unique:archives"),
            r#"required, unique("archives", "code")"#
        );
        for rule in ["exists", r"exists:App\Models\Country,code", "unique:items,code,1"] {
            assert_eq!(rules_of("text", &[rule]).warnings.len(), 1, "{rule}");
        }
        assert_eq!(rules_of("text unique", &["unique:archives"]).warnings.len(), 1);
    }

    #[test]
    fn cuts_the_rules_at_the_pipes_outside_a_pattern() {
        let same = |text: &str, rules: &[&str]| assert_eq!(split(text), rules, "{text}");
        same("min:3| max:10 |", &["min:3", "max:10"]);
        same("Min:3|requiredIf:a,b", &["min:3", "required_if:a,b"]);
        same(
            "min:1|regex:/^(a | b)$/i|max:3",
            &["min:1", "regex:/^(a | b)$/i", "max:3"],
        );
        same(r"not_regex:/^a\/|b$/ |max:3", &[r"not_regex:/^a\/|b$/", "max:3"]);
        same("regex:{^(a|b)$}|max:3", &["regex:{^(a|b)$}", "max:3"]);
        same("regex:/^a|max:3", &["regex:/^a|max:3"]);
        same("min:1| Regex:/^a{1,3}$/|max:3", &["min:1", "regex:/^a{1,3}$/", "max:3"]);
        same(r"regex:/^a\\/|max:3", &[r"regex:/^a\\/", "max:3"]);
        same("regex:{^(a{2}|b)$}|max:3", &["regex:{^(a{2}|b)$}", "max:3"]);
        same(r"regex:(^\(|(a|b)$)i|max:3", &[r"regex:(^\(|(a|b)$)i", "max:3"]);
    }

    #[test]
    fn reads_the_arguments_of_a_rule_as_csv() {
        assert_eq!(list(r#""a,b",c"#), ["a,b", "c"]);
        assert_eq!(list(r#"a, "b, c" ,"d""#), ["a", "b, c", "d"]);
        assert_eq!(list(r#"5",6","#), [r#"5""#, r#"6""#, ""]);
        assert_eq!(list(r#""a,b"#), ["a,b"]);
        assert_eq!(store("text", r#"in:"",a"#), r#"required, one_of("", "a")"#);
        assert_eq!(store("text", r#"in:"a,b",c"#), r#"required, one_of("a,b", "c")"#);
        assert_eq!(store("enum(a,b)", r#"in:"a","b""#), "required");
        assert_eq!(rules_of("text", &[r#"in:"say ""hi""",b"#]).warnings.len(), 1);
    }

    #[test]
    fn translates_text_rules() {
        assert_eq!(store("text", "between:3,50"), "required, min_length(3), max_length(50)");
        assert_eq!(store("string", "size:4"), "required, min_length(4), max_length(4)");
        assert_eq!(store("text", "in:a,b"), r#"required, one_of("a", "b")"#);
        assert_eq!(store("text", "alpha_dash:ascii|ascii"), "required, alpha_dash, ascii");
        assert_eq!(store("text", "email:rfc,dns"), "required, email");
        assert_eq!(store("text", "url:https"), r#"required, url("https")"#);
        assert_eq!(store("text", "uuid:4"), "required, uuid(4)");
        assert_eq!(store("text", "ip"), "required, ip");
        assert_eq!(
            store("text", r"date_format:d/m/Y H:i,Y-m-d\TH:i"),
            r#"required, date_format("%d/%m/%Y %H:%M", "%Y-%m-%dT%H:%M")"#
        );
    }

    #[test]
    fn translates_number_rules() {
        assert_eq!(store("integer", "between:1,5"), "required, between(1, 5)");
        assert_eq!(store("integer", "digits:4"), "required, between(1000, 9999)");
        assert_eq!(store("bigint", "max_digits:10"), "required, max_value(9999999999)");
        assert_eq!(store("float", "min:0"), "required, min_value(0.0)");
        assert_eq!(store("decimal", "min:0"), "required, between(0, 999999.99)");
        assert_eq!(
            store("decimal", "max:100000000"),
            "required, between(-999999999.99, 100000000)"
        );
        assert_eq!(
            store("decimal", "decimal:2,4|between:0,1"),
            "required, between(0, 1), decimal(2, 4)"
        );
    }

    #[test]
    fn a_decimal_holds_every_number_of_its_rules() {
        let size = |spec: &str, rules: &str| {
            let mut field = parse_shorthand("price", spec).unwrap();
            field.rules = split(rules);
            decimal_size(&field)
        };
        for (rules, expected) in [
            ("", (8, 2)),
            ("digits:7", (9, 2)),
            ("max_digits:7", (9, 2)),
            ("digits_between:2,7", (9, 2)),
            ("min_digits:7", (8, 2)),
            ("min:0|max:999999.999", (9, 3)),
            ("between:0.0001,5", (10, 4)),
            ("size:1.12345", (11, 5)),
            ("gte:0.125", (9, 3)),
            ("lt:100000000", (11, 2)),
            ("gt:other", (8, 2)),
        ] {
            assert_eq!(size("decimal", rules), expected, "{rules}");
        }
        assert_eq!(size("decimal default=1e-5", ""), (11, 5));
        assert_eq!(size("decimal default=1.5e3", ""), (8, 2));
    }

    #[test]
    fn a_decimal_never_accepts_more_than_its_column() {
        let between = |rule: &str| rules_of("decimal", &[rule]).store.remove(1);
        assert_eq!(between("digits:13"), "between(-9999999999999.99, 9999999999999.99)");
        assert_eq!(between("digits:15"), "between(-999999999999999.9, 999999999999999.9)");
        assert_eq!(
            between("max:100000000000000000000"),
            "between(-999999999999999900000, 100000000000000000000)"
        );
    }

    #[test]
    fn writes_each_rule_once() {
        assert_eq!(
            store("string", "min:3|max:50|between:5,90"),
            "required, min_length(5), max_length(50)"
        );
        assert_eq!(store("integer", "min:1|max:9|digits:1"), "required, between(1, 9)");
        assert_eq!(store("integer", "min:9|max:1"), "required, min_value(9), max_value(1)");
        let twice = rules_of("text", &["regex:/a/", "regex:/b/"]);
        assert_eq!(twice.store, ["required", r#"regex(r"a")"#]);
        assert!(twice.warnings[0].message.contains("'regex:/b/'"));
    }

    #[test]
    fn translates_the_other_rules() {
        assert_eq!(store("date", "after_or_equal:today"), "required, today_or_after");
        assert_eq!(store("date", "date_format:Y-m-d"), "required");
        assert_eq!(store("boolean", "accepted"), "required, accepted");
        assert_eq!(store("json", "array"), "required, min_items(0)");
        assert_eq!(store("enum(a,b)", "in:a,b"), "required");
    }

    #[test]
    fn translates_regular_expressions() {
        assert_eq!(store("text", "regex:/^[a-z]+$/"), r#"required, regex(r"^[a-z]+$")"#);
        assert_eq!(
            store("text", r"regex:/^\/api\//iu"),
            r#"required, regex(r"(?i)^/api/")"#
        );
        assert_eq!(
            store("text", r##"not_regex:#"admin"#"##),
            r##"required, not_regex(r#""admin""#)"##
        );
        assert_eq!(store("text", "regex:{^a{2}$}"), r#"required, regex(r"^a{2}$")"#);
        assert_eq!(store("text", "regex:/a\rb/"), r#"required, regex("a\rb")"#);
        assert_eq!(store("text", "regex:/a\n\"\\d\"/"), r#"required, regex("a\n\"\\d\"")"#);
    }

    #[test]
    fn reports_rules_without_an_equivalent() {
        for rule in [
            "active_url",
            "same:other",
            "regex:/(?=a)b/",
            "regex:/a/U",
            "min:abc",
            "uuid:9",
            "url:1http",
            "in:",
            "digits_between:5,2",
            "date_format:m/Y",
            "date_format:i:s",
        ] {
            let rules = rules_of("string", &[rule]);
            let message =
                format!("Item.code: rule '{rule}' was skipped, add its equivalent to StoreItem and UpdateItem");
            assert_eq!(rules.store, ["required", "max_length(255)"], "{rule}");
            assert_eq!(rules.warnings, [Warning::about("Item", "unsupported_rule", message)]);
        }
        assert_eq!(rules_of("integer", &["in:1,2"]).warnings.len(), 1);
        assert_eq!(rules_of("decimal", &["integer"]).warnings.len(), 1);
    }
}
