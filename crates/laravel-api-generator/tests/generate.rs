use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use chrono::{NaiveDate, NaiveDateTime};
use laravel_api_generator::generate::{GenerateRequest, detect, generate};
use laravel_api_generator::schema::parse_schema;
use laravel_api_generator::workspace::{Action, FileChange, Plan};
use laravel_api_generator::{GeneratorError, Warning};
use pretty_assertions::assert_eq;

const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures");
const POSTS: &str = "database/migrations/2026_12_06_000001_create_posts_table.rs";
const NOTE: &str = "entities: { Note: { fields: { body: text } } }";
const SMALL: &str = "entities: { Post: { fields: { title: string } }, Tag: { fields: { name: string } } }";
const LARGE: &str = "entities: { Post: { fields: { title: string, body: text } }, \
                     Tag: { fields: { name: string, color: string } } }";
const ADVICE: &str = ". 'cargo fullapi Post --force' replaces the files of Post and loses your edits, \
                      policies included. 'cargo fullapi Post --force --dry-run --json' shows the new content first";

fn request(yaml: &str, force: bool, dry_run: bool) -> GenerateRequest {
    let schema = parse_schema(yaml, "api-schema.yaml").unwrap();
    GenerateRequest {
        entities: schema.entities,
        warnings: schema.warnings,
        whole_schema: true,
        force,
        dry_run,
        stamp: stamp(),
    }
}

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

    fn contents(&self) -> BTreeMap<String, String> {
        let paths = files(self.0.path()).into_iter();
        paths.map(|path| (path.clone(), self.read(&path))).collect()
    }

    fn remove(&self, path: &str) {
        std::fs::remove_file(self.0.path().join(path)).unwrap();
    }

    fn generate(&self, yaml: &str, force: bool) -> Result<Plan, GeneratorError> {
        generate(self.0.path(), request(yaml, force, false))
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
        format!("src/models/post.rs was edited by hand and kept{ADVICE}")
    );
    assert!(app.read("src/models/post.rs").contains("fn mine()"));

    let forced = app.generate(&blog(), true).unwrap();
    assert_eq!(writes(&forced), ["src/models/post.rs"]);
}

#[test]
fn a_kept_file_says_what_it_misses_and_what_force_costs() {
    let app = App::new();
    app.run(SMALL);
    app.append("src/models/post.rs", "\nfn mine() {}\n");
    app.append("tests/posts.rs", "\nfn mine() {}\n");

    let kept = |plan: Plan| -> Vec<String> {
        let warnings = plan.warnings.into_iter();
        warnings
            .filter(|warning| warning.code == "modified_file_kept")
            .map(|warning| warning.message)
            .collect()
    };
    let missed = "was edited by hand and kept, so it misses the new version";
    let tried = generate(app.0.path(), request(LARGE, false, true)).unwrap();
    let advice = ADVICE.replacen(". ", ". Run the command without --dry-run first, then ", 1);
    assert_eq!(kept(tried)[0], format!("src/models/post.rs {missed}{advice}"));
    assert_eq!(
        kept(app.run(LARGE)),
        [
            format!("src/models/post.rs {missed}{ADVICE}"),
            format!("tests/posts.rs {missed}")
        ]
    );
    assert_eq!(
        kept(app.run(LARGE)),
        [
            format!("src/models/post.rs was edited by hand and kept{ADVICE}"),
            "tests/posts.rs was edited by hand and kept".to_string()
        ]
    );
}

#[test]
fn line_endings_stay_as_the_developer_has_them() {
    const SHARED: [&str; 4] = [
        "database/seeders/mod.rs",
        "src/http/handlers/mod.rs",
        "src/models/mod.rs",
        "src/routes/api.rs",
    ];
    let app = App::new();
    let raw = |path: &str| std::fs::read_to_string(app.0.path().join(path)).unwrap();
    for path in SHARED {
        app.write(path, &app.read(path).replace('\n', "\r\n"));
    }
    let plan = app.run(&blog());
    for path in SHARED {
        assert!(writes(&plan).contains(&path), "{path}");
        assert_eq!(raw(path), app.read(path).replace('\n', "\r\n"), "{path}");
    }

    for path in ["src/models/post.rs", POSTS] {
        app.write(path, &app.read(path).replace('\n', "\r\n"));
    }
    let again = app.run(&blog());
    assert_eq!(writes(&again), [""; 0]);
    assert_eq!(again.warnings, []);
    let changed = app.run(&blog().replace("title: string\n      content", "headline: string\n      content"));
    assert!(writes(&changed).contains(&"src/models/post.rs"));
    assert_eq!(codes(&changed.warnings), ["migration_changed"]);
}

#[test]
fn an_entity_that_left_the_schema_is_reported() {
    let app = App::new();
    let schema = |parent: &str| {
        format!(
            "entities: {{ {parent}: {{ fields: {{ name: string }}, relations: {{ posts: hasMany Post }} }}, \
             Post: {{ fields: {{ title: string }}, relations: {{ author: belongsTo User }} }} }}"
        )
    };
    assert_eq!(app.run(&schema("Category")).warnings, []);
    let plan = app.plan(&schema("Topic"));
    assert_eq!(codes(&plan.warnings), ["entity_not_in_schema", "migration_changed"]);
    assert_eq!(
        plan.warnings[0].message,
        "Category is recorded in .api-generator/manifest.json and missing from this schema, \
         its relations still apply to Post"
    );
    assert_eq!(app.plan(NOTE).warnings, []);
}

#[test]
fn an_error_about_an_entity_that_left_the_schema_says_so() {
    let app = App::new();
    app.run(
        "entities: { Post: { fields: { title: string }, relations: { comments: morphMany Comment } }, \
         Comment: { fields: { body: text }, relations: { commentable: morphTo } } }",
    );
    let error = app.generate("entities: { Post: { fields: { title: string } } }", false);
    let error = error.unwrap_err();
    assert_eq!(error.code(), "invalid_relation");
    assert_eq!(
        error.to_string(),
        "relation 'Comment.commentable': no entity points to it, add a morphOne or a morphMany toward 'Comment'. \
         Comment is recorded in .api-generator/manifest.json and missing from this schema, its relations still apply"
    );

    let wrong = "entities: { Post: { fields: { title: string }, relations: { comments: morphMany Nothing } } }";
    let error = app.generate(wrong, false).unwrap_err();
    assert!(!error.to_string().contains("manifest.json"), "{error}");

    let app = App::new();
    app.run("entities: { Tag: { fields: { name: string } } }");
    let twice = "entities: { Post: { fields: { tag_ids: string }, relations: { tags: belongsToMany Tag } } }";
    let error = app.generate(twice, false).unwrap_err();
    assert_eq!(error.code(), "duplicate_name");
    assert!(!error.to_string().contains("manifest.json"), "{error}");
}

#[test]
fn a_many_to_many_relation_that_left_the_schema_is_reported() {
    let app = App::new();
    app.run(
        "entities: { Post: { fields: { title: string }, relations: { tags: belongsToMany Tag } }, \
         Tag: { fields: { name: string } } }",
    );
    let pivot = "database/migrations/2026_12_06_000002_create_post_tag_table.rs";
    let without = "entities: { Post: { fields: { title: string } }, Tag: { fields: { name: string } } }";
    for _ in 0..2 {
        let plan = app.run(without);
        assert_eq!(codes(&plan.warnings), ["unused_migration"]);
        assert_eq!(
            plan.warnings[0].message,
            format!(
                "{pivot} creates a table that no relation needs any more, delete it if it never ran, \
                 or drop the table in a new migration"
            )
        );
    }
    app.remove(pivot);
    assert_eq!(app.run(without).warnings, []);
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
    assert_eq!(codes(&plan.warnings), ["entity_not_in_schema", "migration_changed"]);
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
         'sessions', choose another name, or restore .api-generator/manifest.json if cargo fullapi wrote this file"
    );
    assert_eq!(refusal("Job").code(), "table_exists");
    assert_eq!(refusal("JobBatch").code(), "table_exists");
}

#[test]
fn a_migration_written_by_hand_is_refused_even_with_force() {
    let app = App::new();
    let path = "database/migrations/2026_01_01_000000_create_posts_table.rs";
    app.write(path, "// tx.schema().create(\"posts\"\n");
    assert_eq!(app.generate(SMALL, false).unwrap_err().code(), "untracked_file");
    assert!(app.generate(SMALL, true).is_ok());

    app.write(
        path,
        "tx.schema()\n    .create(\n        \"posts\",\n        |table| {},\n    )\n",
    );
    for force in [false, true] {
        assert_eq!(
            app.generate(SMALL, force).unwrap_err().to_string(),
            format!(
                "entity 'Post': {path} already creates the table 'posts', choose another name, or restore .api-generator/manifest.json if cargo fullapi wrote this file"
            )
        );
    }
}

#[test]
fn a_migration_of_the_generator_is_replaced_with_force() {
    let app = App::new();
    app.run(SMALL);
    let path = "database/migrations/2026_12_06_000000_create_posts_table.rs";
    app.append(path, "// mine\n");
    assert!(change(&app.plan(LARGE), path).kept);
    let plan = app.generate(LARGE, true).unwrap();
    assert!(writes(&plan).contains(&path));

    app.run(SMALL);
    app.remove(".api-generator/manifest.json");
    app.write(path, &app.read(path).replace("// mine\n", ""));
    let plan = app.run(SMALL);
    assert_eq!(writes(&plan), [""; 0]);
    assert!(plan.manifest.files.contains_key(path));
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
fn a_shared_file_that_cannot_be_read_is_reported_once() {
    let app = App::new();
    app.append("src/models/mod.rs", "}\n");
    let before = app.read("src/models/mod.rs");
    let plan = app.run(SMALL);
    assert_eq!(codes(&plan.warnings), ["anchor_not_found"]);
    assert_eq!(
        plan.warnings[0].message,
        "src/models/mod.rs: its brackets do not match, correct the file and run the command again"
    );
    assert_eq!(app.read("src/models/mod.rs"), before);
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

#[test]
fn the_lock_file_of_the_workspace_is_read() {
    let app = App::new();
    let blog = app.0.path().join("apps/blog");
    for path in files(&Path::new(FIXTURES).join("skeleton")) {
        app.write(&format!("apps/blog/{path}"), &fixture(&format!("skeleton/{path}")));
    }
    assert_eq!(detect(&blog).unwrap().as_deref(), Some("0.2.0"));
    app.write(
        "apps/blog/Cargo.lock",
        "[[package]]\nname = \"laravel-rust\"\nversion = \"0.3.1\"\n",
    );
    assert_eq!(detect(&blog).unwrap().as_deref(), Some("0.3.1"));
}

#[test]
fn a_run_that_cannot_write_changes_nothing() {
    let app = App::new();
    app.write("tests", "a file in place of the folder\n");
    let before = app.contents();
    let run = app.generate(SMALL, false).and_then(|plan| plan.apply(app.0.path()));
    let error = run.unwrap_err();
    assert!(error.to_string().starts_with("tests/posts.rs: "), "{error}");
    assert_eq!(app.contents(), before);

    app.remove("tests");
    assert_eq!(app.run(LARGE).warnings, []);
}

#[test]
fn a_run_stopped_half_way_does_not_blame_the_developer() {
    let app = App::new();
    app.run(SMALL);
    let mut plan = app.plan(LARGE);
    let mut obstacle = change(&plan, "src/models/tag.rs").clone();
    obstacle.path += "/obstacle";
    plan.changes.push(obstacle);
    app.remove("src/models/tag.rs");
    let error = plan.apply(app.0.path()).unwrap_err();
    assert!(
        error
            .to_string()
            .ends_with(" files were written, run the command again"),
        "{error}"
    );
    assert!(app.read("src/models/post.rs").contains("pub body: String"));

    let plan = app.run(SMALL);
    assert_eq!(codes(&plan.warnings), ["migration_changed", "migration_changed"]);
    assert!(!app.read("src/models/post.rs").contains("pub body: String"));
    assert_eq!(writes(&app.run(SMALL)), [""; 0]);
}
