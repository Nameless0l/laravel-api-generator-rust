use std::collections::BTreeSet;
use std::path::Path;

use chrono::{NaiveDate, NaiveDateTime};
use laravel_api_generator::generate::{GenerateRequest, generate};
use laravel_api_generator::schema::parse_schema;
use laravel_api_generator::workspace::{Action, FileChange, Plan};
use laravel_api_generator::{GeneratorError, Warning};
use pretty_assertions::assert_eq;

const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures");
const POSTS: &str = "database/migrations/2026_12_06_000001_create_posts_table.rs";
const NOTE: &str = "entities: { Note: { fields: { body: text } } }";

struct App(tempfile::TempDir);

impl App {
    fn new() -> Self {
        let app = Self(tempfile::tempdir().unwrap());
        for path in files(&Path::new(FIXTURES).join("skeleton")) {
            app.write(&path, &fixture(&format!("skeleton/{path}")));
        }
        app.write(
            "Cargo.lock",
            "[[package]]\nname = \"laravel-rust\"\nversion = \"0.2.0\"\n",
        );
        app
    }

    fn generated() -> Self {
        let app = Self::new();
        app.run(&blog());
        app
    }

    fn read(&self, path: &str) -> String {
        let text = std::fs::read_to_string(self.0.path().join(path));
        text.unwrap_or_else(|error| panic!("{path}: {error}"))
            .replace("\r\n", "\n")
    }

    fn write(&self, path: &str, content: &str) {
        let target = self.0.path().join(path);
        std::fs::create_dir_all(target.parent().unwrap()).unwrap();
        std::fs::write(target, content).unwrap();
    }

    fn append(&self, path: &str, content: &str) {
        self.write(path, &(self.read(path) + content));
    }

    fn remove(&self, path: &str) {
        std::fs::remove_file(self.0.path().join(path)).unwrap();
    }

    fn generate(&self, yaml: &str, force: bool) -> Result<Plan, GeneratorError> {
        let schema = parse_schema(yaml, "api-schema.yaml").unwrap();
        let request = GenerateRequest {
            entities: schema.entities,
            warnings: schema.warnings,
            force,
            stamp: stamp(),
        };
        generate(self.0.path(), request)
    }

    fn plan(&self, yaml: &str) -> Plan {
        self.generate(yaml, false).unwrap()
    }

    fn run(&self, yaml: &str) -> Plan {
        let plan = self.plan(yaml);
        plan.apply(self.0.path()).unwrap();
        plan
    }
}

fn stamp() -> NaiveDateTime {
    NaiveDate::from_ymd_opt(2026, 12, 6).unwrap().into()
}

fn fixture(path: &str) -> String {
    let text = std::fs::read_to_string(Path::new(FIXTURES).join(path)).unwrap();
    text.replace("\r\n", "\n")
}

fn blog() -> String {
    fixture("blog.yaml")
}

fn files(root: &Path) -> Vec<String> {
    let mut files = Vec::new();
    for entry in std::fs::read_dir(root).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        if path.is_dir() {
            files.extend(self::files(&path).into_iter().map(|file| format!("{name}/{file}")));
        } else {
            files.push(name);
        }
    }
    files
}

fn writes(plan: &Plan) -> Vec<&str> {
    plan.writes().map(|change| change.path.as_str()).collect()
}

fn change<'a>(plan: &'a Plan, path: &str) -> &'a FileChange {
    let found = plan.changes.iter().find(|change| change.path == path);
    found.unwrap_or_else(|| panic!("{path} is not in the plan"))
}

fn codes(warnings: &[Warning]) -> Vec<&str> {
    warnings.iter().map(|warning| warning.code.as_str()).collect()
}

#[test]
fn two_schemas_give_the_reference_application() {
    let app = App::new();
    let blog = app.run(&blog());
    assert_eq!(blog.warnings, []);
    let library = app.run(&fixture("library.yaml"));
    assert_eq!(codes(&library.warnings), ["skipped_inverse", "circular_relation"]);

    let written: BTreeSet<&str> = writes(&blog).into_iter().chain(writes(&library)).collect();
    let expected: BTreeSet<String> = files(&Path::new(FIXTURES).join("expected")).into_iter().collect();
    assert_eq!(written, expected.iter().map(String::as_str).collect());
    for path in expected {
        assert_eq!(app.read(&path), fixture(&format!("expected/{path}")), "{path}");
    }
}

#[test]
fn a_second_run_writes_nothing() {
    let app = App::generated();
    let manifest = app.read(".api-generator/manifest.json");
    let again = app.run(&blog());
    assert_eq!(writes(&again), [""; 0]);
    assert_eq!(again.warnings, []);
    assert_eq!(app.read(".api-generator/manifest.json"), manifest);
}

#[test]
fn a_hand_edited_file_is_kept_unless_forced() {
    let app = App::generated();
    app.append("src/models/post.rs", "\nfn mine() {}\n");

    let plan = app.run(&blog());
    assert!(change(&plan, "src/models/post.rs").kept);
    assert_eq!(writes(&plan), [""; 0]);
    assert_eq!(
        plan.warnings[0].message,
        "src/models/post.rs was edited by hand and kept, 'cargo fullapi Post --force' replaces it"
    );
    assert!(app.read("src/models/post.rs").contains("fn mine()"));

    let forced = app.generate(&blog(), true).unwrap();
    assert_eq!(writes(&forced), ["src/models/post.rs"]);
}

#[test]
fn force_only_overwrites_the_entities_of_the_run() {
    let app = App::generated();
    app.append("src/models/post.rs", "\nfn mine() {}\n");
    app.append("src/models/tag.rs", "\nfn mine() {}\n");

    let tag = "entities: { Tag: { fields: { name: string unique, color: string nullable } } }";
    let plan = app.generate(tag, true).unwrap();
    assert!(writes(&plan).contains(&"src/models/tag.rs"));
    assert!(plan.changes.iter().all(|change| change.path != "src/models/post.rs"));
    assert_eq!(codes(&plan.warnings), ["migration_changed"]);
}

#[test]
fn a_file_the_generator_did_not_write_is_refused() {
    let app = App::new();
    app.write("tests/posts.rs", "// mine\n");
    let error = app.generate(&blog(), false).unwrap_err();
    assert_eq!(
        error.to_string(),
        "tests/posts.rs exists and was not generated, pass --force to overwrite it"
    );
    assert!(app.generate(&blog(), true).is_ok());
}

#[test]
fn a_changed_entity_keeps_its_migration() {
    let app = App::generated();
    let plan = app.plan(&blog().replace("title: string\n      content", "headline: string\n      content"));

    assert_eq!(change(&plan, POSTS).action, Action::Update);
    assert!(change(&plan, POSTS).content.contains(r#"table.string("headline");"#));
    assert_eq!(codes(&plan.warnings), ["migration_changed"]);
    assert!(plan.warnings[0].message.starts_with(POSTS), "{:?}", plan.warnings);
}

#[test]
fn a_new_entity_only_touches_what_it_changes() {
    let app = App::generated();
    app.remove("tests/tags.rs");
    app.remove("database/seeders/posts.rs");

    let plan = app.run(NOTE);
    assert_eq!(
        writes(&plan),
        [
            "database/migrations/2026_12_06_000009_create_notes_table.rs",
            "database/seeders/mod.rs",
            "database/seeders/notes.rs",
            "src/http/handlers/mod.rs",
            "src/http/handlers/notes.rs",
            "src/models/mod.rs",
            "src/models/note.rs",
            "src/routes/api.rs",
            "tests/notes.rs",
        ]
    );
    assert_eq!(plan.changes.len(), 9);
    assert_eq!(plan.manifest.entities.len(), 9);
}

#[test]
fn a_new_relation_completes_the_other_side() {
    let app = App::generated();
    let review = "entities: { Review: { fields: { stars: integer }, relations: { post: belongsTo Post } } }";
    let plan = app.run(review);
    assert_eq!(change(&plan, "src/models/post.rs").action, Action::Update);
    assert!(app.read("src/models/post.rs").contains("pub reviews: HasMany<Review>"));
    assert!(!writes(&plan).contains(&POSTS));
    assert_eq!(plan.warnings, []);
}

#[test]
fn a_warning_about_another_entity_is_not_repeated() {
    let app = App::new();
    let plan = app.run("entities: { Post: { fields: { slug: { type: string, rules: 'gt:title' } } } }");
    assert_eq!(codes(&plan.warnings), ["unsupported_rule"]);
    assert_eq!(app.run(NOTE).warnings, []);
}

#[test]
fn a_hand_edited_file_is_reported_once_for_another_entity() {
    let app = App::generated();
    app.append("src/models/post.rs", "\nfn mine() {}\n");
    let review = "entities: { Review: { fields: { stars: integer }, relations: { post: belongsTo Post } } }";
    let plan = app.run(review);
    assert_eq!(codes(&plan.warnings), ["modified_file_kept"]);
    assert!(app.read("src/models/post.rs").contains("fn mine()"));
    assert_eq!(app.run(NOTE).warnings, []);
}

#[test]
fn an_existing_table_is_refused_even_with_force() {
    let app = App::new();
    let refusal = |name: &str| {
        let yaml = format!("entities: {{ {name}: {{ fields: {{ title: string }} }} }}");
        app.generate(&yaml, true).unwrap_err()
    };
    assert_eq!(
        refusal("Session").to_string(),
        "entity 'Session': database/migrations/0001_01_01_000000_create_users_table.rs already creates the table \
         'sessions', choose another name"
    );
    assert_eq!(refusal("Job").code(), "table_exists");
    assert_eq!(refusal("JobBatch").code(), "table_exists");
}

#[test]
fn a_parent_added_later_runs_before_its_child() {
    let app = App::new();
    app.run("entities: { City: { fields: { name: string } } }");
    let plan = app.run(
        "entities: { Country: { fields: { name: string } }, \
         City: { fields: { name: string }, relations: { country: belongsTo Country } } }",
    );
    assert!(writes(&plan).contains(&"database/migrations/2026_12_05_235959_create_countries_table.rs"));
    assert_eq!(codes(&plan.warnings), ["migration_changed"]);
}

#[test]
fn a_migration_that_runs_too_early_is_reported_and_can_be_renamed() {
    let app = App::new();
    app.run("entities: { City: { fields: { name: string } } }");
    app.run("entities: { Country: { fields: { name: string } } }");
    let linked = "entities: { City: { fields: { name: string }, relations: { country: belongsTo Country } } }";
    let plan = app.run(linked);
    assert_eq!(codes(&plan.warnings), ["migration_order", "migration_changed"]);
    let [cities, countries, renamed] = [
        "06_000000_create_cities",
        "06_000001_create_countries",
        "07_000000_create_cities",
    ]
    .map(|name| format!("database/migrations/2026_12_{name}_table.rs"));
    assert_eq!(
        plan.warnings[0].message,
        format!(
            "{cities} runs before {countries}, which creates the table 'countries' it references, \
             rename it with a later date"
        )
    );

    app.write(&renamed, &app.read(&cities));
    app.remove(&cities);
    let plan = app.run(linked);
    assert_eq!(plan.warnings, []);
    assert_eq!(change(&plan, &renamed).action, Action::Unchanged);
    assert!(plan.manifest.files.contains_key(&renamed) && !plan.manifest.files.contains_key(&cities));
}

#[test]
fn exports_follow_the_model_and_keep_the_developers_names() {
    let app = App::new();
    app.run("entities: { Post: { fields: { title: string, status: 'enum(draft,live)' } } }");
    let models = app.read("src/models/mod.rs");
    assert!(
        models.contains("pub use post::{Post, PostFactory, PostPolicy, PostStatus};"),
        "{models}"
    );
    app.write("src/models/mod.rs", &models.replace("{Post, ", "{Archive, Post, "));

    app.run("entities: { Post: { fields: { title: string } } }");
    let models = app.read("src/models/mod.rs");
    assert!(
        models.contains("pub use post::{Archive, Post, PostFactory, PostPolicy};"),
        "{models}"
    );
}

#[test]
fn a_shared_file_that_cannot_be_completed_gets_an_instruction() {
    let app = App::new();
    app.remove("src/http/handlers/mod.rs");
    app.write("src/routes/api.rs", "// routes live elsewhere\n");
    let plan = app.run(NOTE);
    assert_eq!(codes(&plan.warnings), ["anchor_not_found", "anchor_not_found"]);
    assert_eq!(
        plan.warnings[0].message,
        "src/http/handlers/mod.rs: the file is missing, declare `pub mod notes;` in its place"
    );
    assert!(
        plan.warnings[1].message.starts_with("src/routes/api.rs: add "),
        "{:?}",
        plan.warnings
    );
    assert_eq!(app.read("src/routes/api.rs"), "// routes live elsewhere\n");
}

#[test]
fn only_a_laravel_rust_application_is_accepted() {
    let app = App::new();
    for (cargo, accepted) in [
        ("[dependencies]\nlaravel-rust.workspace = true\n", true),
        ("[dependencies.laravel-rust]\nversion = \"0.2\"\n", true),
        (
            "[dependencies]\nlaravel = { package = \"laravel-rust\", version = \"0.2\" }\n",
            true,
        ),
        ("[dependencies]\nlaravel-rust-tools = \"1\"\n", false),
        ("[package]\nname = \"laravel-rust\"\n", false),
    ] {
        app.write("Cargo.toml", cargo);
        assert_eq!(app.generate(NOTE, false).is_ok(), accepted, "{cargo}");
    }
    app.remove("Cargo.toml");
    assert_eq!(app.generate(NOTE, false).unwrap_err().code(), "not_a_laravel_rust_app");
}

#[test]
fn another_framework_version_warns() {
    let app = App::new();
    app.write(
        "Cargo.lock",
        "[[package]]\nname = \"laravel-rust\"\nversion = \"0.3.0\"\n",
    );
    let plan = app.plan(NOTE);
    assert_eq!(codes(&plan.warnings), ["unsupported_version"]);
    assert_eq!(plan.manifest.laravel_rust.as_deref(), Some("0.3.0"));
}
