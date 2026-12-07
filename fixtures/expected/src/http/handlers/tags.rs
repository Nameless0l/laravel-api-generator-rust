use laravel::db::{self, col};
use laravel::http::{Created, NoContent};
use laravel::model::{create, update};
use laravel::pagination::Paginator;
use laravel::prelude::*;
use laravel::validation::Sometimes;

use crate::models::{Post, Tag, TagPolicy};

const PER_PAGE: i64 = 15;
const MAX_PER_PAGE: i64 = 100;
const SORTABLE: &[&str] = &["id", "name", "created_at", "updated_at"];

#[laravel::query]
pub struct TagIndex {
    #[default]
    pub filter: serde_json::Map<String, serde_json::Value>,
    pub sort: Option<String>,
    pub per_page: Option<i64>,
}

#[laravel::input(fills = Tag)]
#[validate(anyone)]
pub struct StoreTag {
    #[validate(required, max_length(255), unique(Tag::name))]
    pub name: String,
    #[fill(skip)]
    #[validate(bail, max_items(100), each(exists(Post::id)))]
    pub post_ids: Sometimes<Vec<u64>>,
}

#[laravel::input(fills = Tag)]
#[validate(anyone)]
pub struct UpdateTag {
    #[validate(required, max_length(255), unique(Tag::name, ignore = route("tag")))]
    pub name: Sometimes<String>,
    #[fill(skip)]
    #[validate(bail, max_items(100), each(exists(Post::id)))]
    pub post_ids: Sometimes<Vec<u64>>,
}

pub async fn index(Query(query): Query<TagIndex>) -> laravel::Result<Json<Paginator<Tag>>> {
    laravel::abort_unless(TagPolicy::view_any(None), 403)?;

    let mut tags = Tag::query();

    for (name, value) in &query.filter {
        let Some(text) = value.as_str() else { continue };
        let condition = match name.as_str() {
            "id" => text.parse().ok().map(|value: i64| Tag::id.eq(value)),
            "name" => Some(Tag::name.eq(text)),
            _ => None,
        };
        tags = tags.filter(condition);
    }

    for token in query.sort.as_deref().unwrap_or_default().split(',') {
        let (name, descending) = match token.strip_prefix('-') {
            Some(name) => (name, true),
            None => (token, false),
        };
        if let Some(column) = SORTABLE.iter().find(|column| **column == name) {
            let column = col(column);
            tags = tags.order_by(if descending { column.desc() } else { column.asc() });
        }
    }

    let per_page = query.per_page.unwrap_or(PER_PAGE).clamp(1, MAX_PER_PAGE) as u64;
    let tags = tags.order_by(Tag::id.desc()).paginate(per_page).await?;

    Ok(Json(tags.with_query_string()))
}

pub async fn show(tag: Tag) -> laravel::Result<Json<Tag>> {
    laravel::abort_unless(TagPolicy::view(None, &tag), 403)?;

    Ok(Json(tag))
}

pub async fn store(Valid(input): Valid<StoreTag>) -> laravel::Result<Created<Tag>> {
    laravel::abort_unless(TagPolicy::create(None), 403)?;

    let tag = db::transaction(async |_| {
        let tag = create!(Tag { ..&input }).await?;
        if let Some(ids) = input.post_ids.present() {
            tag.posts().sync(ids).await?;
        }

        Ok(tag)
    })
    .await?;

    Ok(Created(tag))
}

pub async fn update(mut tag: Tag, Valid(input): Valid<UpdateTag>) -> laravel::Result<Json<Tag>> {
    laravel::abort_unless(TagPolicy::update(None, &tag), 403)?;

    db::transaction(async |_| {
        update!(tag { ..&input }).await?;
        if let Some(ids) = input.post_ids.present() {
            tag.posts().sync(ids).await?;
        }

        Ok(())
    })
    .await?;

    Ok(Json(tag))
}

pub async fn destroy(tag: Tag) -> laravel::Result<NoContent> {
    laravel::abort_unless(TagPolicy::delete(None, &tag), 403)?;

    tag.delete().await?;

    Ok(NoContent)
}
