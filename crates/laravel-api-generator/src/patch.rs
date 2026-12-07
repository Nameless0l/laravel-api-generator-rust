use std::ops::Range;

const UNREADABLE: &str = "its brackets do not match, correct the file and run the command again";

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
    let source = Source::read(content);
    if source.disables(module) {
        return Patch::Present;
    }
    if !source.is_balanced() {
        return Patch::Missing(UNREADABLE.to_string());
    }
    let (scope, visible) = source.imports_around(module);
    let missing: Vec<&str> = exports
        .iter()
        .map(String::as_str)
        .filter(|name| !visible.iter().any(|import| import.gives(module, name)))
        .collect();
    let statement = match missing[..] {
        [single] => format!("pub use {module}::{single};"),
        _ => format!("pub use {module}::{{{}}};", missing.join(", ")),
    };
    let mut text = match visible.iter().rfind(|import| import.module() == Some(module)) {
        _ if missing.is_empty() => content.to_string(),
        Some(export) => source.join(export, &missing.join(", "), &format),
        None if imports(&source.comments)
            .iter()
            .any(|import| import.module() == Some(module)) =>
        {
            return Patch::Present;
        }
        None if missing.len() < exports.len() || !scope.is_empty() => {
            return Patch::Missing(format!("add `{statement}` next to the module `{module}`"));
        }
        None => {
            let text = source.declare(module, &format!("mod {module};"), "mod");
            Source::read(&text).insert_item(format(&statement).trim_end(), &["pub use"], "mod")
        }
    };
    for name in stale {
        while let Some(next) = Source::read(&text).without_export(module, name, &format) {
            text = next;
        }
    }
    finish(content, text)
}

pub fn register_handler(content: &str, module: &str) -> Patch {
    let source = Source::read(content);
    if source.disables(module) {
        return Patch::Present;
    }
    if !source.is_balanced() {
        return Patch::Missing(UNREADABLE.to_string());
    }
    finish(
        content,
        source.declare(module, &format!("pub mod {module};"), "pub mod"),
    )
}

pub fn register_resource(content: &str, module: &str, statement: &str) -> Patch {
    const MACRO: &str = "use laravel::routing::resource;";
    let handlers = format!("use crate::http::handlers::{module};");
    let source = Source::read(content);
    if registers(&source.code, module) || registers(&source.comments, module) {
        return Patch::Present;
    }
    if !source.is_balanced() {
        return Patch::Missing(UNREADABLE.to_string());
    }
    let Some(body) = source.body("fn routes ( route :") else {
        return Patch::Missing(format!(
            "add `{MACRO}`, `{handlers}` and, in a function with the argument `route: &mut Router`, `{statement}`"
        ));
    };
    let items = source.items(body.clone());
    let fallback = items.iter().position(|item| source.starts(item, "route . fallback ("));
    let at = source
        .sorted(&items, statement, "resource ! (")
        .or_else(|| fallback.map(|index| source.before(&items, index)))
        .unwrap_or_else(|| source.line_start(source.code[body.end].start));
    let mut text = source.insert_in(&body, at, statement);
    for (parent, name, import, groups) in [
        ("routing", "resource", MACRO, &["use laravel ::", "use"][..]),
        ("handlers", module, &handlers, &["use crate ::"]),
    ] {
        let source = Source::read(&text);
        if !imports(&source.code).iter().any(|import| import.gives(parent, name)) {
            text = source.insert_item(import, groups, "use");
        }
    }
    finish(content, text)
}

pub fn register_seeder(content: &str, module: &str) -> Patch {
    let declaration = format!("mod {module};");
    let export = format!("pub use {module}::{module};");
    let call = format!("{module}().await?;");
    let source = Source::read(content);
    if source.disables(module) {
        return Patch::Present;
    }
    if !source.is_balanced() {
        return Patch::Missing(UNREADABLE.to_string());
    }
    let mut text = content.to_string();
    let is_called =
        calls(&source.code, &format!("{module} ( )")) || calls(&source.comments, &format!("{module} ( ) . await"));
    if !is_called {
        let Some(next) = source.insert_before_the_end("fn database (", &call) else {
            return Patch::Missing(format!(
                "add `{declaration}`, `{export}` and, in the default seeder, `{call}`"
            ));
        };
        text = next;
    }
    text = Source::read(&text).declare(module, &declaration, "mod");
    let source = Source::read(&text);
    let exports = [imports(&source.code), imports(&source.comments)].concat();
    if !exports.iter().any(|import| import.path.contains(&module)) {
        text = source.insert_item(&export, &["pub use"], "mod");
    }
    finish(content, text)
}

pub(crate) fn has_code(content: &str, words: &str) -> bool {
    find(&Source::read(content).code, words).is_some()
}

fn finish(content: &str, text: String) -> Patch {
    if text == content {
        Patch::Present
    } else {
        Patch::Applied(text)
    }
}

#[derive(Debug, Clone, Copy)]
struct Token<'a> {
    start: usize,
    text: &'a str,
}

impl Token<'_> {
    fn end(&self) -> usize {
        self.start + self.text.len()
    }
}

struct Source<'a> {
    text: &'a str,
    // The text, where a line never starts inside a comment or a string.
    lines: String,
    code: Vec<Token<'a>>,
    comments: Vec<Token<'a>>,
}

impl<'a> Source<'a> {
    fn read(text: &'a str) -> Self {
        let mut source = Self {
            text,
            lines: text.to_string(),
            code: Vec::new(),
            comments: Vec::new(),
        };
        let mut at = 0;
        while let Some(blank) = text[at..].find(|c: char| !c.is_whitespace()) {
            let start = at + blank;
            at = start + token_length(&text[start..]);
            let token = Token {
                start,
                text: &text[start..at],
            };
            if token.text.contains('\n') {
                source.lines.replace_range(start..at, &token.text.replace('\n', " "));
            }
            match commented(token.text) {
                Some(inner) => {
                    let inner = Source::read(inner);
                    source.comments.extend(inner.code);
                    source.comments.extend(inner.comments);
                }
                None => source.code.push(token),
            }
        }
        source
    }

    fn is_balanced(&self) -> bool {
        let mut open = Vec::new();
        let matches = self.code.iter().all(|token| match token.text {
            "(" | "[" | "{" => {
                open.push(token.text);
                true
            }
            ")" => open.pop() == Some("("),
            "]" => open.pop() == Some("["),
            "}" => open.pop() == Some("{"),
            _ => true,
        });
        matches && open.is_empty()
    }

    fn disables(&self, module: &str) -> bool {
        declaration(&self.code, module).is_none() && declaration(&self.comments, module).is_some()
    }

    fn declare(&self, module: &str, item: &str, group: &str) -> String {
        match declaration(&self.code, module) {
            Some(_) => self.text.to_string(),
            None => self.insert_item(item, &[group], "use"),
        }
    }

    fn imports_around(&self, module: &str) -> (Vec<usize>, Vec<Import<'a>>) {
        let scope = declaration(&self.code, module).map_or(Vec::new(), |index| blocks(&self.code, index));
        let mut visible = imports(&self.code);
        visible.retain(|import| scope.starts_with(&blocks(&self.code, import.keyword)));
        (scope, visible)
    }

    fn join(&self, import: &Import, names: &str, format: &impl Fn(&str) -> String) -> String {
        let range = self.bytes(&import.tokens);
        let name = &self.text[range.clone()];
        let list = match self.code[import.tokens.start - 1].text {
            "::" => format!("{{{name}, {names}}}"),
            _ => format!("{name}, {names}"),
        };
        self.rewrite(import, range, &list, format)
    }

    fn without_export(&self, module: &str, name: &str, format: &impl Fn(&str) -> String) -> Option<String> {
        let (_, visible) = self.imports_around(module);
        let import = visible
            .iter()
            .find(|import| import.module() == Some(module) && import.path.last() == Some(&name))?;
        if visible.iter().filter(|other| other.keyword == import.keyword).count() == 1 {
            return Some(self.cut(self.bytes(&self.item_around(import.keyword))));
        }
        let text = |index: usize| self.code[index].text;
        let Range { mut start, mut end } = import.tokens.clone();
        loop {
            while text(start - 1) == "::" {
                start -= 2;
            }
            if (text(start - 1), text(end)) != ("{", "}") {
                break;
            }
            (start, end) = (start - 1, end + 1);
        }
        let Range { start: from, end: to } = self.bytes(&(start..end));
        let [before, after] = [self.code[start - 1], self.code[end]];
        let range = if before.text == "," && self.text[before.end()..from].trim().is_empty() {
            before.start..to
        } else if after.text == "," {
            let rest = &self.text[after.end()..];
            from..after.end() + rest.len() - rest.trim_start().len()
        } else {
            from..to
        };
        Some(self.rewrite(import, range, "", format))
    }

    fn rewrite(&self, import: &Import, range: Range<usize>, with: &str, format: &impl Fn(&str) -> String) -> String {
        let item = self.item_around(import.keyword);
        let statement = self.bytes(&(self.head(&item).start.min(import.keyword)..item.end));
        let before = &self.text[self.line_start(statement.start)..statement.start];
        let indent = if before.trim().is_empty() { before } else { "" };
        let edited = [
            &self.text[statement.start..range.start],
            with,
            &self.text[range.end..statement.end],
        ];
        let edited = edited
            .concat()
            .replace("\r\n", "\n")
            .replace(&format!("\n{indent}"), "\n");
        let formatted = format(&edited)
            .trim_end()
            .replace('\n', &format!("{}{indent}", self.newline()));
        [&self.text[..statement.start], &formatted, &self.text[statement.end..]].concat()
    }

    fn cut(&self, range: Range<usize>) -> String {
        let line = self.line_start(range.start)..self.next_line(range.end);
        let around = [&self.text[line.start..range.start], &self.text[range.end..line.end]].concat();
        let range = if around.trim().is_empty() { line } else { range };
        [&self.text[..range.start], &self.text[range.end..]].concat()
    }

    fn items(&self, block: Range<usize>) -> Vec<Range<usize>> {
        let mut items = Vec::new();
        let mut start = block.start;
        let mut index = block.start;
        while index < block.end {
            let last = closing(&self.code, index).min(block.end - 1);
            index = last + 1;
            let ends = match self.code[last].text {
                ";" => true,
                "}" => self.code.get(index).is_none_or(|next| next.text != ";"),
                "]" => find(&self.code[start..index], "# !") == Some(0),
                _ => false,
            };
            if ends {
                items.push(start..index);
                start = index;
            }
        }
        if start < block.end {
            items.push(start..block.end);
        }
        items
    }

    fn item_around(&self, index: usize) -> Range<usize> {
        let block = match blocks(&self.code, index).last() {
            Some(&open) => open + 1..closing(&self.code, open),
            None => 0..self.code.len(),
        };
        let mut items = self.items(block).into_iter();
        items.find(|item| item.contains(&index)).unwrap_or(index..index + 1)
    }

    fn head(&self, item: &Range<usize>) -> Range<usize> {
        let mut start = item.start;
        while start + 1 < item.end && self.code[start].text == "#" {
            start = closing(&self.code, start + 1) + 1;
        }
        start.min(item.end)..item.end
    }

    fn starts(&self, item: &Range<usize>, words: &str) -> bool {
        find(&self.code[self.head(item)], words) == Some(0)
    }

    fn statements(&self, items: &[Range<usize>], words: &str) -> Vec<Range<usize>> {
        let is_one = |item: &&Range<usize>| self.starts(item, words) && self.code[item.end - 1].text == ";";
        items.iter().filter(is_one).cloned().collect()
    }

    fn body(&self, signature: &str) -> Option<Range<usize>> {
        let start = find(&self.code, signature)?;
        let open = start + find(&self.code[start..], "{")?;
        Some(open + 1..closing(&self.code, open))
    }

    fn bytes(&self, tokens: &Range<usize>) -> Range<usize> {
        self.code[tokens.start].start..self.code[tokens.end - 1].end()
    }

    fn line_start(&self, at: usize) -> usize {
        self.lines[..at].rfind('\n').map_or(0, |end| end + 1)
    }

    fn next_line(&self, at: usize) -> usize {
        self.lines[at..].find('\n').map_or(self.text.len(), |end| at + end + 1)
    }

    fn above(&self, at: usize) -> usize {
        let is_attached = |line: &str| {
            let is_block = line.starts_with("/*") && !line.starts_with("/*!") && line.ends_with("*/");
            is_block || (line.starts_with("//") && !line.starts_with("//!"))
        };
        let mut start = self.line_start(at);
        while start > 0 && is_attached(self.lines[self.line_start(start - 1)..start].trim()) {
            start = self.line_start(start - 1);
        }
        start
    }

    fn before(&self, items: &[Range<usize>], index: usize) -> usize {
        let start = self.bytes(&items[index]).start;
        match index.checked_sub(1) {
            Some(previous) => self.next_line(self.bytes(&items[previous]).end).min(start),
            None => self.above(start),
        }
    }

    fn sorted(&self, items: &[Range<usize>], item: &str, group: &str) -> Option<usize> {
        let members = self.statements(items, group);
        let is_greater = |member: &Range<usize>| words(&self.text[self.bytes(&self.head(member))]).gt(words(item));
        let position = members.iter().position(is_greater).unwrap_or(members.len());
        match position.checked_sub(1) {
            Some(previous) => Some(self.next_line(self.bytes(&members[previous]).end)),
            None => members.first().map(|first| self.above(self.bytes(first).start)),
        }
    }

    fn insert_item(&self, item: &str, groups: &[&str], anchor: &str) -> String {
        let items = self.items(0..self.code.len());
        if let Some(at) = groups.iter().find_map(|group| self.sorted(&items, item, group)) {
            return self.insert(at, item);
        }
        let anchors = self.statements(&items, anchor);
        let at = anchors
            .last()
            .map_or(self.text.len(), |last| self.next_line(self.bytes(last).end));
        let gap = |line: Option<&str>| match line {
            Some(line) if !line.trim().is_empty() => "\n",
            _ => "",
        };
        let before = gap(self.text[..at].lines().last());
        let after = gap(self.text[at..].lines().next());
        self.insert(at, &format!("{before}{item}{after}"))
    }

    fn insert_in(&self, body: &Range<usize>, at: usize, statement: &str) -> String {
        let [open, close] = [self.code[body.start - 1].end(), self.code[body.end].start];
        self.insert(at.clamp(open, close), &format!("    {statement}"))
    }

    fn insert_before_the_end(&self, signature: &str, statement: &str) -> Option<String> {
        let body = self.body(signature)?;
        let items = self.items(body.clone());
        let last = items.len().checked_sub(1)?;
        let is_end = items[last].len() == 5 && self.starts(&items[last], "Ok ( ( ) )");
        is_end.then(|| self.insert_in(&body, self.before(&items, last), statement))
    }

    fn insert(&self, at: usize, block: &str) -> String {
        let newline = self.newline();
        let (head, tail) = self.text.split_at(at);
        let start = if head.is_empty() || head.ends_with('\n') {
            ""
        } else {
            newline
        };
        [head, start, &block.replace('\n', newline), newline, tail].concat()
    }

    fn newline(&self) -> &'static str {
        if self.text.contains("\r\n") { "\r\n" } else { "\n" }
    }
}

fn token_length(rest: &str) -> usize {
    let word = |text: &str| {
        text.find(|c: char| !c.is_alphanumeric() && c != '_')
            .unwrap_or(text.len())
    };
    let length = word(rest);
    let after = &rest[length..];
    let quoted = after.trim_start_matches('#');
    if matches!(&rest[..length], "r" | "br" | "cr") && quoted.starts_with('"') {
        let hashes = after.len() - quoted.len();
        let end = format!("\"{}", &after[..hashes]);
        let start = length + hashes + 1;
        return rest[start..]
            .find(&end)
            .map_or(rest.len(), |found| start + found + end.len());
    }
    if let Some(name) = rest.strip_prefix("r#")
        && word(name) > 0
    {
        return 2 + word(name);
    }
    let mut chars = rest.chars().skip(1);
    match rest.chars().next() {
        _ if length > 0 => length,
        _ if rest.starts_with("//") => rest.find('\n').unwrap_or(rest.len()),
        _ if rest.starts_with("/*") => block_comment_length(rest),
        _ if rest.starts_with("::") => 2,
        Some('"') => literal_length(rest, '"'),
        Some('\'') if matches!((chars.next(), chars.next()), (Some('\\'), _) | (_, Some('\''))) => {
            literal_length(rest, '\'')
        }
        first => first.map_or(0, char::len_utf8),
    }
}

fn literal_length(rest: &str, quote: char) -> usize {
    let mut escaped = false;
    for (index, ch) in rest.char_indices().skip(1) {
        if ch == quote && !escaped {
            return index + 1;
        }
        escaped = ch == '\\' && !escaped;
    }
    rest.len()
}

fn block_comment_length(rest: &str) -> usize {
    let mut depth = 0;
    let mut at = 0;
    while let Some(found) = rest[at..].find(['/', '*']) {
        at += found;
        match rest.get(at..at + 2) {
            Some("/*") => depth += 1,
            Some("*/") => depth -= 1,
            _ => {
                at += 1;
                continue;
            }
        }
        at += 2;
        if depth == 0 {
            return at;
        }
    }
    rest.len()
}

fn commented(token: &str) -> Option<&str> {
    let line = token.strip_prefix("//").map(|text| text.trim_start_matches('/'));
    let block = || {
        token
            .strip_prefix("/*")
            .map(|text| text.strip_suffix("*/").unwrap_or(text))
    };
    line.or_else(block)
}

#[derive(Debug, Clone)]
struct Import<'a> {
    keyword: usize,
    tokens: Range<usize>,
    path: Vec<&'a str>,
    name: &'a str,
}

impl Import<'_> {
    fn module(&self) -> Option<&str> {
        self.path.iter().nth_back(1).copied()
    }

    fn gives(&self, module: &str, name: &str) -> bool {
        self.name == name || (self.name == "*" && self.module() == Some(module))
    }
}

fn imports<'a>(tokens: &[Token<'a>]) -> Vec<Import<'a>> {
    let mut imports = Vec::new();
    for keyword in (0..tokens.len()).filter(|&index| tokens[index].text == "use") {
        let mut path = Vec::new();
        let mut groups = Vec::new();
        let mut start = keyword + 1;
        for (index, token) in tokens.iter().enumerate().skip(start) {
            let part = &tokens[start..index];
            match (token.text, part) {
                ("::", []) => {}
                ("::", [segment]) => path.push(segment.text),
                ("{", []) => groups.push(path.len()),
                ("," | "}" | ";", _) => {
                    if let [name, ..] = part
                        && (part.len() == 1 || (part.len() == 3 && part[1].text == "as"))
                    {
                        imports.push(Import {
                            keyword,
                            tokens: start..index,
                            path: [&path[..], &[name.text]].concat(),
                            name: part[part.len() - 1].text,
                        });
                    }
                    if token.text == "}" {
                        groups.pop();
                    }
                    path.truncate(groups.last().copied().unwrap_or_default());
                }
                ("::" | "{", _) => break,
                _ => continue,
            }
            if token.text == ";" {
                break;
            }
            start = index + 1;
        }
    }
    imports
}

fn registers(tokens: &[Token], module: &str) -> bool {
    let text = |index: usize| tokens.get(index).map_or("", |token| token.text);
    let is_registered = |index: usize| {
        let mut first = index;
        while first >= 2 && text(first - 1) == "::" {
            first -= 2;
        }
        let is_handler = first == index || matches!(text(index - 2), "handlers" | "self");
        let in_resource = first >= 3 && find(&tokens[first - 3..first], "resource ! (") == Some(0);
        let before = first.checked_sub(1).map_or("", text);
        let after = [text(index + 1), text(index + 2)];
        let is_used = match after {
            [")", _] | ["::", "{"] if in_resource => true,
            ["::", _] => !in_resource && matches!(before, "(" | "," | "=" | "{" | "use"),
            _ => false,
        };
        is_handler && is_used
    };
    let is_renamed = |import: &Import| import.path.ends_with(&["handlers", module]) && import.name != module;
    (0..tokens.len()).any(|index| tokens[index].text == module && is_registered(index))
        || imports(tokens).iter().any(is_renamed)
}

fn calls(tokens: &[Token], call: &str) -> bool {
    let is_function = |index: usize| index == 0 || tokens[index - 1].text != ".";
    let mut windows = tokens.windows(call.split(' ').count()).enumerate();
    windows.any(|(index, window)| find(window, call).is_some() && is_function(index))
}

fn declaration(tokens: &[Token], module: &str) -> Option<usize> {
    let inline = find(tokens, &format!("mod {module} {{"));
    find(tokens, &format!("mod {module} ;")).or(inline)
}

fn blocks(tokens: &[Token], index: usize) -> Vec<usize> {
    let mut open = Vec::new();
    for (index, token) in tokens[..index].iter().enumerate() {
        match token.text {
            "{" => open.push(index),
            "}" => drop(open.pop()),
            _ => {}
        }
    }
    open
}

fn closing(tokens: &[Token], open: usize) -> usize {
    let mut depth = 0;
    for (index, token) in tokens.iter().enumerate().skip(open) {
        match token.text {
            "(" | "[" | "{" => depth += 1,
            ")" | "]" | "}" => depth -= 1,
            _ => {}
        }
        if depth <= 0 {
            return index;
        }
    }
    tokens.len()
}

fn find(tokens: &[Token], words: &str) -> Option<usize> {
    let words: Vec<&str> = words.split(' ').collect();
    tokens
        .windows(words.len())
        .position(|window| window.iter().map(|token| token.text).eq(words.iter().copied()))
}

fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .filter(|word| !word.is_empty())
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
            "mod post;\n\npub use post::{\n    Draft, Post, PostKind,\n};\npub use user::User;\n"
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
    route.get("/", photos::home);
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
    fn an_export_in_another_form_is_present() {
        for models in [
            "mod post;\n\npub use self::post::{Post, PostFactory, PostPolicy};\n",
            "mod post;\n\npub(crate) use post::{Post, PostFactory, PostPolicy};\n",
            "mod post;\n\npub use post::{\n    Post, // the article\n    PostFactory,\n    PostPolicy,\n};\n",
            "mod post;\nmod tag;\n\npub use {\n    post::{Post, PostFactory, PostPolicy},\n    tag::Tag,\n};\n",
            "pub mod blog {\n    mod post;\n    pub use post::{Post, PostFactory, PostPolicy};\n}\n\npub use blog::*;\n",
            "mod blog {\n    pub mod post;\n}\n\npub use blog::post::{Post, PostFactory, PostPolicy};\n",
            "mod blog;\n\npub use blog::{Post, PostFactory, PostPolicy};\n",
            "#[path = \"blog/post.rs\"]\nmod post;\n\npub use post::{Post, *};\n",
            "mod post; /* pub use post::Draft; */\npub use post::Post; pub use post::{PostFactory, PostPolicy};\n",
        ] {
            let patch = model(models, "post", &["Post", "PostFactory", "PostPolicy"], &[]);
            assert_eq!(patch, Patch::Present, "{models}");
        }
    }

    #[test]
    fn an_enum_joins_and_leaves_an_export_in_any_form() {
        for (models, joined) in [
            (
                "mod post;\n\npub use self::post::Post; // mine, do not touch\n",
                "mod post;\n\npub use self::post::{Post, PostKind}; // mine, do not touch\n",
            ),
            (
                "mod post;\n\npub use post::{\n    Post, // the article\n    PostPolicy,\n};\n",
                "mod post;\n\npub use post::{\n    Post, // the article\n    PostPolicy, PostKind,\n};\n",
            ),
            (
                "pub use {\n    post::{Post as Article, Post},\n    tag::Tag,\n};\nmod post;\n",
                "pub use {\n    post::{Post as Article, Post, PostKind},\n    tag::Tag,\n};\nmod post;\n",
            ),
            (
                "pub mod blog {\n    mod post;\n    pub use post::{inner::Draft, Post};\n}\npub use blog::*;\n",
                "pub mod blog {\n    mod post;\n    pub use post::{inner::Draft, Post, PostKind};\n}\npub use blog::*;\n",
            ),
            (
                "mod post;\npub use post::{Post};\npub mod prelude {\n    pub use super::post::*;\n}\n",
                "mod post;\npub use post::{Post, PostKind};\npub mod prelude {\n    pub use super::post::*;\n}\n",
            ),
        ] {
            assert_eq!(applied(model(models, "post", &["Post", "PostKind"], &[])), joined);
            let left = applied(model(joined, "post", &["Post"], &["PostKind"]));
            assert_eq!(left.replace("{Post}", "Post"), models.replace("{Post}", "Post"));
        }
        for (models, left) in [
            (
                "mod post;\n\n#[cfg(feature = \"draft\")]\npub use post::PostKind;\npub use post::Post;\n",
                "mod post;\n\npub use post::Post;\n",
            ),
            (
                "mod post;\npub use post::{PostKind as Kind, Post};\n",
                "mod post;\npub use post::{Post};\n",
            ),
            (
                "mod post;\npub use {post::PostKind, tag::Tag, post::Post};\n",
                "mod post;\npub use {tag::Tag, post::Post};\n",
            ),
        ] {
            assert_eq!(applied(model(models, "post", &["Post"], &["PostKind"])), left);
        }
    }

    #[test]
    fn an_export_that_cannot_follow_gets_an_instruction() {
        for models in [
            "mod blog;\n\npub use blog::Post;\n",
            "mod blog {\n    mod post;\n}\n\npub use blog::Post;\n",
        ] {
            assert_eq!(
                model(models, "post", &["Post", "PostKind"], &[]),
                Patch::Missing("add `pub use post::PostKind;` next to the module `post`".into()),
                "{models}"
            );
        }
        assert_eq!(
            model("mod blog {\n    mod post;\n}\n", "post", &["Post", "PostKind"], &[]),
            Patch::Missing("add `pub use post::{Post, PostKind};` next to the module `post`".into())
        );
    }

    #[test]
    fn a_module_commented_out_stays_commented_out() {
        for models in [
            "// mod post;\nmod user;\n\n// pub use post::{Post, PostPolicy};\npub use user::User;\n",
            "mod user;\n/* mod post;\npub use post::{Post, PostPolicy}; */\n",
            "//mod post;\n",
            "mod post;\n\n// pub use post::{\n//     Post,\n//     PostPolicy,\n// };\n",
        ] {
            assert_eq!(
                model(models, "post", &["Post", "PostPolicy"], &[]),
                Patch::Present,
                "{models}"
            );
        }
        for handlers in [
            "// pub mod posts;\n",
            "/*\npub mod posts;\n*/\n",
            "pub mod posts {\n}\n",
        ] {
            assert_eq!(register_handler(handlers, "posts"), Patch::Present, "{handlers}");
        }
        let seeders = applied(register_seeder(&read("skeleton/database/seeders/mod.rs"), "posts"));
        let disabled = seeders
            .replace("mod posts;", "// mod posts;")
            .replace("pub use posts", "// pub use posts");
        for disabled in [
            disabled.replace("    posts().await?;", "    // posts().await?;"),
            disabled.replace("    posts().await?;\n", ""),
        ] {
            assert_eq!(register_seeder(&disabled, "posts"), Patch::Present, "{disabled}");
        }
    }

    #[test]
    fn a_comment_that_only_names_a_module_changes_nothing() {
        let models = "// Use post::Post to write an article; each mod has one.\nmod user;\n";
        assert!(applied(model(models, "post", &["Post"], &[])).contains("mod post;\n"));
        for comment in [
            "The posts, and their comments.",
            "The mobile application reads posts as JSON.",
            "See posts::index for the filters.",
        ] {
            let routes = format!("pub fn routes(route: &mut Router) {{\n    // {comment}\n}}\n");
            let patch = register_resource(&routes, "posts", "resource!(posts);");
            assert!(applied(patch).contains("    resource!(posts);\n"), "{comment}");
        }
        for line in ["user.posts().create(3).await?;", "// posts() needs the users."] {
            let seeders = format!("pub async fn database() -> laravel::Result<()> {{\n    {line}\n    Ok(())\n}}\n");
            let patch = register_seeder(&seeders, "posts");
            assert!(applied(patch).contains("    posts().await?;\n"), "{line}");
        }
    }

    #[test]
    fn a_file_that_cannot_be_read_is_left_alone() {
        let expected = Patch::Missing(UNREADABLE.to_string());
        assert_eq!(model("mod blog {\n", "post", &["Post"], &[]), expected);
        assert_eq!(register_handler("pub mod blog {\n", "posts"), expected);
        let routes = "pub fn routes(route: &mut Router) {\n    route.get(\"/\", home;\n}\n";
        assert_eq!(register_resource(routes, "posts", "resource!(posts);"), expected);
        let seeders = "pub async fn database() -> laravel::Result<()> {\n    Ok(())\n";
        assert_eq!(register_seeder(seeders, "posts"), expected);
    }

    #[test]
    fn explicit_routes_replace_the_resource() {
        for route in [
            "route.get(\"/posts\", posts::index);",
            "// route.get(\"/posts\", posts::index);",
            "/* route.get(\"/posts\", posts::index); */",
            "route.get(\n        \"/posts\",\n        crate::http::handlers::posts::index,\n    );",
            "route.group(|route| {\n        resource!(\n            posts\n        );\n    });",
        ] {
            let routes = format!("pub fn routes(route: &mut Router) {{\n    {route}\n}}\n");
            let patch = register_resource(&routes, "posts", "resource!(posts);");
            assert_eq!(patch, Patch::Present, "{route}");
        }
        for import in [
            "use crate::http::handlers::posts::{index, store};",
            "use crate::http::handlers::posts as articles;",
        ] {
            let routes = format!("{import}\n\npub fn routes(route: &mut Router) {{\n}}\n");
            let patch = register_resource(&routes, "posts", "resource!(posts);");
            assert_eq!(patch, Patch::Present, "{import}");
        }
        for route in [
            "route.get(\"/posts::index\", home);",
            "route.get(\"/\", blog_posts::index);",
            "route.get(\"/\", admin::posts::index);",
            "resource!(posts::comments);",
        ] {
            let routes = format!("pub fn routes(route: &mut Router) {{\n    {route}\n}}\n");
            let patch = register_resource(&routes, "posts", "resource!(posts);");
            assert!(applied(patch).contains("    resource!(posts);\n"), "{route}");
        }
    }

    #[test]
    fn a_module_never_lands_between_another_one_and_what_belongs_to_it() {
        let search =
            "#[cfg(any(\n    feature = \"search\",\n    feature = \"everything-else-enabled\"\n))]\npub mod search;\n";
        let explained = "/* Search is slow,\n\n   keep it last. */\npub mod search;\n";
        for module in [search, explained] {
            for (before, after) in [
                ("pub mod admin;\n", "pub mod admin;\npub mod posts;\n"),
                (
                    "pub mod admin; /* for us\n   only */\n\n",
                    "pub mod admin; /* for us\n   only */\npub mod posts;\n\n",
                ),
                ("//! Handlers.\n", "//! Handlers.\npub mod posts;\n"),
                ("#![allow(dead_code)]\n\n", "#![allow(dead_code)]\n\npub mod posts;\n"),
            ] {
                let handlers = applied(register_handler(&format!("{before}{module}"), "posts"));
                assert_eq!(handlers, format!("{after}{module}"));
            }
        }
        let inline = "pub mod admin {\n    pub mod users;\n}\n\n#[cfg(test)]\nmod tests {\n    mod posts_help;\n}\n";
        assert_eq!(
            applied(register_handler(inline, "posts")),
            format!("{inline}\npub mod posts;\n")
        );
    }

    #[test]
    fn strings_and_one_line_bodies_do_not_mislead_the_insertion() {
        let head = "use laravel::routing::resource;\n\nuse crate::http::handlers::posts;\n\n";
        let file = |body: &str| format!("{head}pub fn routes(route: &mut Router) {{{body}}}\n");
        for (body, expected) in [
            (
                "\n    route.get(\"/a\", async || \"}\n\");\n",
                "\n    route.get(\"/a\", async || \"}\n\");\n    resource!(posts);\n",
            ),
            (
                "\n    route.get(\"/a\", async || ['{', '\"', '\\'']);\n",
                "\n    route.get(\"/a\", async || ['{', '\"', '\\'']);\n    resource!(posts);\n",
            ),
            (
                "\n    route.get(\"/a\", async || r#\"\"}\"#);\n",
                "\n    route.get(\"/a\", async || r#\"\"}\"#);\n    resource!(posts);\n",
            ),
            (" resource!(photos); ", " resource!(photos); \n    resource!(posts);\n"),
            (
                "\n    route\n        .fallback(missing);\n",
                "\n    resource!(posts);\n    route\n        .fallback(missing);\n",
            ),
        ] {
            let routes = register_resource(&file(body), "posts", "resource!(posts);");
            assert_eq!(applied(routes), file(expected));
        }
        let seeder = "pub async fn database() -> laravel::Result<()> { users().await?; Ok(()) }\n";
        let seeder = applied(register_seeder(seeder, "posts"));
        assert!(
            seeder.contains("users().await?; \n    posts().await?;\nOk(()) }"),
            "{seeder}"
        );
    }

    #[test]
    fn a_seeder_called_in_another_form_is_present() {
        let file = |uses: &str, body: &str| {
            format!("{uses}\n\npub async fn database() -> laravel::Result<()> {{\n    {body}\n}}\n")
        };
        for (uses, body) in [
            ("mod posts;\npub use self::posts::posts;", "posts().await"),
            ("mod posts;\npub use posts::*;", "posts::posts().await?;\n    Ok(())"),
            (
                "pub mod posts;\npub use {posts::posts};",
                "try_join!(posts(), tags())?;\n    Ok(())",
            ),
            ("mod posts;\npub use posts::posts;", "// posts().await?;\n    Ok(())"),
        ] {
            assert_eq!(
                register_seeder(&file(uses, body), "posts"),
                Patch::Present,
                "{uses} {body}"
            );
        }
    }

    #[test]
    fn every_line_keeps_its_ending() {
        let windows = |text: &str| text.replace('\n', "\r\n");
        let models = "mod user;\n\npub use user::{User, UserFactory};\n";
        let long = "mod post;\nmod user;\n\npub use post::{\n    Post,\n};\npub use user::User;\n";
        let routes = read("skeleton/src/routes/api.rs");
        let seeders = read("skeleton/database/seeders/mod.rs");
        for apply in [
            &|text: &str| model(text, "post", &["Post"], &[]) as Patch,
            &|text: &str| model(text, "post", &["Post", "PostKind"], &[]),
        ] as [&dyn Fn(&str) -> Patch; 2]
        {
            assert_eq!(applied(apply(&windows(models))), windows(&applied(apply(models))));
        }
        let joined = |text: &str| applied(model(text, "post", &["Post", "PostKind"], &[]));
        assert_eq!(joined(&windows(long)), windows(&joined(long)));
        let resource = |text: &str| applied(register_resource(text, "posts", "resource!(posts);"));
        assert_eq!(resource(&windows(&routes)), windows(&resource(&routes)));
        let seeder = |text: &str| applied(register_seeder(text, "posts"));
        assert_eq!(seeder(&windows(&seeders)), windows(&seeder(&seeders)));

        assert_eq!(
            applied(register_handler("pub mod admin;\npub mod welcome;", "posts")),
            "pub mod admin;\npub mod posts;\npub mod welcome;"
        );
        assert_eq!(
            applied(register_handler("pub mod admin;", "posts")),
            "pub mod admin;\npub mod posts;\n"
        );
    }

    #[test]
    fn a_file_cut_anywhere_never_panics() {
        let models = "#![allow(x)]\n#[cfg(a)]\nmod post; // {\npub use {post::{Post, *}, r#\"\"#, 'a', 'b};\n/* /* */ é */\n\
                      #[a(use post::Post;)] use ::post::{Post as é, r#type::PostPolicy,};";
        let files = [
            models.to_string(),
            read("skeleton/src/routes/api.rs"),
            read("skeleton/database/seeders/mod.rs"),
        ];
        for file in files {
            for (index, _) in file.char_indices() {
                for text in [&file[..index], &file[index..]] {
                    model(text, "post", &["Post", "PostKind"], &["Post", "PostPolicy"]);
                    register_handler(text, "posts");
                    register_resource(text, "posts", "resource!(posts);");
                    register_seeder(text, "posts");
                }
            }
        }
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
