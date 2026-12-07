use laravel::auth::policy;
use laravel::model::{Faker, IntoCreate, create, factory, model};
use laravel::time::Timestamp;

use crate::models::User;

#[model(table = "leaves")]
pub struct Leave {
    pub id: u64,
    pub reason: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

pub struct LeavePolicy;

#[policy]
impl LeavePolicy {
    pub fn view_any(_user: Option<&User>) -> bool {
        true
    }

    pub fn view(_user: Option<&User>, _leave: &Leave) -> bool {
        true
    }

    pub fn create(_user: Option<&User>) -> bool {
        true
    }

    pub fn update(_user: Option<&User>, _leave: &Leave) -> bool {
        true
    }

    pub fn delete(_user: Option<&User>, _leave: &Leave) -> bool {
        true
    }
}

#[factory(Leave)]
pub struct LeaveFactory;

impl LeaveFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Leave> {
        create!(Leave { reason: fake.word() })
    }
}
