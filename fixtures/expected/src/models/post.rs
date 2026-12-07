use laravel::auth::policy;
use laravel::model::{BelongsTo, BelongsToMany, Faker, IntoCreate, MorphMany, MorphOne, create, factory, model};
use laravel::numeric::Decimal;
use laravel::prelude::*;
use laravel::time::Timestamp;
use laravel::time::civil::Date;
use serde::{Deserialize, Serialize};

use crate::models::{Category, Comment, Image, Tag, User};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum PostStatus {
    Draft,
    Published,
}

#[model(table = "posts")]
pub struct Post {
    pub id: u64,
    pub category_id: u64,
    pub title: String,
    pub content: Option<String>,
    #[default]
    pub status: PostStatus,
    #[default]
    pub views: i32,
    pub price: Option<Decimal>,
    pub published_on: Option<Date>,
    pub meta: Option<serde_json::Value>,
    #[default]
    pub featured: bool,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to_many]
    pub tags: BelongsToMany<Tag>,
    #[morph_many(Comment::commentable)]
    pub comments: MorphMany<Comment>,
    #[morph_one(Image::imageable)]
    pub image: MorphOne<Option<Image>>,
    #[belongs_to]
    pub category: BelongsTo<Category>,
}

pub struct PostPolicy;

#[policy]
impl PostPolicy {
    pub fn view_any(_user: Option<&User>) -> bool {
        true
    }

    pub fn view(_user: Option<&User>, _post: &Post) -> bool {
        true
    }

    pub fn create(_user: Option<&User>) -> bool {
        true
    }

    pub fn update(_user: Option<&User>, _post: &Post) -> bool {
        true
    }

    pub fn delete(_user: Option<&User>, _post: &Post) -> bool {
        true
    }
}

#[factory(Post)]
pub struct PostFactory;

impl PostFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Post> {
        create!(Post {
            category: Category::factory(),
            title: fake.sentence(),
            content: fake.paragraph(),
            status: fake.pick(&[PostStatus::Draft, PostStatus::Published]),
            views: fake.number(1..=1000),
            price: fake.decimal(1..=999, 2),
            published_on: fake.past_date(365.days()),
            meta: serde_json::json!({}),
            featured: fake.boolean(50),
        })
    }
}
