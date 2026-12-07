use std::collections::BTreeMap;

use chrono::{NaiveDateTime, TimeDelta};

use crate::manifest::Manifest;
use crate::patch::has_code;
use crate::view::Table;
use crate::workspace::Workspace;
use crate::{GeneratorError, Warning};

const DIR: &str = "database/migrations";
const STAMP: &str = "%Y_%m_%d_%H%M%S";
const SECOND: TimeDelta = TimeDelta::seconds(1);

const FRAMEWORK_TABLES: [(&str, &[&str]); 5] = [
    ("cache :: tables !", &["cache", "cache_locks"]),
    ("feature :: table !", &["features"]),
    (
        "queue :: tables !",
        &["jobs", "failed_jobs", "job_batches", "job_batch_jobs"],
    ),
    ("session :: table !", &["sessions"]),
    (
        "workflow :: tables !",
        &[
            "workflow_attributes",
            "workflow_resumes",
            "workflow_runs",
            "workflow_steps",
            "workflow_waits",
        ],
    ),
];

#[derive(Debug, Default)]
pub struct Migrations {
    files: BTreeMap<String, String>,
}

impl Migrations {
    pub fn read(workspace: &Workspace) -> Result<Self, GeneratorError> {
        let mut files = BTreeMap::new();
        for path in workspace.list(DIR)? {
            if path.ends_with(".rs")
                && let Some(content) = workspace.disk(&path)?
            {
                files.insert(path, content);
            }
        }
        Ok(Self { files })
    }

    pub fn creator_of(&self, table: &str) -> Option<&str> {
        let call = format!(". create ( {table:?}");
        let creates = |content: &str| {
            let mut macros = FRAMEWORK_TABLES.iter().filter(|(_, tables)| tables.contains(&table));
            has_code(content, &call) || macros.any(|(name, _)| has_code(content, name))
        };
        let mut files = self.files.iter();
        files
            .find(|(_, content)| creates(content))
            .map(|(path, _)| path.as_str())
    }

    pub fn place(&self, tables: &[&Table], manifest: &Manifest, stamp: NaiveDateTime) -> BTreeMap<String, String> {
        let mut paths = BTreeMap::new();
        let mut new = Vec::new();
        for table in tables {
            let recorded = manifest.migration_of(&table.name);
            let in_place = recorded.filter(|path| self.files.contains_key(*path));
            match in_place.or_else(|| self.find(&table.name)).or(recorded) {
                Some(path) => {
                    paths.insert(table.name.clone(), path.to_string());
                }
                None => new.push(table),
            }
        }

        let existing = self.files.keys().chain(paths.values());
        let mut next = existing
            .filter_map(|path| date_of(path))
            .map(|date| date + SECOND)
            .fold(stamp, NaiveDateTime::max);
        let mut dates: BTreeMap<&str, NaiveDateTime> = paths
            .iter()
            .filter_map(|(table, path)| Some((table.as_str(), date_of(path)?)))
            .collect();
        for table in &new {
            dates.insert(&table.name, next);
            next += SECOND;
        }
        for table in new.iter().rev() {
            let children = tables.iter().filter(|child| child.references.contains(&table.name));
            let first = children.filter_map(|child| dates.get(child.name.as_str())).min();
            if let Some(first) = first.copied()
                && first <= dates[table.name.as_str()]
            {
                dates.insert(&table.name, first - SECOND);
            }
        }
        let path_of = |name: &str| format!("{DIR}/{}_create_{name}_table.rs", dates[name].format(STAMP));
        let placed: Vec<String> = new.iter().map(|table| path_of(&table.name)).collect();
        paths.extend(new.iter().map(|table| table.name.clone()).zip(placed));
        paths
    }

    pub fn check_order(&self, tables: &[&Table], paths: &BTreeMap<String, String>) -> Vec<Warning> {
        let mut warnings = Vec::new();
        for table in tables {
            let path = &paths[&table.name];
            for parent in &table.references {
                let needed = paths.get(parent).map(String::as_str).or_else(|| self.find(parent));
                if let Some(needed) = needed.filter(|needed| path.as_str() < *needed) {
                    let message = format!(
                        "{path} runs before {needed}, which creates the table '{parent}' it references, rename it with a later date"
                    );
                    warnings.push(Warning::new("migration_order", message));
                }
            }
        }
        warnings
    }

    pub fn unused(&self, manifest: &Manifest, paths: &BTreeMap<String, String>) -> Vec<Warning> {
        let used = |path: &String| paths.values().any(|used| used == path);
        let recorded = manifest.files.iter().filter(|(_, file)| file.kind == "migration");
        recorded
            .filter(|(path, _)| self.files.contains_key(*path) && !used(path))
            .map(|(path, _)| {
                let message = format!(
                    "{path} creates a table that no relation needs any more, delete it if it never ran, \
                     or drop the table in a new migration"
                );
                Warning::new("unused_migration", message)
            })
            .collect()
    }

    fn find(&self, table: &str) -> Option<&str> {
        let suffix = format!("_create_{table}_table.rs");
        let is_framework = |content: &str| FRAMEWORK_TABLES.iter().any(|(name, _)| has_code(content, name));
        let mut files = self.files.iter();
        files
            .find(|(path, content)| path.ends_with(&suffix) && !is_framework(content))
            .map(|(path, _)| path.as_str())
    }
}

fn date_of(path: &str) -> Option<NaiveDateTime> {
    let name = path.rsplit('/').next()?;
    NaiveDateTime::parse_from_str(name.get(..17)?, STAMP).ok()
}

#[cfg(test)]
mod tests {
    use chrono::NaiveDate;

    use super::*;

    fn migrations(files: &[(&str, &str)]) -> Migrations {
        let file = |(name, content): &(&str, &str)| (format!("{DIR}/{name}.rs"), content.to_string());
        Migrations {
            files: files.iter().map(file).collect(),
        }
    }

    fn recorded(names: &[&str]) -> Manifest {
        let mut manifest = Manifest::default();
        for name in names {
            manifest.record(&format!("{DIR}/{name}.rs"), "Entity", "migration", "");
        }
        manifest
    }

    fn table(name: &str, references: &[&str]) -> Table {
        Table {
            name: name.to_string(),
            columns: Vec::new(),
            owners: Vec::new(),
            references: references.iter().map(|name| name.to_string()).collect(),
        }
    }

    fn places(migrations: &Migrations, tables: &[Table], manifest: &Manifest) -> Vec<String> {
        let tables: Vec<&Table> = tables.iter().collect();
        let stamp = NaiveDate::from_ymd_opt(2026, 12, 6).unwrap().into();
        let paths = migrations.place(&tables, manifest, stamp);
        let name = |path: &String| path.trim_start_matches(DIR).trim_matches('/').replace(".rs", "");
        tables.iter().map(|table| name(&paths[&table.name])).collect()
    }

    #[test]
    fn dates_new_tables_in_order_after_the_latest_migration() {
        let tables = [table("countries", &[]), table("cities", &["countries"])];
        assert_eq!(
            places(&Migrations::default(), &tables, &Manifest::default()),
            [
                "2026_12_06_000000_create_countries_table",
                "2026_12_06_000001_create_cities_table"
            ]
        );
        let later = migrations(&[
            ("0001_01_01_000000_create_users_table", ""),
            ("2027_01_31_235959_add_votes", ""),
        ]);
        assert_eq!(
            places(&later, &tables, &Manifest::default()),
            [
                "2027_02_01_000000_create_countries_table",
                "2027_02_01_000001_create_cities_table"
            ]
        );
    }

    #[test]
    fn dates_new_parents_before_an_existing_child() {
        let tables = [
            table("continents", &[]),
            table("countries", &["continents"]),
            table("cities", &["countries"]),
        ];
        let cities = "2026_12_01_000000_create_cities_table";
        assert_eq!(
            places(&migrations(&[(cities, "")]), &tables, &recorded(&[cities])),
            [
                "2026_11_30_235958_create_continents_table",
                "2026_11_30_235959_create_countries_table",
                cities
            ]
        );
    }

    #[test]
    fn keeps_the_migration_it_wrote_even_renamed_or_deleted() {
        let written = "2026_12_01_000000_create_posts_table";
        let renamed = "2026_12_02_000000_create_posts_table";
        for (on_disk, expected) in [
            (&[(written, "")][..], written),
            (&[(renamed, "")], renamed),
            (&[(renamed, ""), (written, "")], written),
            (&[], written),
        ] {
            let found = places(&migrations(on_disk), &[table("posts", &[])], &recorded(&[written]));
            assert_eq!(found, [expected], "{on_disk:?}");
        }
    }

    #[test]
    fn finds_the_migration_that_creates_a_table() {
        let migrations = migrations(&[
            (
                "0001_01_01_000000_create_users_table",
                r#"tx.schema().create("sessions", |table| {})"#,
            ),
            ("0001_01_01_000001_create_jobs_table", "laravel::queue::tables!();"),
            ("0001_01_01_000002_create_cache_table", "// laravel::cache::tables!();"),
            (
                "2026_12_01_000000_blog",
                "tx.schema()\r\n    .create(\r\n        \"posts\",\r\n        |table| {})",
            ),
        ]);
        let creator = |table: &str| migrations.creator_of(table).map(|path| &path[DIR.len() + 1..]);
        assert_eq!(creator("sessions"), Some("0001_01_01_000000_create_users_table.rs"));
        assert_eq!(creator("failed_jobs"), Some("0001_01_01_000001_create_jobs_table.rs"));
        assert_eq!(creator("posts"), Some("2026_12_01_000000_blog.rs"));
        assert_eq!(creator("session"), None);
        assert_eq!(creator("cache"), None);
        assert_eq!(
            places(&migrations, &[table("jobs", &[])], &Manifest::default()),
            ["2026_12_06_000000_create_jobs_table"]
        );
    }

    #[test]
    fn reports_a_table_created_before_the_one_it_references() {
        let users = "2027_01_01_000000_create_users_table";
        let posts = table("posts", &["users"]);
        let paths = BTreeMap::from([(
            "posts".to_string(),
            format!("{DIR}/2026_12_06_000000_create_posts_table.rs"),
        )]);
        let warnings = migrations(&[(users, "")]).check_order(&[&posts], &paths);
        assert_eq!(warnings.len(), 1);
        assert!(
            warnings[0].message.contains(&format!("runs before {DIR}/{users}.rs")),
            "{warnings:?}"
        );
        assert!(Migrations::default().check_order(&[&posts], &paths).is_empty());
    }
}
