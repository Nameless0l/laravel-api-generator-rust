use laravel::db::col;
use laravel::http::{Created, NoContent};
use laravel::model::{create, update};
use laravel::pagination::Paginator;
use laravel::prelude::*;
use laravel::validation::Sometimes;

use crate::models::{APIKey, APIKeyPolicy};

const PER_PAGE: i64 = 15;
const MAX_PER_PAGE: i64 = 100;
const SORTABLE: &[&str] = &["id", "secret", "revoked", "created_at", "updated_at"];

#[laravel::query]
pub struct APIKeyIndex {
    #[default]
    pub filter: serde_json::Map<String, serde_json::Value>,
    pub sort: Option<String>,
    pub per_page: Option<i64>,
}

#[laravel::input(fills = APIKey)]
#[validate(anyone)]
pub struct StoreAPIKey {
    #[validate(required, min_length(32), max_length(32), confirmed)]
    pub secret: String,
    pub revoked: Sometimes<bool>,
}

#[laravel::input(fills = APIKey)]
#[validate(anyone)]
pub struct UpdateAPIKey {
    #[validate(required, min_length(32), max_length(32), confirmed)]
    pub secret: Sometimes<String>,
    pub revoked: Sometimes<bool>,
}

pub async fn index(Query(query): Query<APIKeyIndex>) -> laravel::Result<Json<Paginator<APIKey>>> {
    laravel::abort_unless(APIKeyPolicy::view_any(None), 403)?;

    let mut a_p_i_keys = APIKey::query();

    for (name, value) in &query.filter {
        let Some(text) = value.as_str() else { continue };
        let condition = match name.as_str() {
            "id" => text.parse().ok().map(|value: i64| APIKey::id.eq(value)),
            "secret" => Some(APIKey::secret.eq(text)),
            "revoked" => match text {
                "1" | "true" => Some(APIKey::revoked.eq(true)),
                "0" | "false" => Some(APIKey::revoked.eq(false)),
                _ => None,
            },
            _ => None,
        };
        a_p_i_keys = a_p_i_keys.filter(condition);
    }

    for token in query.sort.as_deref().unwrap_or_default().split(',') {
        let (name, descending) = match token.strip_prefix('-') {
            Some(name) => (name, true),
            None => (token, false),
        };
        if let Some(column) = SORTABLE.iter().find(|column| **column == name) {
            let column = col(column);
            a_p_i_keys = a_p_i_keys.order_by(if descending { column.desc() } else { column.asc() });
        }
    }

    let per_page = query.per_page.unwrap_or(PER_PAGE).clamp(1, MAX_PER_PAGE) as u64;
    let a_p_i_keys = a_p_i_keys.order_by(APIKey::id.desc()).paginate(per_page).await?;

    Ok(Json(a_p_i_keys.with_query_string()))
}

pub async fn show(a_p_i_key: APIKey) -> laravel::Result<Json<APIKey>> {
    laravel::abort_unless(APIKeyPolicy::view(None, &a_p_i_key), 403)?;

    Ok(Json(a_p_i_key))
}

pub async fn store(Valid(input): Valid<StoreAPIKey>) -> laravel::Result<Created<APIKey>> {
    laravel::abort_unless(APIKeyPolicy::create(None), 403)?;

    let a_p_i_key = create!(APIKey { ..input }).await?;

    Ok(Created(a_p_i_key))
}

pub async fn update(mut a_p_i_key: APIKey, Valid(input): Valid<UpdateAPIKey>) -> laravel::Result<Json<APIKey>> {
    laravel::abort_unless(APIKeyPolicy::update(None, &a_p_i_key), 403)?;

    update!(a_p_i_key { ..input }).await?;

    Ok(Json(a_p_i_key))
}

pub async fn destroy(a_p_i_key: APIKey) -> laravel::Result<NoContent> {
    laravel::abort_unless(APIKeyPolicy::delete(None, &a_p_i_key), 403)?;

    a_p_i_key.delete().await?;

    Ok(NoContent)
}
