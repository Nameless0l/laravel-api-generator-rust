use laravel::db::col;
use laravel::http::{Created, NoContent};
use laravel::model::{create, update};
use laravel::pagination::Paginator;
use laravel::prelude::*;
use laravel::validation::Sometimes;

use crate::models::{Video, VideoPolicy};

const PER_PAGE: i64 = 15;
const MAX_PER_PAGE: i64 = 100;
const SORTABLE: &[&str] = &["id", "title", "type", "created_at", "updated_at"];

#[laravel::query]
pub struct VideoIndex {
    #[default]
    pub filter: serde_json::Map<String, serde_json::Value>,
    pub sort: Option<String>,
    pub per_page: Option<i64>,
}

#[laravel::input(fills = Video)]
#[validate(anyone)]
pub struct StoreVideo {
    #[validate(required, max_length(255))]
    pub title: String,
    #[validate(max_length(255))]
    #[serde(rename = "type")]
    pub type_: Option<String>,
}

#[laravel::input(fills = Video)]
#[validate(anyone)]
pub struct UpdateVideo {
    #[validate(required, max_length(255))]
    pub title: Sometimes<String>,
    #[validate(max_length(255))]
    #[serde(rename = "type")]
    pub type_: Sometimes<Option<String>>,
}

pub async fn index(Query(query): Query<VideoIndex>) -> laravel::Result<Json<Paginator<Video>>> {
    laravel::abort_unless(VideoPolicy::view_any(None), 403)?;

    let mut videos = Video::query();

    for (name, value) in &query.filter {
        let Some(text) = value.as_str() else { continue };
        let condition = match name.as_str() {
            "id" => text.parse().ok().map(|value: i64| Video::id.eq(value)),
            "title" => Some(Video::title.eq(text)),
            "type" => Some(Video::type_.eq(text)),
            _ => None,
        };
        videos = videos.filter(condition);
    }

    for token in query.sort.as_deref().unwrap_or_default().split(',') {
        let (name, descending) = match token.strip_prefix('-') {
            Some(name) => (name, true),
            None => (token, false),
        };
        if let Some(column) = SORTABLE.iter().find(|column| **column == name) {
            let column = col(column);
            videos = videos.order_by(if descending { column.desc() } else { column.asc() });
        }
    }

    let per_page = query.per_page.unwrap_or(PER_PAGE).clamp(1, MAX_PER_PAGE) as u64;
    let videos = videos.order_by(Video::id.desc()).paginate(per_page).await?;

    Ok(Json(videos.with_query_string()))
}

pub async fn show(video: Video) -> laravel::Result<Json<Video>> {
    laravel::abort_unless(VideoPolicy::view(None, &video), 403)?;

    Ok(Json(video))
}

pub async fn store(Valid(input): Valid<StoreVideo>) -> laravel::Result<Created<Video>> {
    laravel::abort_unless(VideoPolicy::create(None), 403)?;

    let video = create!(Video { ..input }).await?;

    Ok(Created(video))
}

pub async fn update(mut video: Video, Valid(input): Valid<UpdateVideo>) -> laravel::Result<Json<Video>> {
    laravel::abort_unless(VideoPolicy::update(None, &video), 403)?;

    update!(video { ..input }).await?;

    Ok(Json(video))
}

pub async fn destroy(video: Video) -> laravel::Result<NoContent> {
    laravel::abort_unless(VideoPolicy::delete(None, &video), 403)?;

    video.delete().await?;

    Ok(NoContent)
}
