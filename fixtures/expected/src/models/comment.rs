use laravel::auth::policy;
use laravel::model::{Faker, IntoCreate, MorphTo, MorphType, create, factory, model, morph};
use laravel::time::Timestamp;

use crate::models::{Post, User, Video};

#[morph]
#[allow(clippy::large_enum_variant)]
pub enum Commentable {
    Post(Post),
    Video(Video),
}

#[model(table = "comments")]
pub struct Comment {
    pub id: u64,
    pub body: String,
    pub commentable_type: Option<MorphType<Commentable>>,
    pub commentable_id: Option<u64>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[morph_to]
    pub commentable: MorphTo<Option<Commentable>>,
}

pub struct CommentPolicy;

#[policy]
impl CommentPolicy {
    pub fn view_any(_user: Option<&User>) -> bool {
        true
    }

    pub fn view(_user: Option<&User>, _comment: &Comment) -> bool {
        true
    }

    pub fn create(_user: Option<&User>) -> bool {
        true
    }

    pub fn update(_user: Option<&User>, _comment: &Comment) -> bool {
        true
    }

    pub fn delete(_user: Option<&User>, _comment: &Comment) -> bool {
        true
    }
}

#[factory(Comment)]
pub struct CommentFactory;

impl CommentFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Comment> {
        create!(Comment {
            body: fake.paragraph(),
            commentable: Post::factory(),
        })
    }
}
