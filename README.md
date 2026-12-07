# Laravel API Generator for Laravel Rust

`cargo fullapi` writes a complete REST API into a [Laravel Rust](https://github.com/laravel/rust) application: migrations, models with their relations, policies and factories, handlers with validation, filtering, sorting and pagination, seeders, and an HTTP test suite.

It reads the same `api-schema.yaml` as [Laravel API Generator](https://github.com/Nameless0l/laravel-api-generator) for Laravel PHP: one file describes the API in both languages.

This is a beta for `laravel-rust` 0.2. The generated code is checked in CI on SQLite and PostgreSQL: it compiles, passes `cargo fmt --check` and `cargo clippy -- -D warnings`, and its tests pass.

## Install

```bash
cargo install --locked --git https://github.com/Nameless0l/laravel-api-generator-rust cargo-fullapi
```

## Generate

One entity, from the root of the application:

```bash
cargo fullapi Post --fields="title:string,content:text:nullable,status:enum(draft,published):default=draft"
```

A whole API, from an `api-schema.yaml` at the root of the application:

```yaml
entities:
  Category:
    fields:
      name: string unique

  Post:
    fields:
      title: string
      status: enum(draft,published) default=draft
      views: { type: integer, default: 0, rules: 'min:0' }
    relations:
      category: belongsTo Category
      tags: belongsToMany Tag
      comments: morphMany Comment

  Tag:
    fields:
      name: string unique

  Comment:
    fields:
      body: text
    relations:
      commentable: morphTo
```

```bash
cargo fullapi
```

Then create the tables and run the tests:

```bash
laravel migrate
cargo test
```

Without the `laravel` command, `cargo run -- migrate` does the same.

On Windows with SQLite, the tests need an absolute path and the WAL journal in `.env`:

```
DATABASE_URL=sqlite://C:/projects/blog/storage/app/database.sqlite?mode=rwc&journal_mode=wal
```

`GET /api/posts`, `POST /api/posts`, `GET /api/posts/{post}`, `PUT` or `PATCH /api/posts/{post}` and `DELETE /api/posts/{post}` answer, and so do the routes of the other entities.

## What each entity gets

| File | Content |
| --- | --- |
| `database/migrations/<date>_create_posts_table.rs` | Columns, foreign keys and morph columns. A many-to-many relation adds a pivot table. |
| `src/models/post.rs` | The model and its relations, one Rust enum per enum field, the policy and the factory |
| `src/http/handlers/posts.rs` | Validated inputs and the `index`, `show`, `store`, `update` and `destroy` handlers |
| `database/seeders/posts.rs` | A seeder that runs the factory |
| `tests/posts.rs` | HTTP tests for every route: lists, filters, sorts, pages, validation errors, writes and deletes |

`src/models/mod.rs`, `src/http/handlers/mod.rs`, `src/routes/api.rs` and `database/seeders/mod.rs` receive the lines that declare the entity. The rest of these files stays as you wrote it.

The generated policies allow everyone. Change them in `src/models/post.rs` before you expose the API. The API routes of Laravel Rust 0.2 have no guard, so the handlers pass `None` as the user: a policy decides from the row alone until token authentication arrives.

## Fields

| Type | Rust | Also accepted |
| --- | --- | --- |
| `string` | `String` | `varchar`, `char` |
| `text` | `String` | `longtext`, `mediumtext` |
| `integer` | `i32` | `int`, `smallint`, `tinyint` |
| `bigint` | `i64` | `biginteger` |
| `float` | `f64` | `double`, `real` |
| `decimal` | `Decimal` | `money` |
| `boolean` | `bool` | `bool` |
| `date`, `time`, `datetime` | `Date`, `Time`, `Timestamp` | `timestamp` |
| `json` | `serde_json::Value` | `jsonb`, `array` |
| `uuid` | `Uuid` | |
| `enum(a,b)` | A Rust enum | `{ enum: [a, b] }` |

Add `nullable`, `unique`, `primary` or `default=value` after the type. The mapping form takes the same settings and the validation `rules` you know from Laravel, as in `{ type: string, rules: 'min:3|max:40' }`.

A `string` holds 255 characters and a `decimal` 8 digits, 2 of them after the point. Larger values are refused with a `422`. A larger `max` widens the column: `{ type: decimal, rules: 'min:0|max:100000000' }`. Past 1000 characters a `string` becomes a text, and past 32 bits an `integer` becomes a `bigint`. MySQL cannot index long texts, so a `unique` string or text stops at 768 characters and a `primary` string at 255.

A `date` is sent as `2026-01-31`, a `time` as `09:30:00` and a `datetime` with its offset, `2026-01-31T09:30:00Z`. A `json` field takes an object or a list.

## Relations

`belongsTo`, `hasOne`, `hasMany` and `belongsToMany`: write one side, the generator adds the other. `morphTo`, `morphOne` and `morphMany`: write both sides, like `comments` and `commentable` above. A relation points to an entity of the schema, to one generated earlier, or to `User`.

The type and the id of a polymorphic parent are sent together, as `commentable_type` and `commentable_id`, and the parent must exist. Deleting it leaves its polymorphic children, as in Laravel PHP.

A `belongsTo` is required, and its rows are deleted with the parent. Declare its column as a nullable field, such as `category_id: bigint nullable`, to make it optional.

`foreignKey` and `pivotTable` rename what the generator would pick: `{ type: belongsTo, model: User, foreignKey: reader_id }`.

A many-to-many relation adds a list of ids to the store and update inputs, named after the relation: `tag_ids` for `tags`, `member_ids` for `members: belongsToMany User`. It holds 100 ids at most. The pivot table follows the list, in the transaction that writes the row.

## Query string

```
GET /api/posts?filter[status]=draft&sort=-created_at,title&page=2&per_page=50
```

`filter[column]` matches an exact value. `sort` takes a comma separated list, `-` for descending. `per_page` defaults to 15 and stays between 1 and 100. Names and values that mean nothing for the entity are ignored.

## Options

| Option | Effect |
| --- | --- |
| `--fields=` | Inline fields for one entity |
| `--schema=` | A schema file, or `-` for standard input |
| `--path=` | The application directory, when it is not the current one |
| `--dry-run` | Shows what would change and writes nothing |
| `--json` | Prints one JSON document, the protocol of the PHP package |
| `--force` | Overwrites the files of these entities that were edited by hand |

## Running it again

`.api-generator/manifest.json` records every entity and every generated file. Commit it.

- The same command twice changes nothing.
- A file you edited is kept and reported, unless you pass `--force`. After a change of the schema, complete it by hand: a model whose policy you edited does not get the new fields, and `--force` replaces the policy with the open one.
- `cargo fullapi Post` alone writes `Post` again from its recorded definition.
- A new relation updates the files of the other entity too.
- A table that another migration creates is refused, even with `--force`.

## Limits of this beta

- `User` belongs to the application. Relations toward it work (`author: belongsTo User`, `members: belongsToMany User`), its model and its table are never changed.
- A many-to-many relation between an entity and itself is refused.
- An entity that you rename or take out of the schema stays recorded, and its relations still apply to the others. To remove it, delete its files, its lines in the four [files that declare it](#what-each-entity-gets) and its entries in `.api-generator/manifest.json`.
- Soft deletes are read and reported, and the rows are deleted for good.
- Rules that compare two fields, such as `same:other` or `after:starts_at`, are skipped with a warning.
- The options of the PHP package that have no Rust counterpart, such as `query_builder` or `pest`, are ignored with a warning.

## License

MIT
