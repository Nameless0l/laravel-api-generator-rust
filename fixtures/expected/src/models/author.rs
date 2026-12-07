use laravel::auth::policy;
use laravel::model::{BelongsTo, Faker, HasMany, HasOne, IntoCreate, create, factory, model};
use laravel::time::civil::Date;
use laravel::time::{Timestamp, ToSpan};

use crate::models::{Book, Profile, User};

#[model(table = "authors")]
pub struct Author {
    pub id: u64,
    pub favorite_book_isbn: Option<String>,
    #[column("fullName")]
    #[serde(rename = "fullName")]
    pub full_name: String,
    pub email: String,
    pub born_on: Date,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[has_one]
    pub profile: HasOne<Option<Profile>>,
    #[belongs_to(foreign_key = "favorite_book_isbn")]
    pub favorite_book: BelongsTo<Option<Book>>,
    #[has_many]
    pub books: HasMany<Book>,
}

pub struct AuthorPolicy;

#[policy]
impl AuthorPolicy {
    pub fn view_any(_user: Option<&User>) -> bool {
        true
    }

    pub fn view(_user: Option<&User>, _author: &Author) -> bool {
        true
    }

    pub fn create(_user: Option<&User>) -> bool {
        true
    }

    pub fn update(_user: Option<&User>, _author: &Author) -> bool {
        true
    }

    pub fn delete(_user: Option<&User>, _author: &Author) -> bool {
        true
    }
}

#[factory(Author)]
pub struct AuthorFactory;

impl AuthorFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Author> {
        create!(Author {
            full_name: fake.name(),
            email: fake.unique().email(),
            born_on: fake.past_date(365.days()),
        })
    }
}
