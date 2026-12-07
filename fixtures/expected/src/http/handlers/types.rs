use laravel::db::col;
use laravel::http::{Created, NoContent};
use laravel::model::{create, update};
use laravel::pagination::Paginator;
use laravel::prelude::*;
use laravel::validation::Sometimes;

use crate::models::{Type, TypePolicy};

const PER_PAGE: i64 = 15;
const MAX_PER_PAGE: i64 = 100;
const SORTABLE: &[&str] = &["number", "query", "created_at", "updated_at"];

#[laravel::query]
pub struct TypeIndex {
    #[default]
    pub filter: serde_json::Map<String, serde_json::Value>,
    pub sort: Option<String>,
    pub per_page: Option<i64>,
}

#[laravel::input(fills = Type)]
#[validate(anyone)]
pub struct StoreType {
    #[validate(max_length(255))]
    #[serde(rename = "query")]
    pub query_: Option<String>,
}

#[laravel::input(fills = Type)]
#[validate(anyone)]
pub struct UpdateType {
    #[validate(max_length(255))]
    #[serde(rename = "query")]
    pub query_: Sometimes<Option<String>>,
}

pub async fn index(Query(query): Query<TypeIndex>) -> laravel::Result<Json<Paginator<Type>>> {
    laravel::abort_unless(TypePolicy::view_any(None), 403)?;

    let mut types = Type::query();

    for (name, value) in &query.filter {
        let Some(text) = value.as_str() else { continue };
        let condition = match name.as_str() {
            "number" => text.parse().ok().map(|value: i32| Type::number.eq(value)),
            "query" => Some(Type::query_.eq(text)),
            _ => None,
        };
        types = types.filter(condition);
    }

    for token in query.sort.as_deref().unwrap_or_default().split(',') {
        let (name, descending) = match token.strip_prefix('-') {
            Some(name) => (name, true),
            None => (token, false),
        };
        if let Some(column) = SORTABLE.iter().find(|column| **column == name) {
            let column = col(column);
            types = types.order_by(if descending { column.desc() } else { column.asc() });
        }
    }

    let per_page = query.per_page.unwrap_or(PER_PAGE).clamp(1, MAX_PER_PAGE) as u64;
    let types = types.order_by(Type::number.desc()).paginate(per_page).await?;

    Ok(Json(types.with_query_string()))
}

pub async fn show(type_: Type) -> laravel::Result<Json<Type>> {
    laravel::abort_unless(TypePolicy::view(None, &type_), 403)?;

    Ok(Json(type_))
}

pub async fn store(Valid(input): Valid<StoreType>) -> laravel::Result<Created<Type>> {
    laravel::abort_unless(TypePolicy::create(None), 403)?;

    let type_ = create!(Type { ..input }).await?;

    Ok(Created(type_))
}

pub async fn update(mut type_: Type, Valid(input): Valid<UpdateType>) -> laravel::Result<Json<Type>> {
    laravel::abort_unless(TypePolicy::update(None, &type_), 403)?;

    update!(type_ { ..input }).await?;

    Ok(Json(type_))
}

pub async fn destroy(type_: Type) -> laravel::Result<NoContent> {
    laravel::abort_unless(TypePolicy::delete(None, &type_), 403)?;

    type_.delete().await?;

    Ok(NoContent)
}
