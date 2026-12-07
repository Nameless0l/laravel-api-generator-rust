use std::ffi::OsString;
use std::io::{ErrorKind, Read, Write, stderr, stdout};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::Parser;
use laravel_api_generator::fields::parse_fields;
use laravel_api_generator::generate::{GenerateRequest, detect, generate};
use laravel_api_generator::manifest::Manifest;
use laravel_api_generator::naming::model_name;
use laravel_api_generator::schema::{Schema, parse_schema};
use laravel_api_generator::workspace::{Action, FileChange, Plan};
use laravel_api_generator::{Entity, GeneratorError, Warning};
use serde_json::{Value, json};

#[derive(Parser)]
#[command(
    name = "cargo-fullapi",
    bin_name = "cargo fullapi",
    version,
    about = "Generate a complete, tested REST API for a Laravel Rust application"
)]
struct Args {
    #[arg(help = "Entity to generate from --fields, or again from its recorded definition")]
    name: Option<String>,
    #[arg(long, help = "Inline fields, as in \"title:string,content:text:nullable\"")]
    fields: Option<String>,
    #[arg(
        long,
        conflicts_with_all = ["name", "fields"],
        help = "Schema file, or - for standard input [default: api-schema.yaml, .yml or .json in the application]"
    )]
    schema: Option<String>,
    #[arg(long, default_value = ".", help = "Application directory")]
    path: PathBuf,
    #[arg(long, help = "Show what would change and write nothing")]
    dry_run: bool,
    #[arg(long, help = "Print one JSON document")]
    json: bool,
    #[arg(
        long,
        help = "Overwrite files edited by hand or written by someone else, except a migration that creates the same table"
    )]
    force: bool,
}

fn main() -> ExitCode {
    let mut argv: Vec<OsString> = std::env::args_os().collect();
    if argv.get(1).is_some_and(|arg| arg == "fullapi") {
        argv.remove(1);
    }
    let json = argv.iter().any(|arg| arg == "--json");
    let dry_run = argv.iter().any(|arg| arg == "--dry-run");
    let args = match Args::try_parse_from(argv) {
        Ok(args) => args,
        Err(error) if error.use_stderr() && json => {
            let text = error.to_string();
            let message = text.lines().next().unwrap_or_default().trim_start_matches("error: ");
            return fail(&GeneratorError::InvalidRequest(message.to_string()), json, dry_run);
        }
        Err(error) => {
            let code = u8::from(error.use_stderr());
            let _ = error.print();
            return code.into();
        }
    };
    let printed = match run(&args) {
        Ok(plan) if json => writeln!(stdout(), "{}", document(&plan, dry_run)),
        Ok(plan) => print_text(&plan, dry_run),
        Err(error) => return fail(&error, json, dry_run),
    };
    match printed {
        Err(error) if error.kind() != ErrorKind::BrokenPipe => ExitCode::FAILURE,
        _ => ExitCode::SUCCESS,
    }
}

fn run(args: &Args) -> Result<Plan, GeneratorError> {
    let root = std::path::absolute(&args.path).unwrap_or_else(|_| args.path.clone());
    detect(&root)?;
    let schema = schema(args, &root)?;
    let request = GenerateRequest {
        entities: schema.entities,
        warnings: schema.warnings,
        whole_schema: args.name.is_none(),
        force: args.force,
        dry_run: args.dry_run,
        stamp: chrono::Utc::now().naive_utc(),
    };
    let plan = generate(&root, request)?;
    if !args.dry_run {
        plan.apply(&root)?;
    }
    Ok(plan)
}

fn schema(args: &Args, root: &Path) -> Result<Schema, GeneratorError> {
    if let Some(source) = &args.schema {
        let mut text = String::new();
        let read = if source == "-" {
            std::io::stdin().read_to_string(&mut text).map(|_| text)
        } else {
            std::fs::read_to_string(source)
        };
        return parse_schema(&read.map_err(|error| GeneratorError::io(source, error))?, source);
    }
    let Some(name) = &args.name else {
        return default_schema(args, root);
    };
    let name = model_name(name)?;
    let recorded = Manifest::load(root)?.entities.shift_remove(&name);
    let entity = match (&args.fields, recorded) {
        (Some(fields), recorded) => Entity {
            fields: parse_fields(fields)?,
            ..recorded.unwrap_or_else(|| Entity::new(&name, Vec::new()))
        },
        (None, Some(entity)) => entity,
        (None, None) => return Err(GeneratorError::UnknownEntity(name)),
    };
    Ok(Schema {
        entities: vec![entity],
        warnings: Vec::new(),
    })
}

fn default_schema(args: &Args, root: &Path) -> Result<Schema, GeneratorError> {
    if args.fields.is_some() {
        let message = r#"--fields needs an entity name, as in cargo fullapi Post --fields="title:string""#;
        return Err(GeneratorError::InvalidRequest(message.to_string()));
    }
    for file in ["api-schema.yaml", "api-schema.yml", "api-schema.json"] {
        if root.join(file).exists() {
            let text = std::fs::read_to_string(root.join(file));
            return parse_schema(&text.map_err(|error| GeneratorError::io(file, error))?, file);
        }
    }
    let message = "nothing to generate, write an api-schema.yaml or pass an entity name with --fields";
    Err(GeneratorError::InvalidRequest(message.to_string()))
}

fn print_text(plan: &Plan, dry_run: bool) -> std::io::Result<()> {
    let mut files = String::new();
    let mut unchanged = 0;
    for change in &plan.changes {
        let label = match change.action {
            Action::Unchanged => {
                unchanged += 1;
                continue;
            }
            _ if change.kept => "kept",
            Action::Create => "create",
            Action::Update => "update",
        };
        files += &format!("{label:<8}{}\n", change.path);
    }
    if unchanged > 0 {
        files += &format!("{unchanged} files unchanged\n");
    }
    let warning = |warning: &Warning| format!("warning: {}\n", warning.message);
    let warnings: String = plan.warnings.iter().map(warning).collect();
    let next = if dry_run {
        "Dry run, nothing was written.\n"
    } else if plan.writes().next().is_some() {
        "Next: laravel migrate, then laravel db:seed\n"
    } else {
        ""
    };
    let files = write!(stdout(), "{files}");
    let warnings = write!(stderr(), "{warnings}");
    files.and(warnings).and(write!(stdout(), "{next}"))
}

fn document(plan: &Plan, dry_run: bool) -> Value {
    let file = |change: &FileChange| {
        let mut file = json!(change);
        if dry_run {
            file["content"] = json!(change.content);
        }
        file
    };
    let files: Vec<Value> = plan.changes.iter().map(file).collect();
    json!({ "protocol": 1, "dryRun": dry_run, "files": files, "warnings": plan.warnings, "errors": [] })
}

fn fail(error: &GeneratorError, json: bool, dry_run: bool) -> ExitCode {
    let _ = if json {
        let error = json!({ "code": error.code(), "message": error.to_string() });
        let document = json!({ "protocol": 1, "dryRun": dry_run, "files": [], "warnings": [], "errors": [error] });
        writeln!(stdout(), "{document}")
    } else {
        writeln!(stderr(), "error: {error}")
    };
    ExitCode::FAILURE
}
