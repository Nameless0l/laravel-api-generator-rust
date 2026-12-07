use std::io::Write;
use std::num::NonZero;
use std::panic::resume_unwind;
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;

use minijinja::syntax::SyntaxConfig;
use minijinja::{Environment, UndefinedBehavior, value};
use serde::Serialize;

use crate::graph::Graph;
use crate::view::{Table, tables, view};
use crate::{GeneratorError, Warning};

const TEMPLATES: [(&str, &str); 5] = [
    ("migration", include_str!("../templates/migration.rs.jinja")),
    ("model", include_str!("../templates/model.rs.jinja")),
    ("handlers", include_str!("../templates/handlers.rs.jinja")),
    ("seeder", include_str!("../templates/seeder.rs.jinja")),
    ("tests", include_str!("../templates/tests.rs.jinja")),
];

const RUSTFMT: &str = "rustfmt";

#[derive(Debug)]
pub struct Rendered {
    pub kind: &'static str,
    pub path: String,
    pub owners: Vec<String>,
    pub table: Option<Table>,
    pub content: String,
}

#[derive(Debug)]
pub struct Output {
    pub files: Vec<Rendered>,
    pub warnings: Vec<Warning>,
}

pub fn render(graph: &Graph, app: &Path) -> Result<Output, GeneratorError> {
    let env = environment()?;
    let mut warnings = Vec::new();
    let mut files = Vec::new();

    for table in tables(graph) {
        files.push(Rendered {
            kind: "migration",
            path: String::new(),
            owners: table.owners.clone(),
            content: fill(&env, "migration", &table)?,
            table: Some(table),
        });
    }
    for entity in &graph.entities {
        if entity.soft_deletes {
            let message = format!(
                "{}: soft deletes are not generated yet, rows are deleted for good",
                entity.name
            );
            warnings.push(Warning::about(&entity.name, "unsupported_option", message));
        }
        let view = view(graph, entity, &mut warnings);
        let names = &view.names;
        for (kind, path) in [
            ("model", format!("src/models/{}.rs", names.file)),
            ("handlers", format!("src/http/handlers/{}.rs", names.table)),
            ("seeder", format!("database/seeders/{}.rs", names.table)),
            ("tests", format!("tests/{}.rs", names.table)),
        ] {
            files.push(Rendered {
                kind,
                path,
                owners: vec![entity.name.clone()],
                table: None,
                content: fill(&env, kind, &view)?,
            });
        }
    }

    warnings.extend(format_files(&mut files, app, RUSTFMT));
    Ok(Output { files, warnings })
}

pub fn format_rust(source: &str, app: &Path) -> String {
    rustfmt(source, app, RUSTFMT).unwrap_or_else(|_| source.to_string())
}

fn format_files(files: &mut [Rendered], app: &Path, program: &str) -> Vec<Warning> {
    let workers = thread::available_parallelism().map_or(1, NonZero::get);
    let share = files.len().div_ceil(workers).max(1);
    thread::scope(|scope| {
        let format = |files: &mut [Rendered]| -> Vec<Warning> {
            let refused = files.iter_mut().filter_map(|file| format_file(file, app, program));
            refused.collect()
        };
        let workers: Vec<_> = files
            .chunks_mut(share)
            .map(|files| scope.spawn(move || format(files)))
            .collect();
        let warnings = workers
            .into_iter()
            .map(|worker| worker.join().unwrap_or_else(|panic| resume_unwind(panic)));
        let mut warnings: Vec<Warning> = warnings.flatten().collect();
        warnings.dedup();
        warnings
    })
}

fn format_file(file: &mut Rendered, app: &Path, program: &str) -> Option<Warning> {
    match rustfmt(&file.content, app, program) {
        Ok(formatted) => {
            file.content = formatted;
            None
        }
        // without <stdin>, rustfmt could not run at all
        Err(errors) if errors.contains("<stdin>") => {
            let error = errors.lines().find(|line| line.starts_with("error"))?;
            let path = match &file.table {
                Some(table) => format!("create_{}_table.rs", table.name),
                None => file.path.clone(),
            };
            let message = format!("{path}: the generator wrote code that rustfmt refuses, please report it: {error}");
            Some(Warning::about(&file.owners[0], "invalid_code", message))
        }
        Err(errors) => {
            let error = errors.lines().next().unwrap_or_default();
            let message = format!(
                "rustfmt could not run, so the files are not formatted, fix it and run the command again: {error}"
            );
            Some(Warning::new("unformatted_code", message))
        }
    }
}

fn rustfmt(source: &str, app: &Path, program: &str) -> Result<String, String> {
    let mut child = Command::new(program)
        .args(["--edition", "2024"])
        .current_dir(app)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| error.to_string())?;
    let sent = child.stdin.take().map(|mut stdin| stdin.write_all(source.as_bytes()));
    let output = child.wait_with_output().map_err(|error| error.to_string())?;
    let formatted = String::from_utf8_lossy(&output.stdout).replace("\r\n", "\n");
    if output.status.success() && matches!(sent, Some(Ok(()))) && !formatted.is_empty() {
        Ok(formatted)
    } else {
        Err(String::from_utf8_lossy(&output.stderr).into_owned())
    }
}

fn environment() -> Result<Environment<'static>, minijinja::Error> {
    let mut env = Environment::new();
    env.set_syntax(
        SyntaxConfig::builder()
            .trim_blocks(true)
            .lstrip_blocks(true)
            .keep_trailing_newline(true)
            .build()?,
    );
    env.set_undefined_behavior(UndefinedBehavior::Strict);
    for (name, source) in TEMPLATES {
        env.add_template(name, source)?;
    }
    Ok(env)
}

fn fill(env: &Environment<'static>, template: &str, context: &impl Serialize) -> Result<String, GeneratorError> {
    Ok(env.get_template(template)?.render(value::Serde(context))?)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;
    use crate::graph::{USER, resolve};
    use crate::naming::RESERVED_TYPES;
    use crate::schema::parse_schema;

    const STANDARD: [&str; 10] = [
        "Box", "Err", "None", "Ok", "Option", "Result", "Self", "Some", "String", "Vec",
    ];
    const PRELUDES: [&str; 6] = ["Application", "Enum", "Json", "Query", "Router", "Valid"];

    fn resolved(yaml: &str) -> (Graph, Output) {
        let graph = resolve(parse_schema(yaml, "api-schema.yaml").unwrap().entities).unwrap();
        let output = render(&graph, Path::new(".")).unwrap();
        (graph, output)
    }

    fn words(text: &str) -> BTreeSet<&str> {
        text.split(|c: char| !c.is_alphanumeric() && c != '_').collect()
    }

    fn check(file: &Rendered, models: &BTreeSet<String>) {
        let name = format!("{} {}", file.kind, file.path);
        assert!(
            rustfmt(&file.content, Path::new("."), RUSTFMT).is_ok(),
            "{name}
{}",
            file.content
        );

        for part in file.content.split("#[") {
            let code = part
                .strip_prefix("validate(")
                .map_or(part, |rule| rule.split_once(")]").unwrap().1);
            let bare = words(code).into_iter().filter_map(|word| word.parse::<i64>().ok());
            assert!(
                bare.max() <= Some(i32::MAX.into()),
                "{name} has an integer above 32 bits"
            );
        }

        let statements = file.content.split_inclusive(';');
        let uses: Vec<&str> = statements
            .take_while(|part| part.trim_start().starts_with("use "))
            .collect();
        let body = &file.content[uses.concat().len()..];
        let used = words(body);
        let imported: BTreeSet<&str> = uses
            .iter()
            .flat_map(|import| import.rsplit("::").next().unwrap_or_default().split(','))
            .map(|name| name.trim_matches(|c: char| "{};".contains(c) || c.is_whitespace()))
            .filter(|name| !name.is_empty())
            .collect();

        let spans = body.contains(".days()");
        assert!(
            !spans || imported.contains("ToSpan") || imported.contains("*"),
            "{name} does not import ToSpan"
        );
        for import in &imported {
            let by_method = *import == "ToSpan" && spans;
            assert!(
                *import == "*" || by_method || used.contains(import),
                "{name} does not use {import}"
            );
        }
        for word in used {
            let known = STANDARD.contains(&word) || (PRELUDES.contains(&word) && imported.contains("*"));
            let defined = body.contains(&format!("struct {word}")) || body.contains(&format!("enum {word}"));
            let needed = RESERVED_TYPES.contains(&word) || models.contains(word);
            assert!(
                !needed || known || defined || imported.contains(word),
                "{name} does not import {word}"
            );
        }
    }

    #[test]
    fn unusual_entities_give_files_that_import_what_they_use() {
        let (graph, output) = resolved(
            "
entities:
  Plan: { fields: { code: string primary } }
  Mark: { fields: { plan_code: string }, relations: { plan: belongsTo Plan } }
  Switch: { fields: { type: boolean, seen_on: date }, relations: { owner: belongsTo User } }
  Disk: { fields: { quota: bigint default=5368709120, serial: { type: integer, rules: 'digits:13' } } }
  Event:
    fields: { self: date unique, match: json, opens: time nullable, kind: 'enum(self,2nd) nullable' }
    relations: { plan: belongsTo Plan, related: belongsToMany Related, about: morphTo }
  Related: { fields: { token: uuid primary, weight: decimal default=1 }, relations: { events: morphMany Event } }
",
        );
        let mut models: BTreeSet<String> = graph.entities.iter().flat_map(|entity| graph.exports(entity)).collect();
        models.insert(USER.to_string());
        assert_eq!(output.files.len(), 6 * 5 + 1);
        for file in &output.files {
            check(file, &models);
        }
    }

    #[test]
    fn tests_read_back_what_they_send() {
        let (_, output) = resolved(
            "
entities:
  Team: { fields: { name: string } }
  Price: { fields: { amount: decimal } }
  Setting: { fields: { data: json } }
  Game: { fields: { uuid: uuid primary }, relations: { home: belongsTo Team, away: belongsTo Team } }
  Account:
    fields: { secret: { type: string, rules: confirmed }, step: { type: decimal, rules: 'multiple_of:0.5' } }
",
        );
        let tests = |table: &str| {
            let path = format!("tests/{table}.rs");
            &output.files.iter().find(|file| file.path == path).unwrap().content
        };
        for (table, changes) in [
            ("teams", r#"json!({ "name": "Changed" })"#),
            ("prices", r#"json!({ "amount": "12.34" })"#),
            ("settings", r#"json!({ "data": { "key": "changed" } })"#),
            ("games", r#"json!({ "home_id": payload["home_id"] })"#),
        ] {
            let changes = format!("let changes = {changes};");
            assert!(tests(table).contains(&changes), "{}", tests(table));
            assert!(tests(table).contains(".assert_json(&payload);"), "{}", tests(table));
        }
        let accounts = tests("accounts");
        assert!(accounts.contains(r#""secret": payload["secret"],"#), "{accounts}");
        assert!(!accounts.contains(r#"payload["step"]"#), "{accounts}");
        assert!(accounts.contains("let changes = json!({});"), "{accounts}");
    }

    #[test]
    fn warns_about_what_it_does_not_generate() {
        let (_, output) = resolved(
            r"
entities:
  Ticket:
    softDeletes: true
    fields: { id: { type: bigint, primary: true, rules: 'min:10' }, code: { type: string, rules: 'regex:/\bx\B/' } }
",
        );
        let codes: Vec<&str> = output.warnings.iter().map(|warning| warning.code.as_str()).collect();
        assert_eq!(codes, ["unsupported_option", "unsupported_rule", "incomplete_tests"]);
        let tests = &output.files.last().unwrap().content;
        assert!(
            !tests.contains("payload") && tests.contains("missing_fields_are_rejected"),
            "{tests}"
        );
    }

    #[test]
    fn reports_the_code_that_rustfmt_refuses() {
        let formatted = |content: &str, program: &str| {
            let mut files = [Rendered {
                kind: "model",
                path: "src/models/plot.rs".to_string(),
                owners: vec!["Plot".to_string()],
                table: None,
                content: content.to_string(),
            }];
            let warnings = format_files(&mut files, Path::new("."), program);
            let [file] = files;
            (file.content, warnings)
        };
        let refused = "enum Unit { M² }";
        let message = "src/models/plot.rs: the generator wrote code that rustfmt refuses, please report it: error: unknown start of token: \\u{b2}";
        assert_eq!(
            formatted(refused, "rustfmt"),
            (
                refused.to_string(),
                vec![Warning::about("Plot", "invalid_code", message)]
            )
        );
        assert_eq!(
            formatted("enum  Unit{}", "rustfmt"),
            ("enum Unit {}\n".to_string(), vec![])
        );
    }

    #[test]
    fn reports_once_that_rustfmt_is_missing() {
        let (_, mut output) = resolved("entities: { Post: { fields: { title: string } } }");
        let before: Vec<String> = output.files.iter().map(|file| file.content.clone()).collect();
        let warnings = format_files(&mut output.files, Path::new("."), "no-such-rustfmt");
        let start = "rustfmt could not run, so the files are not formatted, fix it and run the command again: ";
        assert_eq!(warnings.len(), 1);
        assert_eq!(
            (warnings[0].code.as_str(), &warnings[0].entity),
            ("unformatted_code", &None)
        );
        assert!(warnings[0].message.starts_with(start), "{}", warnings[0].message);
        assert!(output.files.iter().map(|file| &file.content).eq(&before));
    }
}
