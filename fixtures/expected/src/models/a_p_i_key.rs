use laravel::auth::policy;
use laravel::model::{Faker, IntoCreate, create, factory, model};
use laravel::time::Timestamp;

use crate::models::User;

#[model(table = "a_p_i_keys")]
pub struct APIKey {
    pub id: u64,
    pub secret: String,
    #[default]
    pub revoked: bool,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

pub struct APIKeyPolicy;

#[policy]
impl APIKeyPolicy {
    pub fn view_any(_user: Option<&User>) -> bool {
        true
    }

    pub fn view(_user: Option<&User>, _a_p_i_key: &APIKey) -> bool {
        true
    }

    pub fn create(_user: Option<&User>) -> bool {
        true
    }

    pub fn update(_user: Option<&User>, _a_p_i_key: &APIKey) -> bool {
        true
    }

    pub fn delete(_user: Option<&User>, _a_p_i_key: &APIKey) -> bool {
        true
    }
}

#[factory(APIKey)]
pub struct APIKeyFactory;

impl APIKeyFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<APIKey> {
        create!(APIKey {
            secret: fake.word(),
            revoked: fake.boolean(50),
        })
    }
}
