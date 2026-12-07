use laravel::auth::policy;
use laravel::model::{BelongsTo, Faker, IntoCreate, create, factory, model};
use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::time::Timestamp;
use laravel::time::civil::Date;
use serde::{Deserialize, Serialize};

use crate::models::{Book, Branch, User};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum LoanStatus {
    OnTime,
    #[serde(rename = "Late fee")]
    LateFee,
    #[serde(rename = "2nd-notice")]
    V2ndNotice,
}

#[model(table = "loans")]
pub struct Loan {
    pub id: u64,
    pub book_isbn: String,
    pub branch_uuid: Option<Uuid>,
    pub reader_id: u64,
    pub status: LoanStatus,
    #[default]
    pub due_on: Date,
    pub returned_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to(foreign_key = "book_isbn")]
    pub book: BelongsTo<Book>,
    #[belongs_to(foreign_key = "branch_uuid")]
    pub branch: BelongsTo<Option<Branch>>,
    #[belongs_to(foreign_key = "reader_id")]
    pub borrower: BelongsTo<User>,
}

pub struct LoanPolicy;

#[policy]
impl LoanPolicy {
    pub fn view_any(_user: Option<&User>) -> bool {
        true
    }

    pub fn view(_user: Option<&User>, _loan: &Loan) -> bool {
        true
    }

    pub fn create(_user: Option<&User>) -> bool {
        true
    }

    pub fn update(_user: Option<&User>, _loan: &Loan) -> bool {
        true
    }

    pub fn delete(_user: Option<&User>, _loan: &Loan) -> bool {
        true
    }
}

#[factory(Loan)]
pub struct LoanFactory;

impl LoanFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Loan> {
        create!(Loan {
            book: Book::factory(),
            borrower: User::factory(),
            status: fake.pick(&[LoanStatus::OnTime, LoanStatus::LateFee, LoanStatus::V2ndNotice]),
            due_on: fake.past_date(365.days()),
            returned_at: fake.past(30.days()),
        })
    }
}
