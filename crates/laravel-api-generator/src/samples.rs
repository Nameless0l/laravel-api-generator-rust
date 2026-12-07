use chrono::NaiveDate;
use regex::Regex;
use regex_syntax::hir::{Class, Hir, HirKind};

use crate::mapping::integer_literal;
use crate::naming::rust_ident;
use crate::rules::{
    Range, applied, args_of, decimal_size, has_rule, integers, lengths, list, pattern, reals, strftime, written_places,
};
use crate::{Field, FieldType};

const UUIDS: [&str; 2] = [
    "0190d1e4-8f3a-7c2b-9d4e-5f6a7b8c9d0e",
    "0190d1e4-9a4b-7d3c-8e5f-6a7b8c9d0e1f",
];

const FORMATS: [(&str, [&str; 2]); 11] = [
    ("email", ["sample@example.com", "changed@example.com"]),
    ("uuid", UUIDS),
    ("ulid", ["01ARZ3NDEKTSV4RRFFQ69G5FAV", "01BX5ZZKBKACTAV9WEVGEMMVRZ"]),
    ("ip", ["192.0.2.1", "192.0.2.2"]),
    ("ipv4", ["192.0.2.1", "192.0.2.2"]),
    ("ipv6", ["2001:db8::1", "2001:db8::2"]),
    ("mac_address", ["00:00:5e:00:53:01", "00:00:5e:00:53:02"]),
    ("hex_color", ["#1e90ff", "#ff6347"]),
    ("json", ["{}", "[]"]),
    ("timezone", ["UTC", "Europe/Paris"]),
    ("date", ["2026-01-31", "2026-02-28"]),
];

pub fn sample(field: &Field, changed: bool) -> Option<String> {
    let index = usize::from(changed);
    if has_rule(field, "exists") {
        return None;
    }
    Some(match &field.ty {
        FieldType::String | FieldType::Text => format!("{:?}", text_sample(field, changed)?),
        FieldType::Integer | FieldType::Bigint => {
            let step = args_of(field, "multiple_of").and_then(|args| args.parse().ok());
            integer_literal(pick([1, 7], integers(field), step.unwrap_or(1), changed)?)
        }
        FieldType::Float | FieldType::Decimal => real_sample(field, changed)?,
        FieldType::Boolean if has_rule(field, "accepted") => "true".to_string(),
        FieldType::Boolean if has_rule(field, "declined") => "false".to_string(),
        FieldType::Boolean => ["true", "false"][index].to_string(),
        FieldType::Json => [r#"{ "key": "value" }"#, r#"{ "key": "changed" }"#][index].to_string(),
        FieldType::Date => {
            let year = if has_rule(field, "after") || has_rule(field, "after_or_equal") {
                2099
            } else if has_rule(field, "before") || has_rule(field, "before_or_equal") {
                2020
            } else {
                2026
            };
            format!("\"{year}-{}\"", ["01-31", "02-28"][index])
        }
        FieldType::Datetime => [r#""2026-01-31T09:30:00Z""#, r#""2026-02-28T14:00:00Z""#][index].to_string(),
        FieldType::Time => [r#""09:30:00""#, r#""14:00:00""#][index].to_string(),
        FieldType::Uuid => format!("{:?}", UUIDS[index]),
        FieldType::Enum(values) => format!("{:?}", values.get(index).or(values.first())?),
    })
}

pub fn is_shown_as_sent(field: &Field, sample: &str) -> bool {
    let number = sample.trim_matches('"');
    field.ty != FieldType::Decimal
        || (number.len() < 16 && !number.ends_with('0') && written_places(number) == decimal_size(field).1)
}

fn text_sample(field: &Field, changed: bool) -> Option<String> {
    let index = usize::from(changed);
    let first = |rule: &str| args_of(field, rule).map(|args| list(args)[0]);
    let count = |rule: &str| first(rule)?.parse::<usize>().ok();
    let name = rust_ident(&field.name);
    let named = |part: &str| field.rules.is_empty() && name.split('_').any(|word| word == part);

    let text = if let Some(choices) = args_of(field, "in").map(list) {
        choices.get(index).unwrap_or(&choices[0]).to_string()
    } else if let Some(pattern) = args_of(field, "regex").and_then(pattern) {
        let hir = regex_syntax::parse(&pattern).ok()?;
        let (low, high) = lengths(field);
        let enough = low.unwrap_or(0).max(crate::rules::LONGEST_STRING);
        let longest = high.map_or(enough, |high| high.min(enough));
        let matching = |repeat| {
            let (mut text, mut room) = (String::new(), longest);
            write_match(&hir, repeat, changed, &mut room, &mut text).map(|()| text)
        };
        return (1..=255).map_while(matching).find(|text| passes(field, text));
    } else if let Some(format) = first("date_format") {
        let (month, day) = [(1, 31), (2, 28)][index];
        let moment = NaiveDate::from_ymd_opt(2026, month, day)?.and_hms_opt(9, 30, 0)?;
        moment.format(&strftime(format)?).to_string()
    } else if has_rule(field, "url") || named("url") {
        let scheme = first("url").filter(|scheme| !scheme.is_empty()).unwrap_or("https");
        format!("{scheme}://example.com/{}", ["sample", "changed"][index])
    } else if let Some((name, samples)) = FORMATS.iter().find(|(name, _)| has_rule(field, name) || named(name)) {
        let mut text = samples[index].to_string();
        if let Some(version) = count("uuid").filter(|_| *name == "uuid") {
            text.replace_range(14..15, &version.to_string());
        }
        text
    } else if let Some(digits) = ["digits", "digits_between", "min_digits"].into_iter().find_map(count) {
        ["1", "2"][index].repeat(digits.max(1))
    } else if has_rule(field, "max_digits") {
        ["1", "2"][index].to_string()
    } else {
        word(field, ["Sample", "Changed"][index])
    };
    passes(field, &text).then_some(text)
}

fn word(field: &Field, start: &str) -> String {
    let (low, high) = lengths(field);
    let affix = |rule: &str| args_of(field, rule).map_or("", |args| list(args)[0]);
    let (prefix, suffix) = (affix("starts_with"), affix("ends_with"));
    let around = prefix.chars().count() + suffix.chars().count();
    let mut word = start.to_string();
    let missing = low.unwrap_or(0).saturating_sub(around + word.len());
    word.extend(std::iter::repeat_n('x', missing));
    word.truncate(high.unwrap_or(usize::MAX).saturating_sub(around));
    if has_rule(field, "lowercase") {
        word = word.to_lowercase();
    } else if has_rule(field, "uppercase") {
        word = word.to_uppercase();
    }
    format!("{prefix}{word}{suffix}")
}

fn passes(field: &Field, text: &str) -> bool {
    let length = text.chars().count();
    let (low, high) = lengths(field);
    let fits = length > 0 && low.is_none_or(|low| length >= low) && high.is_none_or(|high| length <= high);
    let all = |test: fn(char) -> bool| text.chars().all(test);
    fits && applied(field).all(|(name, args)| {
        let any = |test: fn(&str, &str) -> bool| list(args).iter().any(|arg| test(text, arg));
        match name {
            "in" => any(|text, arg| text == arg),
            "not_in" => !any(|text, arg| text == arg),
            "starts_with" => any(|text, arg| text.starts_with(arg)),
            "ends_with" => any(|text, arg| text.ends_with(arg)),
            "doesnt_start_with" => !any(|text, arg| text.starts_with(arg)),
            "doesnt_end_with" => !any(|text, arg| text.ends_with(arg)),
            "lowercase" => text == text.to_lowercase(),
            "uppercase" => text == text.to_uppercase(),
            "alpha" => all(char::is_alphabetic),
            "alpha_num" => all(char::is_alphanumeric),
            "alpha_dash" => all(|c| c.is_alphanumeric() || matches!(c, '-' | '_')),
            "ascii" => text.is_ascii(),
            "regex" => matches(args, text),
            "not_regex" => !matches(args, text),
            _ => true,
        }
    })
}

fn matches(args: &str, text: &str) -> bool {
    let regex = pattern(args).and_then(|pattern| Regex::new(&pattern).ok());
    regex.is_some_and(|regex| regex.is_match(text))
}

fn write_match(hir: &Hir, repeat: u32, changed: bool, room: &mut usize, text: &mut String) -> Option<()> {
    match hir.kind() {
        HirKind::Empty | HirKind::Look(_) => {}
        HirKind::Literal(literal) => {
            let literal = std::str::from_utf8(&literal.0).ok()?;
            *room = room.checked_sub(literal.chars().count())?;
            text.push_str(literal);
        }
        HirKind::Class(Class::Bytes(_)) => return None,
        HirKind::Class(Class::Unicode(class)) => {
            let ranges = class.ranges();
            let contains = |ch: &char| ranges.iter().any(|range| (range.start()..=range.end()).contains(ch));
            let (usual, edge) = if changed {
                (['z', 'Z', '9', ' '], ranges.last()?.end())
            } else {
                (['a', 'A', '0', ' '], ranges.first()?.start())
            };
            *room = room.checked_sub(1)?;
            text.push(usual.into_iter().find(contains).unwrap_or(edge));
        }
        HirKind::Repetition(repetition) => {
            for _ in 0..repeat.max(repetition.min).min(repetition.max.unwrap_or(u32::MAX)) {
                let before = *room;
                write_match(&repetition.sub, repeat, changed, room, text)?;
                if *room == before {
                    break;
                }
            }
        }
        HirKind::Capture(capture) => write_match(&capture.sub, repeat, changed, room, text)?,
        HirKind::Concat(parts) => {
            for part in parts {
                write_match(part, repeat, changed, room, text)?;
            }
        }
        HirKind::Alternation(choices) => {
            let choice = if changed { choices.last() } else { choices.first() };
            write_match(choice?, repeat, changed, room, text)?;
        }
    }
    Some(())
}

fn real_sample(field: &Field, changed: bool) -> Option<String> {
    let is_decimal = field.ty == FieldType::Decimal;
    let required_places = args_of(field, "decimal").and_then(|args| list(args)[0].parse().ok());
    let required_places: usize = required_places.unwrap_or(0);
    let step = args_of(field, "multiple_of").unwrap_or("0");
    let usual_places = if is_decimal { decimal_size(field).1.min(6) } else { 1 };
    let places = required_places.max(written_places(step)).max(usual_places);

    let scale = 10f64.powi(places as i32);
    let (low, high) = reals(field);
    let mut low = low.map(|low| (low * scale - 1e-6).ceil() as i64);
    let mut high = high.map(|high| (high * scale + 1e-6).floor() as i64);
    let step = (step.parse::<f64>().ok()? * scale).round() as i64;
    if is_decimal && step == 0 && low < high {
        low = low.map(|low| low + i64::from(low % 10 == 0));
        high = high.map(|high| high - i64::from(high % 10 == 0));
    }
    let preferred = if is_decimal { [9.999999, 12.345678] } else { [1.5, 2.5] };
    let preferred = preferred.map(|value| (value * scale) as i64);
    let value = pick(preferred, (low, high), step, changed)? as f64 / scale;
    if is_decimal {
        return Some(format!("\"{value:.places$}\""));
    }
    let literal = format!("{value:?}");
    (written_places(&literal) >= required_places).then_some(literal)
}

fn pick(preferred: [i64; 2], (low, high): Range<i64>, step: i64, changed: bool) -> Option<i64> {
    let step = step.max(1);
    let fits = |value: &i64| low.is_none_or(|low| *value >= low) && high.is_none_or(|high| *value <= high);
    let nearest = |wanted: i64| {
        let wanted = low.map_or(wanted, |low| wanted.max(low));
        let above = wanted.saturating_add((step - wanted.rem_euclid(step)) % step);
        let below = high.map(|high| high.saturating_sub(high.rem_euclid(step)));
        [Some(above), below].into_iter().flatten().find(fits)
    };
    let first = nearest(preferred[0])?;
    if !changed {
        return Some(first);
    }
    let others = [nearest(preferred[1]), first.checked_add(step), first.checked_sub(step)];
    let other = others
        .into_iter()
        .flatten()
        .find(|value| *value != first && fits(value));
    other.or(Some(first))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fields::parse_shorthand;

    fn named(name: &str, spec: &str, rules: &str) -> Field {
        let mut field = parse_shorthand(name, spec).unwrap();
        field.rules = rules
            .split('|')
            .filter(|rule| !rule.is_empty())
            .map(String::from)
            .collect();
        field
    }

    fn samples(spec: &str, rules: &str) -> [String; 2] {
        [false, true].map(|changed| sample(&named("code", spec, rules), changed).unwrap())
    }

    #[test]
    fn samples_text_that_passes_its_rules() {
        assert_eq!(samples("string", ""), [r#""Sample""#, r#""Changed""#]);
        assert_eq!(samples("text", "min:10"), [r#""Samplexxxx""#, r#""Changedxxx""#]);
        assert_eq!(samples("string", "max:3|uppercase"), [r#""SAM""#, r#""CHA""#]);
        assert_eq!(
            samples("string", "starts_with:SKU-|size:6"),
            [r#""SKU-Sa""#, r#""SKU-Ch""#]
        );
        assert_eq!(samples("string", "in:a,b"), [r#""a""#, r#""b""#]);
        assert_eq!(samples("string", "digits:4"), [r#""1111""#, r#""2222""#]);
        assert_eq!(samples("string", "url:ftp")[0], r#""ftp://example.com/sample""#);
        assert_eq!(
            samples("string", "uuid:4")[0],
            r#""0190d1e4-8f3a-4c2b-9d4e-5f6a7b8c9d0e""#
        );
        assert_eq!(
            samples("string", "date_format:d/m/Y"),
            [r#""31/01/2026""#, r#""28/02/2026""#]
        );
        assert_eq!(
            sample(&named("contact_email", "string", ""), false).as_deref(),
            Some(r#""sample@example.com""#)
        );
    }

    #[test]
    fn samples_text_that_matches_a_pattern() {
        assert_eq!(
            samples("string", r"regex:/^[A-Z]{3}-\d{2}$/"),
            [r#""AAA-00""#, r#""ZZZ-99""#]
        );
        assert_eq!(samples("string", "regex:/^[a-z]+$/|min:4"), [r#""aaaa""#, r#""zzzz""#]);
        assert_eq!(samples("string", r"regex:/\bv\d\b/"), [r#""v0""#, r#""v9""#]);
        let mut color = named("color", "string", "");
        color.rules = vec!["regex:/^(red|blue)$/".into()];
        assert_eq!(
            [false, true].map(|changed| sample(&color, changed).unwrap()),
            [r#""red""#, r#""blue""#]
        );
        assert_eq!(samples("string", "regex:/(?=a)b/"), [r#""Sample""#, r#""Changed""#]);
    }

    #[test]
    fn gives_up_at_once_on_a_pattern_that_never_passes() {
        let started = std::time::Instant::now();
        for (spec, rules) in [
            (
                "string",
                r"regex:/^(([a-z0-9]+(-[a-z0-9]+)*)\.)+[a-z]{2,}$/|ends_with:.fr",
            ),
            ("string", "uppercase|regex:/^(((([a-z]+)+)+)+)$/"),
            ("text", "uppercase|regex:/^(((([a-z]+)+)+)+)$/"),
            ("text", "max:9000000|uppercase|regex:/^(((([a-z]+)+)+)+)$/"),
            ("text", "uppercase|regex:/^((((^*)*)*)*)*(((($?)+)+)+)+a$/"),
        ] {
            assert_eq!(sample(&named("code", spec, rules), false), None, "{rules}");
        }
        assert!(started.elapsed().as_secs() < 30, "{:?}", started.elapsed());
    }

    #[test]
    fn a_pattern_fills_the_length_its_field_allows() {
        let length = |spec: &str, rules: &str| samples(spec, rules)[0].len() - 2;
        assert_eq!(length("string", "regex:/^[a-z]+$/|min:255"), 255);
        assert_eq!(length("string", "regex:/^([a-z]{9}-)+$/|min:250|max:250"), 250);
        assert_eq!(length("text", "regex:/^([a-z]{9}-)+$/|min:1000"), 1000);
        assert_eq!(length("text", "regex:/^([a-z]{9}-)+$/|min:1500"), 1500);
    }

    #[test]
    fn samples_numbers_and_dates_that_pass_their_rules() {
        assert_eq!(samples("integer", ""), ["1", "7"]);
        assert_eq!(samples("integer", "min:18"), ["18", "19"]);
        assert_eq!(samples("integer", "max:0"), ["0", "-1"]);
        assert_eq!(samples("integer", "digits:4|multiple_of:12"), ["1008", "1020"]);
        assert_eq!(samples("bigint", "digits:11"), ["10000000000_i64", "10000000001_i64"]);
        assert_eq!(samples("float", "between:0,2"), ["1.5", "2.0"]);
        assert_eq!(samples("float", "multiple_of:0.25"), ["1.5", "2.5"]);
        assert_eq!(samples("decimal", ""), [r#""9.99""#, r#""12.34""#]);
        assert_eq!(samples("decimal", "max:5|decimal:2"), [r#""4.99""#, r#""4.98""#]);
        assert_eq!(samples("decimal", "min:100"), [r#""100.01""#, r#""100.02""#]);
        assert_eq!(samples("decimal", "decimal:0,4"), [r#""9.9999""#, r#""12.3456""#]);
        assert_eq!(samples("decimal", "size:0.29")[0], r#""0.29""#);
        assert_eq!(samples("date", "after:today"), [r#""2099-01-31""#, r#""2099-02-28""#]);
        assert_eq!(samples("enum(a,b)", ""), [r#""a""#, r#""b""#]);
    }

    #[test]
    fn knows_the_decimals_that_lose_a_zero() {
        let shown = |rules: &str| is_shown_as_sent(&named("price", "decimal", rules), &samples("decimal", rules)[0]);
        assert!(["", "max:5", "min:100", "decimal:0,4"].into_iter().all(shown));
        assert!(!["size:5", "multiple_of:0.5", "decimal:0,12"].into_iter().any(shown));
    }

    #[test]
    fn gives_up_when_no_value_can_pass() {
        for (spec, rules) in [
            ("string", "exists:countries"),
            ("string", "min:9|max:3"),
            ("string", "email|ends_with:@corp.com"),
            ("string", r"regex:/\bv\B/"),
            ("string", "not_regex:/^S/"),
            ("integer", "min:9|max:3"),
            ("float", "decimal:3"),
        ] {
            assert_eq!(sample(&named("code", spec, rules), false), None, "{rules}");
        }
    }
}
