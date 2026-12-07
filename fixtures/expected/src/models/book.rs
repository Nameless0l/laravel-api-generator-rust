use laravel::auth::policy;
use laravel::model::{BelongsTo, BelongsToMany, Faker, HasMany, IntoCreate, MorphOne, create, factory, model};
use laravel::numeric::Decimal;
use laravel::str::Uuid;
use laravel::time::{Timestamp, ToSpan};

use crate::models::{Author, Genre, Loan, Note, User};

#[model(table = "books")]
pub struct Book {
    #[key]
    pub isbn: String,
    pub author_id: u64,
    pub title: String,
    pub pages: i64,
    pub weight: f64,
    pub price: Decimal,
    pub lent: bool,
    pub printed_at: Timestamp,
    pub barcode: Uuid,
    pub details: serde_json::Value,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub author: BelongsTo<Author>,
    #[belongs_to_many(foreign_join_key = "book_isbn", related_join_key = "genre_code")]
    pub genres: BelongsToMany<Genre>,
    #[belongs_to_many(
        table = "book_side_genre",
        foreign_join_key = "book_isbn",
        related_join_key = "genre_code"
    )]
    pub side_genres: BelongsToMany<Genre>,
    #[morph_one(Note::source)]
    pub cover: MorphOne<Option<Note>>,
    #[has_many(foreign_key = "favorite_book_isbn")]
    pub authors: HasMany<Author>,
    #[has_many(foreign_key = "book_isbn")]
    pub loans: HasMany<Loan>,
}

pub struct BookPolicy;

#[policy]
impl BookPolicy {
    pub fn view_any(_user: Option<&User>) -> bool {
        true
    }

    pub fn view(_user: Option<&User>, _book: &Book) -> bool {
        true
    }

    pub fn create(_user: Option<&User>) -> bool {
        true
    }

    pub fn update(_user: Option<&User>, _book: &Book) -> bool {
        true
    }

    pub fn delete(_user: Option<&User>, _book: &Book) -> bool {
        true
    }
}

#[factory(Book)]
pub struct BookFactory;

impl BookFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Book> {
        create!(Book {
            isbn: fake.unique().alphanumeric(10).to_lowercase(),
            author: Author::factory(),
            title: fake.sentence(),
            pages: fake.number(1..=1000),
            weight: fake.float(0.0..=1000.0),
            price: fake.decimal(1..=999, 2),
            lent: fake.boolean(50),
            printed_at: fake.past(30.days()),
            barcode: fake.uuid(),
            details: serde_json::json!({}),
        })
    }
}
