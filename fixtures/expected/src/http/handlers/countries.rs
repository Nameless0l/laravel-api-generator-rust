use laravel::db::col;
use laravel::http::{Created, NoContent};
use laravel::model::{create, update};
use laravel::pagination::Paginator;
use laravel::prelude::*;
use laravel::validation::Sometimes;

use crate::models::{Country, CountryPolicy};

const PER_PAGE: i64 = 15;
const MAX_PER_PAGE: i64 = 100;
const SORTABLE: &[&str] = &["code", "name", "created_at", "updated_at"];

#[laravel::query]
pub struct CountryIndex {
    #[default]
    pub filter: serde_json::Map<String, serde_json::Value>,
    pub sort: Option<String>,
    pub per_page: Option<i64>,
}

#[laravel::input(fills = Country)]
#[validate(anyone)]
pub struct StoreCountry {
    #[validate(required, max_length(255), unique(Country::code))]
    pub code: String,
    #[validate(required, max_length(255))]
    pub name: String,
}

#[laravel::input(fills = Country)]
#[validate(anyone)]
pub struct UpdateCountry {
    #[validate(required, max_length(255))]
    pub name: Sometimes<String>,
}

pub async fn index(Query(query): Query<CountryIndex>) -> laravel::Result<Json<Paginator<Country>>> {
    laravel::abort_unless(CountryPolicy::view_any(None), 403)?;

    let mut countries = Country::query();

    for (name, value) in &query.filter {
        let Some(text) = value.as_str() else { continue };
        let condition = match name.as_str() {
            "code" => Some(Country::code.eq(text)),
            "name" => Some(Country::name.eq(text)),
            _ => None,
        };
        countries = countries.filter(condition);
    }

    for token in query.sort.as_deref().unwrap_or_default().split(',') {
        let (name, descending) = match token.strip_prefix('-') {
            Some(name) => (name, true),
            None => (token, false),
        };
        if let Some(column) = SORTABLE.iter().find(|column| **column == name) {
            let column = col(column);
            countries = countries.order_by(if descending { column.desc() } else { column.asc() });
        }
    }

    let per_page = query.per_page.unwrap_or(PER_PAGE).clamp(1, MAX_PER_PAGE) as u64;
    let countries = countries.order_by(Country::code.desc()).paginate(per_page).await?;

    Ok(Json(countries.with_query_string()))
}

pub async fn show(country: Country) -> laravel::Result<Json<Country>> {
    laravel::abort_unless(CountryPolicy::view(None, &country), 403)?;

    Ok(Json(country))
}

pub async fn store(Valid(input): Valid<StoreCountry>) -> laravel::Result<Created<Country>> {
    laravel::abort_unless(CountryPolicy::create(None), 403)?;

    let country = create!(Country { ..input }).await?;

    Ok(Created(country))
}

pub async fn update(mut country: Country, Valid(input): Valid<UpdateCountry>) -> laravel::Result<Json<Country>> {
    laravel::abort_unless(CountryPolicy::update(None, &country), 403)?;

    update!(country { ..input }).await?;

    Ok(Json(country))
}

pub async fn destroy(country: Country) -> laravel::Result<NoContent> {
    laravel::abort_unless(CountryPolicy::delete(None, &country), 403)?;

    country.delete().await?;

    Ok(NoContent)
}
