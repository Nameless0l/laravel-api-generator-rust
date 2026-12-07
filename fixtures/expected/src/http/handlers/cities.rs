use laravel::db::col;
use laravel::http::{Created, NoContent};
use laravel::model::{create, update};
use laravel::pagination::Paginator;
use laravel::prelude::*;
use laravel::validation::Sometimes;

use crate::models::{City, CityPolicy, Country};

const PER_PAGE: i64 = 15;
const MAX_PER_PAGE: i64 = 100;
const SORTABLE: &[&str] = &["id", "country_code", "name", "created_at", "updated_at"];

#[laravel::query]
pub struct CityIndex {
    #[default]
    pub filter: serde_json::Map<String, serde_json::Value>,
    pub sort: Option<String>,
    pub per_page: Option<i64>,
}

#[laravel::input(fills = City)]
#[validate(anyone)]
pub struct StoreCity {
    #[validate(required, exists(Country::code))]
    pub country_code: String,
    #[validate(required, max_length(255))]
    pub name: String,
}

#[laravel::input(fills = City)]
#[validate(anyone)]
pub struct UpdateCity {
    #[validate(required, exists(Country::code))]
    pub country_code: Sometimes<String>,
    #[validate(required, max_length(255))]
    pub name: Sometimes<String>,
}

pub async fn index(Query(query): Query<CityIndex>) -> laravel::Result<Json<Paginator<City>>> {
    laravel::abort_unless(CityPolicy::view_any(None), 403)?;

    let mut cities = City::query();

    for (name, value) in &query.filter {
        let Some(text) = value.as_str() else { continue };
        let condition = match name.as_str() {
            "id" => text.parse().ok().map(|value: i64| City::id.eq(value)),
            "country_code" => Some(City::country_code.eq(text)),
            "name" => Some(City::name.eq(text)),
            _ => None,
        };
        cities = cities.filter(condition);
    }

    for token in query.sort.as_deref().unwrap_or_default().split(',') {
        let (name, descending) = match token.strip_prefix('-') {
            Some(name) => (name, true),
            None => (token, false),
        };
        if let Some(column) = SORTABLE.iter().find(|column| **column == name) {
            let column = col(column);
            cities = cities.order_by(if descending { column.desc() } else { column.asc() });
        }
    }

    let per_page = query.per_page.unwrap_or(PER_PAGE).clamp(1, MAX_PER_PAGE) as u64;
    let cities = cities.order_by(City::id.desc()).paginate(per_page).await?;

    Ok(Json(cities.with_query_string()))
}

pub async fn show(city: City) -> laravel::Result<Json<City>> {
    laravel::abort_unless(CityPolicy::view(None, &city), 403)?;

    Ok(Json(city))
}

pub async fn store(Valid(input): Valid<StoreCity>) -> laravel::Result<Created<City>> {
    laravel::abort_unless(CityPolicy::create(None), 403)?;

    let city = create!(City { ..input }).await?;

    Ok(Created(city))
}

pub async fn update(mut city: City, Valid(input): Valid<UpdateCity>) -> laravel::Result<Json<City>> {
    laravel::abort_unless(CityPolicy::update(None, &city), 403)?;

    update!(city { ..input }).await?;

    Ok(Json(city))
}

pub async fn destroy(city: City) -> laravel::Result<NoContent> {
    laravel::abort_unless(CityPolicy::delete(None, &city), 403)?;

    city.delete().await?;

    Ok(NoContent)
}
