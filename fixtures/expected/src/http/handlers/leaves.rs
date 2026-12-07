use laravel::db::col;
use laravel::http::{Created, NoContent};
use laravel::model::{create, update};
use laravel::pagination::Paginator;
use laravel::prelude::*;
use laravel::validation::Sometimes;

use crate::models::{Leave, LeavePolicy};

const PER_PAGE: i64 = 15;
const MAX_PER_PAGE: i64 = 100;
const SORTABLE: &[&str] = &["id", "reason", "created_at", "updated_at"];

#[laravel::query]
pub struct LeaveIndex {
    #[default]
    pub filter: serde_json::Map<String, serde_json::Value>,
    pub sort: Option<String>,
    pub per_page: Option<i64>,
}

#[laravel::input(fills = Leave)]
#[validate(anyone)]
pub struct StoreLeave {
    #[validate(required, max_length(255), one_of("holiday", "training"))]
    pub reason: String,
}

#[laravel::input(fills = Leave)]
#[validate(anyone)]
pub struct UpdateLeave {
    #[validate(required, max_length(255), one_of("holiday", "training"))]
    pub reason: Sometimes<String>,
}

pub async fn index(Query(query): Query<LeaveIndex>) -> laravel::Result<Json<Paginator<Leave>>> {
    laravel::abort_unless(LeavePolicy::view_any(None), 403)?;

    let mut leaves = Leave::query();

    for (name, value) in &query.filter {
        let Some(text) = value.as_str() else { continue };
        let condition = match name.as_str() {
            "id" => text.parse().ok().map(|value: i64| Leave::id.eq(value)),
            "reason" => Some(Leave::reason.eq(text)),
            _ => None,
        };
        leaves = leaves.filter(condition);
    }

    for token in query.sort.as_deref().unwrap_or_default().split(',') {
        let (name, descending) = match token.strip_prefix('-') {
            Some(name) => (name, true),
            None => (token, false),
        };
        if let Some(column) = SORTABLE.iter().find(|column| **column == name) {
            let column = col(column);
            leaves = leaves.order_by(if descending { column.desc() } else { column.asc() });
        }
    }

    let per_page = query.per_page.unwrap_or(PER_PAGE).clamp(1, MAX_PER_PAGE) as u64;
    let leaves = leaves.order_by(Leave::id.desc()).paginate(per_page).await?;

    Ok(Json(leaves.with_query_string()))
}

pub async fn show(leave: Leave) -> laravel::Result<Json<Leave>> {
    laravel::abort_unless(LeavePolicy::view(None, &leave), 403)?;

    Ok(Json(leave))
}

pub async fn store(Valid(input): Valid<StoreLeave>) -> laravel::Result<Created<Leave>> {
    laravel::abort_unless(LeavePolicy::create(None), 403)?;

    let leave = create!(Leave { ..input }).await?;

    Ok(Created(leave))
}

pub async fn update(mut leave: Leave, Valid(input): Valid<UpdateLeave>) -> laravel::Result<Json<Leave>> {
    laravel::abort_unless(LeavePolicy::update(None, &leave), 403)?;

    update!(leave { ..input }).await?;

    Ok(Json(leave))
}

pub async fn destroy(leave: Leave) -> laravel::Result<NoContent> {
    laravel::abort_unless(LeavePolicy::delete(None, &leave), 403)?;

    leave.delete().await?;

    Ok(NoContent)
}
