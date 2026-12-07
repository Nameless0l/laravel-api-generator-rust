use laravel::auth::policy;
use laravel::model::{BelongsTo, BelongsToMany, Faker, HasMany, IntoCreate, create, factory, model};
use laravel::time::Timestamp;

use crate::models::{Book, User};

#[model(table = "genres")]
pub struct Genre {
    #[key]
    pub code: i64,
    pub parent_code: Option<i64>,
    pub label: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to(foreign_key = "parent_code")]
    pub parent: BelongsTo<Option<Genre>>,
    #[belongs_to_many(foreign_join_key = "genre_code", related_join_key = "book_isbn")]
    pub books: BelongsToMany<Book>,
    #[has_many(foreign_key = "parent_code")]
    pub genres: HasMany<Genre>,
}

pub struct GenrePolicy;

#[policy]
impl GenrePolicy {
    pub fn view_any(_user: Option<&User>) -> bool {
        true
    }

    pub fn view(_user: Option<&User>, _genre: &Genre) -> bool {
        true
    }

    pub fn create(_user: Option<&User>) -> bool {
        true
    }

    pub fn update(_user: Option<&User>, _genre: &Genre) -> bool {
        true
    }

    pub fn delete(_user: Option<&User>, _genre: &Genre) -> bool {
        true
    }
}

#[factory(Genre)]
pub struct GenreFactory;

impl GenreFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Genre> {
        create!(Genre {
            label: fake.unique().word(),
        })
    }
}
