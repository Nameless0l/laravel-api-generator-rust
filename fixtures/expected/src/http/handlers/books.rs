use laravel::db::{self, col};
use laravel::http::{Created, NoContent};
use laravel::model::{create, update};
use laravel::numeric::Decimal;
use laravel::pagination::Paginator;
use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::time::Timestamp;
use laravel::validation::Sometimes;

use crate::models::{Author, Book, BookPolicy, Genre};

const PER_PAGE: i64 = 15;
const MAX_PER_PAGE: i64 = 100;
const SORTABLE: &[&str] = &[
    "isbn",
    "author_id",
    "title",
    "pages",
    "weight",
    "price",
    "lent",
    "printed_at",
    "barcode",
    "created_at",
    "updated_at",
];

#[laravel::query]
pub struct BookIndex {
    #[default]
    pub filter: serde_json::Map<String, serde_json::Value>,
    pub sort: Option<String>,
    pub per_page: Option<i64>,
}

#[laravel::input(fills = Book)]
#[validate(anyone)]
pub struct StoreBook {
    #[validate(required, max_length(255), regex(r"^[0-9]{13}$"), unique(Book::isbn))]
    pub isbn: String,
    #[validate(required, exists(Author::id))]
    pub author_id: u64,
    #[validate(required, max_length(255))]
    pub title: String,
    #[validate(required, between(1, 5000))]
    pub pages: i64,
    #[validate(required)]
    pub weight: f64,
    #[validate(required, between(0, 100000000))]
    pub price: Decimal,
    #[validate(required)]
    pub lent: bool,
    #[validate(required)]
    pub printed_at: Timestamp,
    #[validate(required, unique(Book::barcode))]
    pub barcode: Uuid,
    #[validate(required, min_items(0))]
    pub details: serde_json::Value,
    #[fill(skip)]
    #[validate(bail, max_items(100), each(exists(Genre::code)))]
    pub genre_ids: Sometimes<Vec<i64>>,
    #[fill(skip)]
    #[validate(bail, max_items(100), each(exists(Genre::code)))]
    pub side_genre_ids: Sometimes<Vec<i64>>,
}

#[laravel::input(fills = Book)]
#[validate(anyone)]
pub struct UpdateBook {
    #[validate(required, exists(Author::id))]
    pub author_id: Sometimes<u64>,
    #[validate(required, max_length(255))]
    pub title: Sometimes<String>,
    #[validate(required, between(1, 5000))]
    pub pages: Sometimes<i64>,
    #[validate(required)]
    pub weight: Sometimes<f64>,
    #[validate(required, between(0, 100000000))]
    pub price: Sometimes<Decimal>,
    #[validate(required)]
    pub lent: Sometimes<bool>,
    #[validate(required)]
    pub printed_at: Sometimes<Timestamp>,
    #[validate(required, unique(Book::barcode, ignore = route("book")))]
    pub barcode: Sometimes<Uuid>,
    #[validate(required, min_items(0))]
    pub details: Sometimes<serde_json::Value>,
    #[fill(skip)]
    #[validate(bail, max_items(100), each(exists(Genre::code)))]
    pub genre_ids: Sometimes<Vec<i64>>,
    #[fill(skip)]
    #[validate(bail, max_items(100), each(exists(Genre::code)))]
    pub side_genre_ids: Sometimes<Vec<i64>>,
}

pub async fn index(Query(query): Query<BookIndex>) -> laravel::Result<Json<Paginator<Book>>> {
    laravel::abort_unless(BookPolicy::view_any(None), 403)?;

    let mut books = Book::query();

    for (name, value) in &query.filter {
        let Some(text) = value.as_str() else { continue };
        let condition = match name.as_str() {
            "isbn" => Some(Book::isbn.eq(text)),
            "author_id" => text.parse().ok().map(|value: i64| Book::author_id.eq(value)),
            "title" => Some(Book::title.eq(text)),
            "pages" => text.parse().ok().map(|value: i64| Book::pages.eq(value)),
            "weight" => text.parse().ok().map(|value: f64| Book::weight.eq(value)),
            "price" => text.parse().ok().map(|value: Decimal| Book::price.eq(value)),
            "lent" => match text {
                "1" | "true" => Some(Book::lent.eq(true)),
                "0" | "false" => Some(Book::lent.eq(false)),
                _ => None,
            },
            "printed_at" => text.parse().ok().map(|value: Timestamp| Book::printed_at.eq(value)),
            "barcode" => text.parse().ok().map(|value: Uuid| Book::barcode.eq(value)),
            _ => None,
        };
        books = books.filter(condition);
    }

    for token in query.sort.as_deref().unwrap_or_default().split(',') {
        let (name, descending) = match token.strip_prefix('-') {
            Some(name) => (name, true),
            None => (token, false),
        };
        if let Some(column) = SORTABLE.iter().find(|column| **column == name) {
            let column = col(column);
            books = books.order_by(if descending { column.desc() } else { column.asc() });
        }
    }

    let per_page = query.per_page.unwrap_or(PER_PAGE).clamp(1, MAX_PER_PAGE) as u64;
    let books = books.order_by(Book::isbn.desc()).paginate(per_page).await?;

    Ok(Json(books.with_query_string()))
}

pub async fn show(book: Book) -> laravel::Result<Json<Book>> {
    laravel::abort_unless(BookPolicy::view(None, &book), 403)?;

    Ok(Json(book))
}

pub async fn store(Valid(input): Valid<StoreBook>) -> laravel::Result<Created<Book>> {
    laravel::abort_unless(BookPolicy::create(None), 403)?;

    let book = db::transaction(async |_| {
        let book = create!(Book { ..&input }).await?;
        if let Some(ids) = input.genre_ids.present() {
            book.genres().sync(ids).await?;
        }
        if let Some(ids) = input.side_genre_ids.present() {
            book.side_genres().sync(ids).await?;
        }

        Ok(book)
    })
    .await?;

    Ok(Created(book))
}

pub async fn update(mut book: Book, Valid(input): Valid<UpdateBook>) -> laravel::Result<Json<Book>> {
    laravel::abort_unless(BookPolicy::update(None, &book), 403)?;

    db::transaction(async |_| {
        update!(book { ..&input }).await?;
        if let Some(ids) = input.genre_ids.present() {
            book.genres().sync(ids).await?;
        }
        if let Some(ids) = input.side_genre_ids.present() {
            book.side_genres().sync(ids).await?;
        }

        Ok(())
    })
    .await?;

    Ok(Json(book))
}

pub async fn destroy(book: Book) -> laravel::Result<NoContent> {
    laravel::abort_unless(BookPolicy::delete(None, &book), 403)?;

    book.delete().await?;

    Ok(NoContent)
}
