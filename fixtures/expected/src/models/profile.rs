use laravel::auth::policy;
use laravel::model::{BelongsTo, Faker, IntoCreate, create, factory, model};
use laravel::time::Timestamp;

use crate::models::{Author, User};

#[model(table = "profiles")]
pub struct Profile {
    pub id: u64,
    pub author_id: u64,
    pub bio: Option<String>,
    pub website: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub author: BelongsTo<Author>,
}

pub struct ProfilePolicy;

#[policy]
impl ProfilePolicy {
    pub fn view_any(_user: Option<&User>) -> bool {
        true
    }

    pub fn view(_user: Option<&User>, _profile: &Profile) -> bool {
        true
    }

    pub fn create(_user: Option<&User>) -> bool {
        true
    }

    pub fn update(_user: Option<&User>, _profile: &Profile) -> bool {
        true
    }

    pub fn delete(_user: Option<&User>, _profile: &Profile) -> bool {
        true
    }
}

#[factory(Profile)]
pub struct ProfileFactory;

impl ProfileFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Profile> {
        create!(Profile {
            author: Author::factory(),
            bio: fake.paragraph(),
            website: fake.url(),
        })
    }
}
