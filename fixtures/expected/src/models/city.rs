use laravel::auth::policy;
use laravel::model::{BelongsTo, Faker, IntoCreate, create, factory, model};
use laravel::time::Timestamp;

use crate::models::{Country, User};

#[model(table = "cities")]
pub struct City {
    pub id: u64,
    pub country_code: String,
    pub name: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to(foreign_key = "country_code")]
    pub country: BelongsTo<Country>,
}

pub struct CityPolicy;

#[policy]
impl CityPolicy {
    pub fn view_any(_user: Option<&User>) -> bool {
        true
    }

    pub fn view(_user: Option<&User>, _city: &City) -> bool {
        true
    }

    pub fn create(_user: Option<&User>) -> bool {
        true
    }

    pub fn update(_user: Option<&User>, _city: &City) -> bool {
        true
    }

    pub fn delete(_user: Option<&User>, _city: &City) -> bool {
        true
    }
}

#[factory(City)]
pub struct CityFactory;

impl CityFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<City> {
        create!(City {
            country: Country::factory(),
            name: fake.word(),
        })
    }
}
