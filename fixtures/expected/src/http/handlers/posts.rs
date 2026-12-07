use laravel::db::{self, col};
use laravel::http::{Created, NoContent};
use laravel::model::{create, update};
use laravel::numeric::Decimal;
use laravel::pagination::Paginator;
use laravel::prelude::*;
use laravel::time::civil::Date;
use laravel::validation::Sometimes;

use crate::models::{Category, Post, PostPolicy, PostStatus, Tag};

const PER_PAGE: i64 = 15;
const MAX_PER_PAGE: i64 = 100;
const SORTABLE: &[&str] = &[
    "id",
    "category_id",
    "title",
    "content",
    "status",
    "views",
    "price",
    "published_on",
    "featured",
    "created_at",
    "updated_at",
];

#[laravel::query]
pub struct PostIndex {
    #[default]
    pub filter: serde_json::Map<String, serde_json::Value>,
    pub sort: Option<String>,
    pub per_page: Option<i64>,
}

#[laravel::input(fills = Post)]
#[validate(anyone)]
pub struct StorePost {
    #[validate(required, exists(Category::id))]
    pub category_id: u64,
    #[validate(required, max_length(255))]
    pub title: String,
    pub content: Option<String>,
    pub status: Sometimes<PostStatus>,
    #[validate(min_value(0))]
    pub views: Sometimes<i32>,
    #[validate(between(-999999.99, 999999.99))]
    pub price: Option<Decimal>,
    pub published_on: Option<Date>,
    #[validate(min_items(0))]
    pub meta: Option<serde_json::Value>,
    pub featured: Sometimes<bool>,
    #[fill(skip)]
    #[validate(bail, max_items(100), each(exists(Tag::id)))]
    pub tag_ids: Sometimes<Vec<u64>>,
}

#[laravel::input(fills = Post)]
#[validate(anyone)]
pub struct UpdatePost {
    #[validate(required, exists(Category::id))]
    pub category_id: Sometimes<u64>,
    #[validate(required, max_length(255))]
    pub title: Sometimes<String>,
    pub content: Sometimes<Option<String>>,
    pub status: Sometimes<PostStatus>,
    #[validate(min_value(0))]
    pub views: Sometimes<i32>,
    #[validate(between(-999999.99, 999999.99))]
    pub price: Sometimes<Option<Decimal>>,
    pub published_on: Sometimes<Option<Date>>,
    #[validate(min_items(0))]
    pub meta: Sometimes<Option<serde_json::Value>>,
    pub featured: Sometimes<bool>,
    #[fill(skip)]
    #[validate(bail, max_items(100), each(exists(Tag::id)))]
    pub tag_ids: Sometimes<Vec<u64>>,
}

pub async fn index(Query(query): Query<PostIndex>) -> laravel::Result<Json<Paginator<Post>>> {
    laravel::abort_unless(PostPolicy::view_any(None), 403)?;

    let mut posts = Post::query();

    for (name, value) in &query.filter {
        let Some(text) = value.as_str() else { continue };
        let condition = match name.as_str() {
            "id" => text.parse().ok().map(|value: i64| Post::id.eq(value)),
            "category_id" => text.parse().ok().map(|value: i64| Post::category_id.eq(value)),
            "title" => Some(Post::title.eq(text)),
            "content" => Some(Post::content.eq(text)),
            "status" => serde_json::from_value(value.clone())
                .ok()
                .map(|value: PostStatus| Post::status.eq(value)),
            "views" => text.parse().ok().map(|value: i32| Post::views.eq(value)),
            "price" => text.parse().ok().map(|value: Decimal| Post::price.eq(value)),
            "published_on" => text.parse().ok().map(|value: Date| Post::published_on.eq(value)),
            "featured" => match text {
                "1" | "true" => Some(Post::featured.eq(true)),
                "0" | "false" => Some(Post::featured.eq(false)),
                _ => None,
            },
            _ => None,
        };
        posts = posts.filter(condition);
    }

    for token in query.sort.as_deref().unwrap_or_default().split(',') {
        let (name, descending) = match token.strip_prefix('-') {
            Some(name) => (name, true),
            None => (token, false),
        };
        if let Some(column) = SORTABLE.iter().find(|column| **column == name) {
            let column = col(column);
            posts = posts.order_by(if descending { column.desc() } else { column.asc() });
        }
    }

    let per_page = query.per_page.unwrap_or(PER_PAGE).clamp(1, MAX_PER_PAGE) as u64;
    let posts = posts.order_by(Post::id.desc()).paginate(per_page).await?;

    Ok(Json(posts.with_query_string()))
}

pub async fn show(post: Post) -> laravel::Result<Json<Post>> {
    laravel::abort_unless(PostPolicy::view(None, &post), 403)?;

    Ok(Json(post))
}

pub async fn store(Valid(input): Valid<StorePost>) -> laravel::Result<Created<Post>> {
    laravel::abort_unless(PostPolicy::create(None), 403)?;

    let post = db::transaction(async |_| {
        let post = create!(Post { ..&input }).await?;
        if let Some(ids) = input.tag_ids.present() {
            post.tags().sync(ids).await?;
        }

        Ok(post)
    })
    .await?;

    Ok(Created(post))
}

pub async fn update(mut post: Post, Valid(input): Valid<UpdatePost>) -> laravel::Result<Json<Post>> {
    laravel::abort_unless(PostPolicy::update(None, &post), 403)?;

    db::transaction(async |_| {
        update!(post { ..&input }).await?;
        if let Some(ids) = input.tag_ids.present() {
            post.tags().sync(ids).await?;
        }

        Ok(())
    })
    .await?;

    Ok(Json(post))
}

pub async fn destroy(post: Post) -> laravel::Result<NoContent> {
    laravel::abort_unless(PostPolicy::delete(None, &post), 403)?;

    post.delete().await?;

    Ok(NoContent)
}
