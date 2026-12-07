use laravel::db::col;
use laravel::http::{Created, NoContent};
use laravel::model::{create, update};
use laravel::pagination::Paginator;
use laravel::prelude::*;
use laravel::validation::Sometimes;

use crate::models::{Author, Profile, ProfilePolicy};

const PER_PAGE: i64 = 15;
const MAX_PER_PAGE: i64 = 100;
const SORTABLE: &[&str] = &["id", "author_id", "bio", "website", "created_at", "updated_at"];

#[laravel::query]
pub struct ProfileIndex {
    #[default]
    pub filter: serde_json::Map<String, serde_json::Value>,
    pub sort: Option<String>,
    pub per_page: Option<i64>,
}

#[laravel::input(fills = Profile)]
#[validate(anyone)]
pub struct StoreProfile {
    #[validate(required, exists(Author::id))]
    pub author_id: u64,
    pub bio: Option<String>,
    #[validate(max_length(255), url)]
    pub website: Option<String>,
}

#[laravel::input(fills = Profile)]
#[validate(anyone)]
pub struct UpdateProfile {
    #[validate(required, exists(Author::id))]
    pub author_id: Sometimes<u64>,
    pub bio: Sometimes<Option<String>>,
    #[validate(max_length(255), url)]
    pub website: Sometimes<Option<String>>,
}

pub async fn index(Query(query): Query<ProfileIndex>) -> laravel::Result<Json<Paginator<Profile>>> {
    laravel::abort_unless(ProfilePolicy::view_any(None), 403)?;

    let mut profiles = Profile::query();

    for (name, value) in &query.filter {
        let Some(text) = value.as_str() else { continue };
        let condition = match name.as_str() {
            "id" => text.parse().ok().map(|value: i64| Profile::id.eq(value)),
            "author_id" => text.parse().ok().map(|value: i64| Profile::author_id.eq(value)),
            "bio" => Some(Profile::bio.eq(text)),
            "website" => Some(Profile::website.eq(text)),
            _ => None,
        };
        profiles = profiles.filter(condition);
    }

    for token in query.sort.as_deref().unwrap_or_default().split(',') {
        let (name, descending) = match token.strip_prefix('-') {
            Some(name) => (name, true),
            None => (token, false),
        };
        if let Some(column) = SORTABLE.iter().find(|column| **column == name) {
            let column = col(column);
            profiles = profiles.order_by(if descending { column.desc() } else { column.asc() });
        }
    }

    let per_page = query.per_page.unwrap_or(PER_PAGE).clamp(1, MAX_PER_PAGE) as u64;
    let profiles = profiles.order_by(Profile::id.desc()).paginate(per_page).await?;

    Ok(Json(profiles.with_query_string()))
}

pub async fn show(profile: Profile) -> laravel::Result<Json<Profile>> {
    laravel::abort_unless(ProfilePolicy::view(None, &profile), 403)?;

    Ok(Json(profile))
}

pub async fn store(Valid(input): Valid<StoreProfile>) -> laravel::Result<Created<Profile>> {
    laravel::abort_unless(ProfilePolicy::create(None), 403)?;

    let profile = create!(Profile { ..input }).await?;

    Ok(Created(profile))
}

pub async fn update(mut profile: Profile, Valid(input): Valid<UpdateProfile>) -> laravel::Result<Json<Profile>> {
    laravel::abort_unless(ProfilePolicy::update(None, &profile), 403)?;

    update!(profile { ..input }).await?;

    Ok(Json(profile))
}

pub async fn destroy(profile: Profile) -> laravel::Result<NoContent> {
    laravel::abort_unless(ProfilePolicy::delete(None, &profile), 403)?;

    profile.delete().await?;

    Ok(NoContent)
}
