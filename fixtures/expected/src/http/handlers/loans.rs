use laravel::db::col;
use laravel::http::{Created, NoContent};
use laravel::model::{create, update};
use laravel::pagination::Paginator;
use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::time::Timestamp;
use laravel::time::civil::Date;
use laravel::validation::Sometimes;

use crate::models::{Book, Branch, Loan, LoanPolicy, LoanStatus, User};

const PER_PAGE: i64 = 15;
const MAX_PER_PAGE: i64 = 100;
const SORTABLE: &[&str] = &[
    "id",
    "book_isbn",
    "branch_uuid",
    "reader_id",
    "status",
    "due_on",
    "returned_at",
    "created_at",
    "updated_at",
];

#[laravel::query]
pub struct LoanIndex {
    #[default]
    pub filter: serde_json::Map<String, serde_json::Value>,
    pub sort: Option<String>,
    pub per_page: Option<i64>,
}

#[laravel::input(fills = Loan)]
#[validate(anyone)]
pub struct StoreLoan {
    #[validate(required, exists(Book::isbn))]
    pub book_isbn: String,
    #[validate(exists(Branch::uuid))]
    pub branch_uuid: Option<Uuid>,
    #[validate(required, exists(User::id))]
    pub reader_id: u64,
    #[validate(required)]
    pub status: LoanStatus,
    pub due_on: Sometimes<Date>,
    pub returned_at: Option<Timestamp>,
}

#[laravel::input(fills = Loan)]
#[validate(anyone)]
pub struct UpdateLoan {
    #[validate(required, exists(Book::isbn))]
    pub book_isbn: Sometimes<String>,
    #[validate(exists(Branch::uuid))]
    pub branch_uuid: Sometimes<Option<Uuid>>,
    #[validate(required, exists(User::id))]
    pub reader_id: Sometimes<u64>,
    #[validate(required)]
    pub status: Sometimes<LoanStatus>,
    pub due_on: Sometimes<Date>,
    pub returned_at: Sometimes<Option<Timestamp>>,
}

pub async fn index(Query(query): Query<LoanIndex>) -> laravel::Result<Json<Paginator<Loan>>> {
    laravel::abort_unless(LoanPolicy::view_any(None), 403)?;

    let mut loans = Loan::query();

    for (name, value) in &query.filter {
        let Some(text) = value.as_str() else { continue };
        let condition = match name.as_str() {
            "id" => text.parse().ok().map(|value: i64| Loan::id.eq(value)),
            "book_isbn" => Some(Loan::book_isbn.eq(text)),
            "branch_uuid" => text.parse().ok().map(|value: Uuid| Loan::branch_uuid.eq(value)),
            "reader_id" => text.parse().ok().map(|value: i64| Loan::reader_id.eq(value)),
            "status" => serde_json::from_value(value.clone())
                .ok()
                .map(|value: LoanStatus| Loan::status.eq(value)),
            "due_on" => text.parse().ok().map(|value: Date| Loan::due_on.eq(value)),
            "returned_at" => text.parse().ok().map(|value: Timestamp| Loan::returned_at.eq(value)),
            _ => None,
        };
        loans = loans.filter(condition);
    }

    for token in query.sort.as_deref().unwrap_or_default().split(',') {
        let (name, descending) = match token.strip_prefix('-') {
            Some(name) => (name, true),
            None => (token, false),
        };
        if let Some(column) = SORTABLE.iter().find(|column| **column == name) {
            let column = col(column);
            loans = loans.order_by(if descending { column.desc() } else { column.asc() });
        }
    }

    let per_page = query.per_page.unwrap_or(PER_PAGE).clamp(1, MAX_PER_PAGE) as u64;
    let loans = loans.order_by(Loan::id.desc()).paginate(per_page).await?;

    Ok(Json(loans.with_query_string()))
}

pub async fn show(loan: Loan) -> laravel::Result<Json<Loan>> {
    laravel::abort_unless(LoanPolicy::view(None, &loan), 403)?;

    Ok(Json(loan))
}

pub async fn store(Valid(input): Valid<StoreLoan>) -> laravel::Result<Created<Loan>> {
    laravel::abort_unless(LoanPolicy::create(None), 403)?;

    let loan = create!(Loan { ..input }).await?;

    Ok(Created(loan))
}

pub async fn update(mut loan: Loan, Valid(input): Valid<UpdateLoan>) -> laravel::Result<Json<Loan>> {
    laravel::abort_unless(LoanPolicy::update(None, &loan), 403)?;

    update!(loan { ..input }).await?;

    Ok(Json(loan))
}

pub async fn destroy(loan: Loan) -> laravel::Result<NoContent> {
    laravel::abort_unless(LoanPolicy::delete(None, &loan), 403)?;

    loan.delete().await?;

    Ok(NoContent)
}
