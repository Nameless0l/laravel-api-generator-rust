use laravel::auth::policy;
use laravel::model::{Faker, HasMany, IntoCreate, create, factory, model};
use laravel::time::Timestamp;

use crate::models::{City, User};

#[model(table = "countries")]
pub struct Country {
    #[key]
    pub code: String,
    pub name: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[has_many(foreign_key = "country_code")]
    pub cities: HasMany<City>,
}

pub struct CountryPolicy;

#[policy]
impl CountryPolicy {
    pub fn view_any(_user: Option<&User>) -> bool {
        true
    }

    pub fn view(_user: Option<&User>, _country: &Country) -> bool {
        true
    }

    pub fn create(_user: Option<&User>) -> bool {
        true
    }

    pub fn update(_user: Option<&User>, _country: &Country) -> bool {
        true
    }

    pub fn delete(_user: Option<&User>, _country: &Country) -> bool {
        true
    }
}

#[factory(Country)]
pub struct CountryFactory;

impl CountryFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Country> {
        create!(Country {
            code: fake.unique().alphanumeric(10).to_lowercase(),
            name: fake.word(),
        })
    }
}
