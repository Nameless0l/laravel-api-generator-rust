use laravel::db::col;
use laravel::http::{Created, NoContent};
use laravel::model::{create, update};
use laravel::pagination::Paginator;
use laravel::prelude::*;
use laravel::validation::Sometimes;

use crate::models::{Category, CategoryPolicy};

const PER_PAGE: i64 = 15;
const MAX_PER_PAGE: i64 = 100;
const SORTABLE: &[&str] = &["id", "name", "created_at", "updated_at"];

#[laravel::query]
pub struct CategoryIndex {
    #[default]
    pub filter: serde_json::Map<String, serde_json::Value>,
    pub sort: Option<String>,
    pub per_page: Option<i64>,
}

#[laravel::input(fills = Category)]
#[validate(anyone)]
pub struct StoreCategory {
    #[validate(required, max_length(255), unique(Category::name))]
    pub name: String,
}

#[laravel::input(fills = Category)]
#[validate(anyone)]
pub struct UpdateCategory {
    #[validate(required, max_length(255), unique(Category::name, ignore = route("category")))]
    pub name: Sometimes<String>,
}

pub async fn index(Query(query): Query<CategoryIndex>) -> laravel::Result<Json<Paginator<Category>>> {
    laravel::abort_unless(CategoryPolicy::view_any(None), 403)?;

    let mut categories = Category::query();

    for (name, value) in &query.filter {
        let Some(text) = value.as_str() else { continue };
        let condition = match name.as_str() {
            "id" => text.parse().ok().map(|value: i64| Category::id.eq(value)),
            "name" => Some(Category::name.eq(text)),
            _ => None,
        };
        categories = categories.filter(condition);
    }

    for token in query.sort.as_deref().unwrap_or_default().split(',') {
        let (name, descending) = match token.strip_prefix('-') {
            Some(name) => (name, true),
            None => (token, false),
        };
        if let Some(column) = SORTABLE.iter().find(|column| **column == name) {
            let column = col(column);
            categories = categories.order_by(if descending { column.desc() } else { column.asc() });
        }
    }

    let per_page = query.per_page.unwrap_or(PER_PAGE).clamp(1, MAX_PER_PAGE) as u64;
    let categories = categories.order_by(Category::id.desc()).paginate(per_page).await?;

    Ok(Json(categories.with_query_string()))
}

pub async fn show(category: Category) -> laravel::Result<Json<Category>> {
    laravel::abort_unless(CategoryPolicy::view(None, &category), 403)?;

    Ok(Json(category))
}

pub async fn store(Valid(input): Valid<StoreCategory>) -> laravel::Result<Created<Category>> {
    laravel::abort_unless(CategoryPolicy::create(None), 403)?;

    let category = create!(Category { ..input }).await?;

    Ok(Created(category))
}

pub async fn update(mut category: Category, Valid(input): Valid<UpdateCategory>) -> laravel::Result<Json<Category>> {
    laravel::abort_unless(CategoryPolicy::update(None, &category), 403)?;

    update!(category { ..input }).await?;

    Ok(Json(category))
}

pub async fn destroy(category: Category) -> laravel::Result<NoContent> {
    laravel::abort_unless(CategoryPolicy::delete(None, &category), 403)?;

    category.delete().await?;

    Ok(NoContent)
}
