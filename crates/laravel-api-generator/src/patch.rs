use std::ops::Range;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Patch {
    Applied(String),
    Present,
    Missing(String),
}

pub fn register_model(
    content: &str,
    module: &str,
    exports: &[String],
    stale: &[String],
    format: impl Fn(&str) -> String,
) -> Patch {
    let prefix = format!("pub use {module}::");
    let statement = |names: &[String]| match names {
        [single] => format!("{prefix}{single};"),
        _ => format!("{prefix}{{{}}};", names.join(", ")),
    };
    let mut lines = split(content);
    if !declares(&lines, module) {
        insert_item(&mut lines, &format!("mod {module};"), &["mod "], "use ");
    }

    let starts = (0..lines.len()).filter(|&index| lines[index].starts_with(&prefix));
    let ranges = starts.map(|start| start..after_statement(&lines, start));
    let statements: Vec<(Range<usize>, Vec<String>)> = ranges
        .map(|range| (range.clone(), exported(&lines[range].join(" ")[prefix.len()..])))
        .collect();
    let known: Vec<&String> = statements.iter().flat_map(|(_, names)| names).collect();
    let missing: Vec<String> = exports
        .iter()
        .filter(|name| !known.iter().any(|known| known == name || *known == "*"))
        .cloned()
        .collect();
    if missing.is_empty() && !known.iter().any(|name| stale.contains(name)) {
        return finish(content, lines);
    }
    if !known.iter().all(|name| is_plain(name)) {
        return Patch::Missing(format!("make `{prefix}..` export {}", exports.join(", ")));
    }
    if statements.is_empty() {
        insert_item(&mut lines, &format(&statement(&missing)), &["pub use "], "mod ");
    }
    for (index, (range, names)) in statements.into_iter().enumerate().rev() {
        let mut next: Vec<String> = names.iter().filter(|name| !stale.contains(name)).cloned().collect();
        if index == 0 {
            next.extend(missing.iter().cloned());
            next.sort();
        }
        if next.is_empty() {
            lines.drain(range);
        } else if next != names {
            lines.splice(range, split(&format(&statement(&next))));
        }
    }
    finish(content, lines)
}

pub fn register_handler(content: &str, module: &str) -> Patch {
    let mut lines = split(content);
    if !declares(&lines, module) {
        insert_item(&mut lines, &format!("pub mod {module};"), &["pub mod "], "use ");
    }
    finish(content, lines)
}

pub fn register_resource(content: &str, module: &str, statement: &str) -> Patch {
    const MACRO: &str = "use laravel::routing::resource;";
    let handlers = format!("use crate::http::handlers::{module};");
    let mut lines = split(content);
    if lines.iter().any(|line| registers(line, module)) {
        return Patch::Present;
    }
    let Some(body) = function_body(&mut lines, "pub fn routes(route:") else {
        return Patch::Missing(format!(
            "add `{MACRO}`, `{handlers}` and, in a function with the argument `route: &mut Router`, `{statement}`"
        ));
    };
    let call = format!("    {statement}");
    if !insert_sorted(&mut lines, &call, body.clone(), "    resource!(") {
        let at = above_fallback(&lines, &body).unwrap_or(body.end);
        lines.insert(at, call);
    }
    if !imports(&lines, &["laravel", "routing", "resource"]) {
        insert_item(&mut lines, MACRO, &["use laravel::", "use "], "use ");
    }
    if !imports(&lines, &["crate", "http", "handlers", module]) {
        insert_item(&mut lines, &handlers, &["use crate::"], "use ");
    }
    finish(content, lines)
}

pub fn register_seeder(content: &str, module: &str) -> Patch {
    let declaration = format!("mod {module};");
    let export = format!("pub use {module}::{module};");
    let call = format!("{module}().await?;");
    let mut lines = split(content);
    let anchor = function_body(&mut lines, "pub async fn database(").and_then(|body| {
        let last = lines[body.clone()].iter().rposition(|line| line.trim() == "Ok(())")?;
        Some((body.start, body.start + last))
    });
    let Some((start, end)) = anchor else {
        return Patch::Missing(format!(
            "add `{declaration}`, `{export}` and, in the default seeder, `{call}`"
        ));
    };
    let called = format!("{module}()");
    if !lines[start..end]
        .iter()
        .any(|line| uncommented(line).starts_with(&called))
    {
        let blank = end > start && lines[end - 1].trim().is_empty();
        lines.insert(end - usize::from(blank), format!("    {call}"));
    }
    if !declares(&lines, module) {
        insert_item(&mut lines, &declaration, &["mod "], "use ");
    }
    if !imports(&lines, &[module]) {
        insert_item(&mut lines, &export, &["pub use "], "mod ");
    }
    finish(content, lines)
}

fn split(content: &str) -> Vec<String> {
    content.lines().map(String::from).collect()
}

fn finish(content: &str, lines: Vec<String>) -> Patch {
    if lines == split(content) {
        Patch::Present
    } else {
        Patch::Applied(lines.join("\n") + "\n")
    }
}

fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .filter(|word| !word.is_empty())
}

fn code(line: &str) -> &str {
    line.split("//").next().unwrap_or_default().trim()
}

fn uncommented(line: &str) -> &str {
    line.trim_start_matches(['/', ' '])
}

fn declares(lines: &[String], module: &str) -> bool {
    let declaration = format!("mod {module};");
    let visibility = |line: &String| code(line).strip_suffix(&declaration).map(str::to_string);
    lines
        .iter()
        .filter_map(visibility)
        .any(|before| before.is_empty() || before.starts_with("pub"))
}

fn registers(line: &str, module: &str) -> bool {
    let Some((_, call)) = line.split_once("resource!(") else {
        return false;
    };
    let path = call.split([')', '{']).next().unwrap_or_default();
    path.trim_end_matches("::").rsplit("handlers::").next() == Some(module)
}

fn imports(lines: &[String], path: &[&str]) -> bool {
    let code: Vec<&str> = lines.iter().map(|line| code(line)).collect();
    code.join(" ")
        .split(';')
        .filter_map(|statement| statement.rsplit_once("use "))
        .any(|(_, names)| path.iter().all(|word| words(names).any(|found| found == *word)))
}

fn exported(list: &str) -> Vec<String> {
    let list = list.split(';').next().unwrap_or_default().trim();
    let inner = list.strip_prefix('{').and_then(|list| list.strip_suffix('}'));
    let names = inner.unwrap_or(list).split(',').map(str::trim);
    names.filter(|name| !name.is_empty()).map(String::from).collect()
}

fn is_plain(name: &str) -> bool {
    name.chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | ' '))
}

fn function_body(lines: &mut Vec<String>, signature: &str) -> Option<Range<usize>> {
    let start = lines.iter().position(|line| line.starts_with(signature))?;
    if let Some(open) = lines[start].strip_suffix('}').filter(|open| open.ends_with('{')) {
        let open = open.to_string();
        lines.splice(start..=start, [open, "}".to_string()]);
    }
    let length = lines[start..].iter().position(|line| line == "}")?;
    code(&lines[start]).ends_with('{').then_some(start + 1..start + length)
}

fn above_fallback(lines: &[String], body: &Range<usize>) -> Option<usize> {
    let fallback = body
        .clone()
        .find(|&index| lines[index].starts_with("    route.fallback("))?;
    let above = |from: usize, belongs: fn(&str) -> bool| {
        let other = (body.start..from)
            .rev()
            .find(|&index| !belongs(lines[index].trim_start()));
        other.map_or(body.start, |index| index + 1)
    };
    let comments = above(fallback, |line| line.starts_with("//"));
    Some(above(comments, str::is_empty))
}

fn after_statement(lines: &[String], start: usize) -> usize {
    let mut depth = 0;
    for (index, line) in lines.iter().enumerate().skip(start) {
        for ch in code(line).chars() {
            match ch {
                '(' | '[' | '{' => depth += 1,
                ')' | ']' | '}' => depth -= 1,
                ';' if depth == 0 => return index + 1,
                _ => {}
            }
        }
    }
    lines.len()
}

fn insert_sorted(lines: &mut Vec<String>, item: &str, range: Range<usize>, group: &str) -> bool {
    let members: Vec<usize> = range.clone().filter(|&index| lines[index].starts_with(group)).collect();
    let Some(&last) = members.last() else {
        return false;
    };
    let attached = |line: &String| {
        let line = line.trim_start();
        line.starts_with("#[") || (line.starts_with("//") && !line.starts_with("//!"))
    };
    let greater = members.iter().find(|&&index| words(&lines[index]).gt(words(item)));
    let at = match greater {
        Some(&index) => lines[..index]
            .iter()
            .rposition(|line| !attached(line))
            .map_or(0, |above| above + 1),
        None => after_statement(&lines[..range.end], last),
    };
    lines.splice(at..at, split(item));
    true
}

fn insert_item(lines: &mut Vec<String>, item: &str, groups: &[&str], anchor: &str) {
    let all = 0..lines.len();
    if groups
        .iter()
        .any(|group| insert_sorted(lines, item, all.clone(), group))
    {
        return;
    }
    let last = lines.iter().rposition(|line| line.starts_with(anchor));
    let at = last.map_or(lines.len(), |index| after_statement(lines, index));
    let mut block = split(item);
    if at > 0 && !lines[at - 1].is_empty() {
        block.insert(0, String::new());
    }
    if lines.get(at).is_some_and(|next| !next.is_empty()) {
        block.push(String::new());
    }
    lines.splice(at..at, block);
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures");

    fn read(path: &str) -> String {
        let text = std::fs::read_to_string(format!("{ROOT}/{path}")).unwrap();
        text.replace("\r\n", "\n")
    }

    fn strings(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| name.to_string()).collect()
    }

    fn applied(patch: Patch) -> String {
        match patch {
            Patch::Applied(content) => content,
            other => panic!("{other:?}"),
        }
    }

    fn model(content: &str, module: &str, exports: &[&str], stale: &[&str]) -> Patch {
        register_model(content, module, &strings(exports), &strings(stale), str::to_string)
    }

    #[test]
    fn completes_the_shared_files_of_the_skeleton() {
        let models = model(
            &read("skeleton/src/models/mod.rs"),
            "post",
            &["Post", "PostFactory"],
            &[],
        );
        assert_eq!(
            applied(models),
            "mod post;\nmod user;\n\npub use post::{Post, PostFactory};\npub use user::{User, UserFactory};\n"
        );
        let handlers = register_handler(&read("skeleton/src/http/handlers/mod.rs"), "posts");
        assert_eq!(applied(handlers), "pub mod posts;\npub mod welcome;\n");

        let mut routes = read("skeleton/src/routes/api.rs");
        let mut seeders = read("skeleton/database/seeders/mod.rs");
        for module in ["tags", "posts"] {
            routes = applied(register_resource(&routes, module, &format!("resource!({module});")));
            seeders = applied(register_seeder(&seeders, module));
        }
        pretty_assertions::assert_eq!(
            routes,
            r#"use laravel::prelude::*;
use laravel::routing::resource;
use serde_json::json;

use crate::http::handlers::posts;
use crate::http::handlers::tags;

pub fn routes(route: &mut Router) {
    route.get("/version", async || Json(json!({ "laravel": laravel::VERSION })));
    resource!(posts);
    resource!(tags);

    route.fallback(async || laravel::abort(404));
}
"#
        );
        pretty_assertions::assert_eq!(
            seeders,
            r#"use laravel::db::seeder;
use laravel::model::create;

use crate::models::User;

mod posts;
mod tags;

pub use posts::posts;
pub use tags::tags;

#[seeder(default, without_events)]
pub async fn database() -> laravel::Result<()> {
    // User::factory().count(10).create().await?;

    create!(User::factory() {
        name: "Test User",
        email: "test@example.com",
    })
    .await?;
    tags().await?;
    posts().await?;

    Ok(())
}
"#
        );
    }

    #[test]
    fn a_second_registration_changes_nothing() {
        let models = model(&read("skeleton/src/models/mod.rs"), "post", &["Post"], &[]);
        assert_eq!(model(&applied(models), "post", &["Post"], &[]), Patch::Present);
        let handlers = register_handler(&read("skeleton/src/http/handlers/mod.rs"), "posts");
        assert_eq!(register_handler(&applied(handlers), "posts"), Patch::Present);
        let routes = register_resource(&read("skeleton/src/routes/api.rs"), "posts", "resource!(posts);");
        assert_eq!(
            register_resource(&applied(routes), "posts", "resource!(posts);"),
            Patch::Present
        );
        let seeders = register_seeder(&read("skeleton/database/seeders/mod.rs"), "posts");
        assert_eq!(register_seeder(&applied(seeders), "posts"), Patch::Present);
    }

    #[test]
    fn exports_follow_the_entity_and_keep_the_names_of_the_developer() {
        let models = "mod post;\n\npub use post::{\n    Draft, Post,\n    PostStatus,\n};\npub use user::User;\n";
        assert_eq!(
            applied(model(models, "post", &["Post", "PostKind"], &["PostStatus"])),
            "mod post;\n\npub use post::{Draft, Post, PostKind};\npub use user::User;\n"
        );
        let split = "pub mod post; // blog\n\npub use post::Post;\npub use post::PostStatus;\n";
        assert_eq!(model(split, "post", &["Post", "PostStatus"], &[]), Patch::Present);
        assert_eq!(
            applied(model(split, "post", &["Post"], &["PostStatus"])),
            "pub mod post; // blog\n\npub use post::Post;\n"
        );
        assert_eq!(
            model("mod post;\npub use post::*;\n", "post", &["Post"], &[]),
            Patch::Present
        );
        assert_eq!(
            model(
                "mod post;\npub use post::{inner::Draft, Post};\n",
                "post",
                &["Post", "PostKind"],
                &[]
            ),
            Patch::Missing("make `pub use post::..` export Post, PostKind".into())
        );
    }

    #[test]
    fn empty_files_receive_the_modules() {
        assert_eq!(
            applied(model("", "post", &["Post"], &[])),
            "mod post;\n\npub use post::Post;\n"
        );
        assert_eq!(applied(register_handler("", "posts")), "pub mod posts;\n");
    }

    #[test]
    fn insertions_respect_attributes_and_long_statements() {
        let handlers = "pub mod posts;\n// Search\n#[cfg(feature = \"search\")]\npub mod tags;\n";
        assert_eq!(
            applied(register_handler(handlers, "question_tags")),
            "pub mod posts;\npub mod question_tags;\n// Search\n#[cfg(feature = \"search\")]\npub mod tags;\n"
        );
        let routes = r#"use laravel::prelude::*;
use laravel::routing::{Action, resource};

use crate::http::handlers::{photos, videos};

pub fn routes(route: &mut Router) {
    resource!(photos)
        .middleware_for([Action::Store], || {
            Verified::new();
        })
        .shallow();
    route.get("/", videos::home);
}
"#;
        pretty_assertions::assert_eq!(
            applied(register_resource(routes, "videos", "resource!(videos);")),
            routes.replace("        .shallow();\n", "        .shallow();\n    resource!(videos);\n")
        );
    }

    #[test]
    fn the_first_resource_stays_above_the_fallback() {
        let head = "use laravel::routing::resource;\n\nuse crate::http::handlers::posts;\n\n";
        let file = |body: &str| format!("{head}pub fn routes(route: &mut Router) {{\n{body}}}\n");
        let register = |body: &str| applied(register_resource(&file(body), "posts", "resource!(posts);"));
        let get = "    route.get(\"/\", home);\n";
        let call = "    resource!(posts);\n";
        let fallback = "    route.fallback(missing);\n";
        let explained = format!("\n    // Anything else\n    // is a 404.\n{fallback}");

        assert_eq!(
            register(&format!("{get}{explained}")),
            file(&format!("{get}{call}{explained}"))
        );
        assert_eq!(register(fallback), file(&format!("{call}{fallback}")));
        assert_eq!(register(get), file(&format!("{get}{call}")));
    }

    #[test]
    fn the_first_route_of_an_empty_function() {
        let routes = "use laravel::prelude::*;\n\npub fn routes(route: &mut Router) {}\n\nfn other() {\n}\n";
        let routes = applied(register_resource(routes, "posts", "resource!(posts);"));
        assert!(routes.contains("pub fn routes(route: &mut Router) {\n    resource!(posts);\n}\n\nfn other() {\n}\n"));
    }

    #[test]
    fn registrations_the_developer_changed_stay_as_they_are() {
        for call in [
            "resource!(posts).except([Action::Destroy]);",
            "resource!(posts::{index, show});",
            "resource!(handlers::posts);",
            "// resource!(posts);",
        ] {
            let routes = format!("pub fn routes(route: &mut Router) {{\n    {call}\n}}\n");
            assert_eq!(
                register_resource(&routes, "posts", "resource!(posts);"),
                Patch::Present,
                "{call}"
            );
        }
        let nested = "pub fn routes(route: &mut Router) {\n    resource!(users::posts);\n}\n";
        assert_ne!(register_resource(nested, "posts", "resource!(posts);"), Patch::Present);

        let seeders = applied(register_seeder(&read("skeleton/database/seeders/mod.rs"), "posts"));
        let disabled = seeders.replace("    posts().await?;", "    // posts().await?;");
        assert_eq!(register_seeder(&disabled, "posts"), Patch::Present);
    }

    #[test]
    fn a_missing_anchor_names_the_lines_to_add() {
        assert_eq!(
            register_resource("use laravel::prelude::*;\n", "posts", "resource!(posts);"),
            Patch::Missing(
                "add `use laravel::routing::resource;`, `use crate::http::handlers::posts;` and, in a function with the \
                 argument `route: &mut Router`, `resource!(posts);`"
                    .into()
            )
        );
        assert_eq!(
            register_seeder(
                "pub async fn database() -> laravel::Result<()> {\n    users().await\n}\n",
                "posts"
            ),
            Patch::Missing(
                "add `mod posts;`, `pub use posts::posts;` and, in the default seeder, `posts().await?;`".into()
            )
        );
    }
}
