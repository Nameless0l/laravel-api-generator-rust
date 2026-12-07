use laravel::auth::policy;
use laravel::model::{Faker, IntoCreate, MorphMany, create, factory, model};
use laravel::time::Timestamp;

use crate::models::{Comment, User};

#[model(table = "videos")]
pub struct Video {
    pub id: u64,
    pub title: String,
    #[column("type")]
    #[serde(rename = "type")]
    pub type_: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[morph_many(Comment::commentable)]
    pub comments: MorphMany<Comment>,
}

pub struct VideoPolicy;

#[policy]
impl VideoPolicy {
    pub fn view_any(_user: Option<&User>) -> bool {
        true
    }

    pub fn view(_user: Option<&User>, _video: &Video) -> bool {
        true
    }

    pub fn create(_user: Option<&User>) -> bool {
        true
    }

    pub fn update(_user: Option<&User>, _video: &Video) -> bool {
        true
    }

    pub fn delete(_user: Option<&User>, _video: &Video) -> bool {
        true
    }
}

#[factory(Video)]
pub struct VideoFactory;

impl VideoFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Video> {
        create!(Video {
            title: fake.sentence(),
            type_: fake.word(),
        })
    }
}
