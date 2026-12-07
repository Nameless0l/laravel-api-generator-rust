use laravel::auth::policy;
use laravel::model::{BelongsTo, BelongsToMany, Faker, HasMany, IntoCreate, MorphMany, create, factory, model};
use laravel::str::Uuid;
use laravel::time::Timestamp;
use laravel::time::civil::Time;

use crate::models::{Loan, Note, User};

#[model(table = "branches")]
pub struct Branch {
    #[key]
    pub uuid: Uuid,
    pub manager_id: u64,
    pub name: String,
    pub address: Option<String>,
    pub opens_at: Time,
    pub closes_at: Option<Time>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub manager: BelongsTo<User>,
    #[belongs_to_many(foreign_join_key = "branch_uuid")]
    pub staff: BelongsToMany<User>,
    #[morph_many(Note::subject)]
    pub notes: MorphMany<Note>,
    #[has_many(foreign_key = "branch_uuid")]
    pub loans: HasMany<Loan>,
}

pub struct BranchPolicy;

#[policy]
impl BranchPolicy {
    pub fn view_any(_user: Option<&User>) -> bool {
        true
    }

    pub fn view(_user: Option<&User>, _branch: &Branch) -> bool {
        true
    }

    pub fn create(_user: Option<&User>) -> bool {
        true
    }

    pub fn update(_user: Option<&User>, _branch: &Branch) -> bool {
        true
    }

    pub fn delete(_user: Option<&User>, _branch: &Branch) -> bool {
        true
    }
}

#[factory(Branch)]
pub struct BranchFactory;

impl BranchFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Branch> {
        create!(Branch {
            manager: User::factory(),
            name: fake.word(),
            address: fake.street_address(),
            opens_at: laravel::time::civil::time(fake.number(0..=23), fake.number(0..=59), fake.number(0..=59), 0),
            closes_at: laravel::time::civil::time(fake.number(0..=23), fake.number(0..=59), fake.number(0..=59), 0),
        })
    }
}
