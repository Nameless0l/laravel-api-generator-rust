use std::path::{Path, PathBuf};

use laravel_api_generator::graph::resolve;
use laravel_api_generator::render::render;
use laravel_api_generator::schema::parse_schema;
use pretty_assertions::assert_eq;

const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures");

fn migration(table: &str) -> PathBuf {
    let suffix = format!("_create_{table}_table.rs");
    let entries = std::fs::read_dir(Path::new(FIXTURES).join("expected/database/migrations")).unwrap();
    let mut paths = entries.map(|entry| entry.unwrap().path());
    let found = paths.find(|path| path.to_string_lossy().ends_with(&suffix));
    found.unwrap_or_else(|| panic!("no reference migration for {table}"))
}

fn check(schema: &str, entities: usize, pivots: usize) {
    let root = Path::new(FIXTURES);
    let yaml = std::fs::read_to_string(root.join(schema)).unwrap();
    let graph = resolve(parse_schema(&yaml, schema).unwrap().entities).unwrap();

    let output = render(&graph, &root.join("skeleton")).unwrap();

    assert_eq!(output.warnings, []);
    assert_eq!(output.files.len(), entities * 5 + pivots);
    for file in &output.files {
        let path = match &file.table {
            Some(table) => migration(&table.name),
            None => root.join("expected").join(&file.path),
        };
        let expected = std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
        assert_eq!(file.content, expected.replace("\r\n", "\n"), "{}", path.display());
    }
}

#[test]
fn the_blog_renders_the_reference_files() {
    check("blog.yaml", 8, 1);
}

#[test]
fn the_library_renders_the_reference_files() {
    check("library.yaml", 10, 3);
}
