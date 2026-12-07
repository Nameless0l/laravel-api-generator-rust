use laravel::db::col;
use laravel::http::{Created, NoContent};
use laravel::model::{MorphType, create};
use laravel::pagination::Paginator;
use laravel::prelude::*;
use laravel::validation::Sometimes;

use crate::models::{Comment, CommentPolicy, Commentable};

const PER_PAGE: u64 = 15;
const MAX_PER_PAGE: u64 = 100;
const SORTABLE: &[&str] = &[
    "id",
    "body",
    "commentable_type",
    "commentable_id",
    "created_at",
    "updated_at",
];

#[laravel::query]
pub struct CommentIndex {
    #[default]
    pub filter: serde_json::Map<String, serde_json::Value>,
    pub sort: Option<String>,
    pub per_page: Option<u64>,
}

#[laravel::input(fills = Comment)]
#[validate(anyone)]
pub struct StoreComment {
    #[validate(required)]
    pub body: String,
    #[fill(skip)]
    #[validate(one_of("post", "video"))]
    pub commentable_type: Option<String>,
    pub commentable_id: Option<u64>,
}

#[laravel::input(fills = Comment)]
#[validate(anyone)]
pub struct UpdateComment {
    #[validate(required)]
    pub body: Sometimes<String>,
    #[fill(skip)]
    #[validate(one_of("post", "video"))]
    pub commentable_type: Sometimes<Option<String>>,
    pub commentable_id: Sometimes<Option<u64>>,
}

pub async fn index(Query(query): Query<CommentIndex>) -> laravel::Result<Json<Paginator<Comment>>> {
    laravel::abort_unless(CommentPolicy::view_any(None), 403)?;

    let mut comments = Comment::query();

    for (name, value) in &query.filter {
        let Some(text) = value.as_str() else { continue };
        let condition = match name.as_str() {
            "id" => text.parse().ok().map(|value: i64| Comment::id.eq(value)),
            "body" => Some(Comment::body.eq(text)),
            "commentable_type" => serde_json::from_value(value.clone())
                .ok()
                .map(|value: MorphType<Commentable>| Comment::commentable_type.eq(value)),
            "commentable_id" => text.parse().ok().map(|value: i64| Comment::commentable_id.eq(value)),
            _ => None,
        };
        comments = comments.filter(condition);
    }

    for token in query.sort.as_deref().unwrap_or_default().split(',') {
        let (name, descending) = match token.strip_prefix('-') {
            Some(name) => (name, true),
            None => (token, false),
        };
        if let Some(column) = SORTABLE.iter().find(|column| **column == name) {
            let column = col(column);
            comments = comments.order_by(if descending { column.desc() } else { column.asc() });
        }
    }

    let per_page = query.per_page.unwrap_or(PER_PAGE).clamp(1, MAX_PER_PAGE);
    let comments = comments.order_by(Comment::id.desc()).paginate(per_page).await?;

    Ok(Json(comments.with_query_string()))
}

pub async fn show(comment: Comment) -> laravel::Result<Json<Comment>> {
    laravel::abort_unless(CommentPolicy::view(None, &comment), 403)?;

    Ok(Json(comment))
}

pub async fn store(Valid(input): Valid<StoreComment>) -> laravel::Result<Created<Comment>> {
    laravel::abort_unless(CommentPolicy::create(None), 403)?;

    let comment = create!(Comment {
        commentable_type: input.commentable_type.as_deref().and_then(MorphType::parse),
        ..&input
    })
    .await?;

    Ok(Created(comment))
}

pub async fn update(mut comment: Comment, Valid(input): Valid<UpdateComment>) -> laravel::Result<Json<Comment>> {
    laravel::abort_unless(CommentPolicy::update(None, &comment), 403)?;

    let mut changes = comment.update().fill(&input);
    if let Some(name) = input.commentable_type.present() {
        changes = changes.commentable_type(name.as_deref().and_then(MorphType::parse));
    }
    changes.await?;

    Ok(Json(comment))
}

pub async fn destroy(comment: Comment) -> laravel::Result<NoContent> {
    laravel::abort_unless(CommentPolicy::delete(None, &comment), 403)?;

    comment.delete().await?;

    Ok(NoContent)
}
