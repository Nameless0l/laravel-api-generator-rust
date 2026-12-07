use std::ffi::OsString;
use std::path::Path;
use std::process::Stdio;

use assert_cmd::Command;
use predicates::prelude::*;
use predicates::str::{contains, is_empty};
use serde_json::{Value, json};

const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures");
const CITY: &str = "entities: { City: { fields: { name: string }, relations: { country: belongsTo Country } }, \
                    Country: { fields: { name: string } } }";

struct App(tempfile::TempDir);

impl App {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        copy(&Path::new(FIXTURES).join("skeleton"), dir.path());
        Self(dir)
    }

    fn with_schema(name: &str) -> Self {
        let app = Self::new();
        std::fs::write(app.0.path().join(name), CITY).unwrap();
        app
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_cargo-fullapi"));
        command.arg("fullapi").arg("--path").arg(self.0.path()).args(args);
        command
    }

    fn json(&self, args: &[&str]) -> Value {
        let output = self.command(args).arg("--json").output().unwrap();
        let document: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(document["protocol"], 1);
        assert_eq!(output.status.code(), Some(i32::from(document["errors"] != json!([]))));
        document
    }

    fn read(&self, path: &str) -> String {
        std::fs::read_to_string(self.0.path().join(path)).unwrap()
    }

    fn exists(&self, path: &str) -> bool {
        self.0.path().join(path).exists()
    }
}

fn copy(from: &Path, to: &Path) {
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            std::fs::create_dir_all(&target).unwrap();
            copy(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), &target).unwrap();
        }
    }
}

fn file<'a>(document: &'a Value, path: &str) -> &'a Value {
    let files = document["files"].as_array().unwrap();
    files.iter().find(|file| file["path"] == path).unwrap()
}

#[test]
fn a_dry_run_shows_every_file_and_writes_nothing() {
    let app = App::new();
    let document = app.json(&["Tag", "--fields=name:string:unique", "--dry-run"]);
    assert_eq!(document["dryRun"], true);
    assert_eq!(document["warnings"], json!([]));
    let model = file(&document, "src/models/tag.rs");
    assert_eq!(
        [&model["action"], &model["kind"], &model["entity"]],
        ["create", "model", "Tag"]
    );
    assert!(model["content"].as_str().unwrap().contains("pub struct Tag"));
    assert_eq!(file(&document, "src/routes/api.rs")["kind"], "shared");
    assert!(!app.exists("src/models/tag.rs") && !app.exists(".api-generator"));

    let text = app
        .command(&["Tag", "--fields=name:string", "--dry-run"])
        .assert()
        .success();
    text.stdout(contains("create  src/models/tag.rs").and(contains("Dry run, nothing was written.")));
}

#[test]
fn a_schema_is_read_from_the_application_a_file_or_the_standard_input() {
    for name in ["api-schema.yaml", "api-schema.yml", "api-schema.json"] {
        let app = App::with_schema(name);
        app.command(&[]).assert().success();
        assert!(app.exists("tests/cities.rs"), "{name}");
    }
    let elsewhere = App::with_schema("blog.yaml");
    let app = App::new();
    let schema = elsewhere.0.path().join("blog.yaml").display().to_string();
    app.command(&["--schema", &schema])
        .assert()
        .success()
        .stderr(is_empty());
    assert!(app.exists("tests/cities.rs"));

    let app = App::new();
    app.command(&["--schema=-"]).write_stdin(CITY).assert().success();
    assert!(app.exists("tests/cities.rs"));
}

#[test]
fn a_run_says_what_changed_and_what_comes_next() {
    let app = App::with_schema("api-schema.yaml");
    app.command(&[]).assert().success().stdout(
        contains("create  src/models/city.rs")
            .and(contains("update  src/models/mod.rs"))
            .and(contains("Next: laravel migrate, then laravel db:seed")),
    );
    app.command(&[]).assert().success().stdout("14 files unchanged\n");

    std::fs::write(app.0.path().join("src/models/city.rs"), "// mine\n").unwrap();
    app.command(&[])
        .assert()
        .success()
        .stdout("kept    src/models/city.rs\n13 files unchanged\n")
        .stderr(contains("warning: src/models/city.rs was edited by hand and kept"));
    let document = app.json(&[]);
    assert_eq!(file(&document, "src/models/city.rs")["kept"], true);
    assert_eq!(document["warnings"][0]["code"], "modified_file_kept");

    app.command(&["City", "--force"]).assert().success();
    assert!(app.read("src/models/city.rs").contains("pub struct City"));
}

#[test]
fn the_new_content_of_a_kept_file_is_shown_before_force() {
    let app = App::with_schema("api-schema.yaml");
    app.command(&[]).assert().success();
    let edited = app.read("src/models/city.rs") + "// mine\n";
    std::fs::write(app.0.path().join("src/models/city.rs"), &edited).unwrap();
    app.command(&["City", "--fields=name:string,zip:string"])
        .assert()
        .success()
        .stderr(contains(
            "'cargo fullapi City --force --dry-run --json' shows the new content first",
        ));

    let document = app.json(&["City", "--force", "--dry-run"]);
    let model = file(&document, "src/models/city.rs");
    assert_eq!(model["action"], "update");
    assert!(model["content"].as_str().unwrap().contains("pub zip: String"));
    assert_eq!(app.read("src/models/city.rs"), edited);
}

#[test]
fn only_a_whole_schema_reports_the_entities_it_lacks() {
    let app = App::with_schema("api-schema.yaml");
    app.command(&[]).assert().success();
    let fields = "--fields=name:string,code:string";
    app.command(&["Country", fields, "--dry-run"])
        .assert()
        .success()
        .stderr(contains("missing from this schema").not());
    app.command(&["--schema=-", "--dry-run"])
        .write_stdin("entities: { Country: { fields: { name: string } } }")
        .assert()
        .success()
        .stderr(contains(
            "warning: City is recorded in .api-generator/manifest.json and missing from this schema, \
             its relations still apply to Country",
        ));
}

#[test]
fn an_entity_is_generated_again_by_name() {
    let app = App::with_schema("api-schema.yaml");
    app.command(&[]).assert().success();
    std::fs::remove_file(app.0.path().join("tests/cities.rs")).unwrap();
    app.command(&["city"]).assert().success();
    assert!(app.exists("tests/cities.rs"));

    app.command(&["City", "--fields=name:string,zip:string"])
        .assert()
        .success();
    let model = app.read("src/models/city.rs");
    assert!(
        model.contains("pub zip: String") && model.contains("pub country: BelongsTo<Country>"),
        "{model}"
    );

    let error = &app.json(&["Unknown"])["errors"][0];
    assert_eq!(error["code"], "unknown_entity");
    assert_eq!(
        error["message"],
        "no definition recorded for 'Unknown', pass --fields or --schema"
    );
}

#[test]
fn errors_are_printed_as_text_or_json() {
    let empty = App(tempfile::tempdir().unwrap());
    let error = &empty.json(&["Tag", "--fields=name:string"])["errors"][0];
    assert_eq!(error["code"], "not_a_laravel_rust_app");

    let app = App::new();
    for (args, message) in [
        (&["--fields=name:string"][..], "--fields needs an entity name"),
        (&[], "nothing to generate, write an api-schema.yaml"),
        (&["Tag", "--schema=x.yaml"], "cannot be used with"),
        (&["--nope"], "unexpected argument '--nope' found"),
        (&["--schema=missing.yaml"], "missing.yaml: "),
    ] {
        app.command(args)
            .assert()
            .code(1)
            .stdout(is_empty())
            .stderr(contains(message));
        let document = app.json(args);
        let text = document["errors"][0]["message"].as_str().unwrap();
        assert!(text.contains(message), "{args:?}: {text}");
    }
    assert_eq!(app.json(&["--nope"])["errors"][0]["code"], "invalid_request");
}

#[test]
fn an_argument_that_is_not_unicode_is_refused() {
    #[cfg(windows)]
    let name: OsString = std::os::windows::ffi::OsStringExt::from_wide(&[0xD800]);
    #[cfg(unix)]
    let name: OsString = std::os::unix::ffi::OsStringExt::from_vec(vec![0xff]);
    App::new()
        .command(&[])
        .arg(name)
        .assert()
        .code(1)
        .stderr(contains("invalid UTF-8").and(contains("panicked").not()));
}

#[test]
fn a_closed_pipe_does_not_stop_the_run() {
    for args in [&[][..], &["--json"], &["--dry-run"]] {
        let app = App::with_schema("api-schema.yaml");
        let mut command = std::process::Command::new(env!("CARGO_BIN_EXE_cargo-fullapi"));
        command.arg("--path").arg(app.0.path()).args(args);
        let mut child = command.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
        drop(child.stdout.take());
        let output = child.wait_with_output().unwrap();
        assert!(output.status.success(), "{args:?}: {output:?}");
        assert_eq!(app.exists("tests/cities.rs"), args != ["--dry-run"], "{args:?}");
    }
}

#[test]
fn help_and_version_succeed() {
    let app = App::new();
    app.command(&["--version"])
        .assert()
        .success()
        .stdout(contains(env!("CARGO_PKG_VERSION")));
    app.command(&["--help"])
        .assert()
        .success()
        .stdout(contains("Usage: cargo fullapi [OPTIONS] [NAME]"));
}
