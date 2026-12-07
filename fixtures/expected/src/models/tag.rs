use laravel::auth::policy;
use laravel::model::{BelongsToMany, Faker, IntoCreate, create, factory, model};
use laravel::time::Timestamp;

use crate::models::{Post, User};

#[model(table = "tags")]
pub struct Tag {
    pub id: u64,
    pub name: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to_many]
    pub posts: BelongsToMany<Post>,
}

pub struct TagPolicy;

#[policy]
impl TagPolicy {
    pub fn view_any(_user: Option<&User>) -> bool {
        true
    }

    pub fn view(_user: Option<&User>, _tag: &Tag) -> bool {
        true
    }

    pub fn create(_user: Option<&User>) -> bool {
        true
    }

    pub fn update(_user: Option<&User>, _tag: &Tag) -> bool {
        true
    }

    pub fn delete(_user: Option<&User>, _tag: &Tag) -> bool {
        true
    }
}

#[factory(Tag)]
pub struct TagFactory;

impl TagFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Tag> {
        create!(Tag {
            name: fake.unique().word(),
        })
    }
}
