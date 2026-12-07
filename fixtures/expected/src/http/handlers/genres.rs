use laravel::db::{self, col};
use laravel::http::{Created, NoContent};
use laravel::model::{create, update};
use laravel::pagination::Paginator;
use laravel::prelude::*;
use laravel::validation::Sometimes;

use crate::models::{Book, Genre, GenrePolicy};

const PER_PAGE: i64 = 15;
const MAX_PER_PAGE: i64 = 100;
const SORTABLE: &[&str] = &["code", "parent_code", "label", "created_at", "updated_at"];

#[laravel::query]
pub struct GenreIndex {
    #[default]
    pub filter: serde_json::Map<String, serde_json::Value>,
    pub sort: Option<String>,
    pub per_page: Option<i64>,
}

#[laravel::input(fills = Genre)]
#[validate(anyone)]
pub struct StoreGenre {
    #[validate(exists(Genre::code))]
    pub parent_code: Option<i64>,
    #[validate(required, max_length(255), unique(Genre::label))]
    pub label: String,
    #[fill(skip)]
    #[validate(bail, max_items(100), each(exists(Book::isbn)))]
    pub book_ids: Sometimes<Vec<String>>,
}

#[laravel::input(fills = Genre)]
#[validate(anyone)]
pub struct UpdateGenre {
    #[validate(exists(Genre::code))]
    pub parent_code: Sometimes<Option<i64>>,
    #[validate(required, max_length(255), unique(Genre::label, ignore = route("genre")))]
    pub label: Sometimes<String>,
    #[fill(skip)]
    #[validate(bail, max_items(100), each(exists(Book::isbn)))]
    pub book_ids: Sometimes<Vec<String>>,
}

pub async fn index(Query(query): Query<GenreIndex>) -> laravel::Result<Json<Paginator<Genre>>> {
    laravel::abort_unless(GenrePolicy::view_any(None), 403)?;

    let mut genres = Genre::query();

    for (name, value) in &query.filter {
        let Some(text) = value.as_str() else { continue };
        let condition = match name.as_str() {
            "code" => text.parse().ok().map(|value: i64| Genre::code.eq(value)),
            "parent_code" => text.parse().ok().map(|value: i64| Genre::parent_code.eq(value)),
            "label" => Some(Genre::label.eq(text)),
            _ => None,
        };
        genres = genres.filter(condition);
    }

    for token in query.sort.as_deref().unwrap_or_default().split(',') {
        let (name, descending) = match token.strip_prefix('-') {
            Some(name) => (name, true),
            None => (token, false),
        };
        if let Some(column) = SORTABLE.iter().find(|column| **column == name) {
            let column = col(column);
            genres = genres.order_by(if descending { column.desc() } else { column.asc() });
        }
    }

    let per_page = query.per_page.unwrap_or(PER_PAGE).clamp(1, MAX_PER_PAGE) as u64;
    let genres = genres.order_by(Genre::code.desc()).paginate(per_page).await?;

    Ok(Json(genres.with_query_string()))
}

pub async fn show(genre: Genre) -> laravel::Result<Json<Genre>> {
    laravel::abort_unless(GenrePolicy::view(None, &genre), 403)?;

    Ok(Json(genre))
}

pub async fn store(Valid(input): Valid<StoreGenre>) -> laravel::Result<Created<Genre>> {
    laravel::abort_unless(GenrePolicy::create(None), 403)?;

    let genre = db::transaction(async |_| {
        let genre = create!(Genre { ..&input }).await?;
        if let Some(ids) = input.book_ids.present() {
            genre.books().sync(ids).await?;
        }

        Ok(genre)
    })
    .await?;

    Ok(Created(genre))
}

pub async fn update(mut genre: Genre, Valid(input): Valid<UpdateGenre>) -> laravel::Result<Json<Genre>> {
    laravel::abort_unless(GenrePolicy::update(None, &genre), 403)?;

    db::transaction(async |_| {
        update!(genre { ..&input }).await?;
        if let Some(ids) = input.book_ids.present() {
            genre.books().sync(ids).await?;
        }

        Ok(())
    })
    .await?;

    Ok(Json(genre))
}

pub async fn destroy(genre: Genre) -> laravel::Result<NoContent> {
    laravel::abort_unless(GenrePolicy::delete(None, &genre), 403)?;

    genre.delete().await?;

    Ok(NoContent)
}
