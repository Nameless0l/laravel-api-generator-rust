use laravel::auth::policy;
use laravel::model::{Faker, IntoCreate, create, factory, model};
use laravel::time::Timestamp;

use crate::models::User;

#[model(table = "types")]
pub struct Type {
    #[key]
    pub number: i32,
    #[column("query")]
    #[serde(rename = "query")]
    pub query_: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

pub struct TypePolicy;

#[policy]
impl TypePolicy {
    pub fn view_any(_user: Option<&User>) -> bool {
        true
    }

    pub fn view(_user: Option<&User>, _type_: &Type) -> bool {
        true
    }

    pub fn create(_user: Option<&User>) -> bool {
        true
    }

    pub fn update(_user: Option<&User>, _type_: &Type) -> bool {
        true
    }

    pub fn delete(_user: Option<&User>, _type_: &Type) -> bool {
        true
    }
}

#[factory(Type)]
pub struct TypeFactory;

impl TypeFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Type> {
        create!(Type { query_: fake.word() })
    }
}
