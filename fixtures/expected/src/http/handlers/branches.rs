use laravel::db::{self, col};
use laravel::http::{Created, NoContent};
use laravel::model::{create, update};
use laravel::pagination::Paginator;
use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::time::civil::Time;
use laravel::validation::Sometimes;

use crate::models::{Branch, BranchPolicy, User};

const PER_PAGE: i64 = 15;
const MAX_PER_PAGE: i64 = 100;
const SORTABLE: &[&str] = &[
    "uuid",
    "manager_id",
    "name",
    "address",
    "opens_at",
    "closes_at",
    "created_at",
    "updated_at",
];

#[laravel::query]
pub struct BranchIndex {
    #[default]
    pub filter: serde_json::Map<String, serde_json::Value>,
    pub sort: Option<String>,
    pub per_page: Option<i64>,
}

#[laravel::input(fills = Branch)]
#[validate(anyone)]
pub struct StoreBranch {
    #[validate(required, exists(User::id))]
    pub manager_id: u64,
    #[validate(required, min_length(3), max_length(40))]
    pub name: String,
    #[validate(max_length(500))]
    pub address: Option<String>,
    #[validate(required)]
    pub opens_at: Time,
    pub closes_at: Option<Time>,
    #[fill(skip)]
    #[validate(bail, max_items(100), each(exists(User::id)))]
    pub staff_ids: Sometimes<Vec<u64>>,
}

#[laravel::input(fills = Branch)]
#[validate(anyone)]
pub struct UpdateBranch {
    #[validate(required, exists(User::id))]
    pub manager_id: Sometimes<u64>,
    #[validate(required, min_length(3), max_length(40))]
    pub name: Sometimes<String>,
    #[validate(max_length(500))]
    pub address: Sometimes<Option<String>>,
    #[validate(required)]
    pub opens_at: Sometimes<Time>,
    pub closes_at: Sometimes<Option<Time>>,
    #[fill(skip)]
    #[validate(bail, max_items(100), each(exists(User::id)))]
    pub staff_ids: Sometimes<Vec<u64>>,
}

pub async fn index(Query(query): Query<BranchIndex>) -> laravel::Result<Json<Paginator<Branch>>> {
    laravel::abort_unless(BranchPolicy::view_any(None), 403)?;

    let mut branches = Branch::query();

    for (name, value) in &query.filter {
        let Some(text) = value.as_str() else { continue };
        let condition = match name.as_str() {
            "uuid" => text.parse().ok().map(|value: Uuid| Branch::uuid.eq(value)),
            "manager_id" => text.parse().ok().map(|value: i64| Branch::manager_id.eq(value)),
            "name" => Some(Branch::name.eq(text)),
            "address" => Some(Branch::address.eq(text)),
            "opens_at" => text.parse().ok().map(|value: Time| Branch::opens_at.eq(value)),
            "closes_at" => text.parse().ok().map(|value: Time| Branch::closes_at.eq(value)),
            _ => None,
        };
        branches = branches.filter(condition);
    }

    for token in query.sort.as_deref().unwrap_or_default().split(',') {
        let (name, descending) = match token.strip_prefix('-') {
            Some(name) => (name, true),
            None => (token, false),
        };
        if let Some(column) = SORTABLE.iter().find(|column| **column == name) {
            let column = col(column);
            branches = branches.order_by(if descending { column.desc() } else { column.asc() });
        }
    }

    let per_page = query.per_page.unwrap_or(PER_PAGE).clamp(1, MAX_PER_PAGE) as u64;
    let branches = branches.order_by(Branch::uuid.desc()).paginate(per_page).await?;

    Ok(Json(branches.with_query_string()))
}

pub async fn show(branch: Branch) -> laravel::Result<Json<Branch>> {
    laravel::abort_unless(BranchPolicy::view(None, &branch), 403)?;

    Ok(Json(branch))
}

pub async fn store(Valid(input): Valid<StoreBranch>) -> laravel::Result<Created<Branch>> {
    laravel::abort_unless(BranchPolicy::create(None), 403)?;

    let branch = db::transaction(async |_| {
        let branch = create!(Branch { ..&input }).await?;
        if let Some(ids) = input.staff_ids.present() {
            branch.staff().sync(ids).await?;
        }

        Ok(branch)
    })
    .await?;

    Ok(Created(branch))
}

pub async fn update(mut branch: Branch, Valid(input): Valid<UpdateBranch>) -> laravel::Result<Json<Branch>> {
    laravel::abort_unless(BranchPolicy::update(None, &branch), 403)?;

    db::transaction(async |_| {
        update!(branch { ..&input }).await?;
        if let Some(ids) = input.staff_ids.present() {
            branch.staff().sync(ids).await?;
        }

        Ok(())
    })
    .await?;

    Ok(Json(branch))
}

pub async fn destroy(branch: Branch) -> laravel::Result<NoContent> {
    laravel::abort_unless(BranchPolicy::delete(None, &branch), 403)?;

    branch.delete().await?;

    Ok(NoContent)
}
