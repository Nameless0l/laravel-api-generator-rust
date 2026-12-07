use laravel::db::col;
use laravel::http::{Created, NoContent};
use laravel::model::{create, update};
use laravel::pagination::Paginator;
use laravel::prelude::*;
use laravel::time::civil::Date;
use laravel::validation::Sometimes;

use crate::models::{Author, AuthorPolicy, Book};

const PER_PAGE: i64 = 15;
const MAX_PER_PAGE: i64 = 100;
const SORTABLE: &[&str] = &[
    "id",
    "favorite_book_isbn",
    "fullName",
    "email",
    "born_on",
    "created_at",
    "updated_at",
];

#[laravel::query]
pub struct AuthorIndex {
    #[default]
    pub filter: serde_json::Map<String, serde_json::Value>,
    pub sort: Option<String>,
    pub per_page: Option<i64>,
}

#[laravel::input(fills = Author)]
#[validate(anyone)]
pub struct StoreAuthor {
    #[validate(exists(Book::isbn))]
    pub favorite_book_isbn: Option<String>,
    #[validate(required, max_length(255))]
    #[serde(rename = "fullName")]
    pub full_name: String,
    #[validate(required, max_length(255), email, unique(Author::email))]
    pub email: String,
    #[validate(required, before_today)]
    pub born_on: Date,
}

#[laravel::input(fills = Author)]
#[validate(anyone)]
pub struct UpdateAuthor {
    #[validate(exists(Book::isbn))]
    pub favorite_book_isbn: Sometimes<Option<String>>,
    #[validate(required, max_length(255))]
    #[serde(rename = "fullName")]
    pub full_name: Sometimes<String>,
    #[validate(required, max_length(255), email, unique(Author::email, ignore = route("author")))]
    pub email: Sometimes<String>,
    #[validate(required, before_today)]
    pub born_on: Sometimes<Date>,
}

pub async fn index(Query(query): Query<AuthorIndex>) -> laravel::Result<Json<Paginator<Author>>> {
    laravel::abort_unless(AuthorPolicy::view_any(None), 403)?;

    let mut authors = Author::query();

    for (name, value) in &query.filter {
        let Some(text) = value.as_str() else { continue };
        let condition = match name.as_str() {
            "id" => text.parse().ok().map(|value: i64| Author::id.eq(value)),
            "favorite_book_isbn" => Some(Author::favorite_book_isbn.eq(text)),
            "fullName" => Some(Author::full_name.eq(text)),
            "email" => Some(Author::email.eq(text)),
            "born_on" => text.parse().ok().map(|value: Date| Author::born_on.eq(value)),
            _ => None,
        };
        authors = authors.filter(condition);
    }

    for token in query.sort.as_deref().unwrap_or_default().split(',') {
        let (name, descending) = match token.strip_prefix('-') {
            Some(name) => (name, true),
            None => (token, false),
        };
        if let Some(column) = SORTABLE.iter().find(|column| **column == name) {
            let column = col(column);
            authors = authors.order_by(if descending { column.desc() } else { column.asc() });
        }
    }

    let per_page = query.per_page.unwrap_or(PER_PAGE).clamp(1, MAX_PER_PAGE) as u64;
    let authors = authors.order_by(Author::id.desc()).paginate(per_page).await?;

    Ok(Json(authors.with_query_string()))
}

pub async fn show(author: Author) -> laravel::Result<Json<Author>> {
    laravel::abort_unless(AuthorPolicy::view(None, &author), 403)?;

    Ok(Json(author))
}

pub async fn store(Valid(input): Valid<StoreAuthor>) -> laravel::Result<Created<Author>> {
    laravel::abort_unless(AuthorPolicy::create(None), 403)?;

    let author = create!(Author { ..input }).await?;

    Ok(Created(author))
}

pub async fn update(mut author: Author, Valid(input): Valid<UpdateAuthor>) -> laravel::Result<Json<Author>> {
    laravel::abort_unless(AuthorPolicy::update(None, &author), 403)?;

    update!(author { ..input }).await?;

    Ok(Json(author))
}

pub async fn destroy(author: Author) -> laravel::Result<NoContent> {
    laravel::abort_unless(AuthorPolicy::delete(None, &author), 403)?;

    author.delete().await?;

    Ok(NoContent)
}
