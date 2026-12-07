use laravel::db::col;
use laravel::http::{Created, NoContent};
use laravel::model::{MorphType, create};
use laravel::pagination::Paginator;
use laravel::prelude::*;
use laravel::validation::{Sometimes, invalid};

use crate::models::{Comment, CommentPolicy, Commentable};

const PER_PAGE: i64 = 15;
const MAX_PER_PAGE: i64 = 100;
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
    pub per_page: Option<i64>,
}

#[laravel::input(fills = Comment)]
#[validate(anyone)]
pub struct StoreComment {
    #[validate(required)]
    pub body: String,
    #[fill(skip)]
    #[validate(required_with(commentable_id), one_of("post", "video"))]
    pub commentable_type: Option<String>,
    #[validate(required_with(commentable_type), max_value(9223372036854775807))]
    pub commentable_id: Option<u64>,
}

#[laravel::input(fills = Comment)]
#[validate(anyone)]
pub struct UpdateComment {
    #[validate(required)]
    pub body: Sometimes<String>,
    #[fill(skip)]
    #[validate(required_with(commentable_id), one_of("post", "video"))]
    pub commentable_type: Sometimes<Option<String>>,
    #[validate(required_with(commentable_type), max_value(9223372036854775807))]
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

    let per_page = query.per_page.unwrap_or(PER_PAGE).clamp(1, MAX_PER_PAGE) as u64;
    let comments = comments.order_by(Comment::id.desc()).paginate(per_page).await?;

    Ok(Json(comments.with_query_string()))
}

pub async fn show(comment: Comment) -> laravel::Result<Json<Comment>> {
    laravel::abort_unless(CommentPolicy::view(None, &comment), 403)?;

    Ok(Json(comment))
}

pub async fn store(Valid(input): Valid<StoreComment>) -> laravel::Result<Created<Comment>> {
    laravel::abort_unless(CommentPolicy::create(None), 403)?;

    let commentable_type = check_commentable(input.commentable_type.as_deref(), input.commentable_id).await?;

    let comment = create!(Comment {
        commentable_type,
        ..&input
    })
    .await?;

    Ok(Created(comment))
}

pub async fn update(mut comment: Comment, Valid(input): Valid<UpdateComment>) -> laravel::Result<Json<Comment>> {
    laravel::abort_unless(CommentPolicy::update(None, &comment), 403)?;

    let mut changes = comment.update().fill(&input);
    if !input.commentable_type.is_missing() || !input.commentable_id.is_missing() {
        let name = input.commentable_type.present().and_then(Option::as_deref);
        let id = input.commentable_id.present().copied().flatten();
        changes = changes
            .commentable_type(check_commentable(name, id).await?)
            .commentable_id(id);
    }
    changes.await?;

    Ok(Json(comment))
}

pub async fn destroy(comment: Comment) -> laravel::Result<NoContent> {
    laravel::abort_unless(CommentPolicy::delete(None, &comment), 403)?;

    comment.delete().await?;

    Ok(NoContent)
}

async fn check_commentable(name: Option<&str>, id: Option<u64>) -> laravel::Result<Option<MorphType<Commentable>>> {
    let kind = name.and_then(MorphType::parse);
    match (kind, id) {
        (Some(_), None) => {
            invalid!(commentable_id => "The commentable id field is required when commentable type is present.")
        }
        (None, Some(_)) => {
            invalid!(commentable_type => "The commentable type field is required when commentable id is present.")
        }
        (Some(kind), Some(id)) if Commentable::find(kind, id).await?.is_none() => {
            invalid!(commentable_id => "The selected commentable id is invalid.")
        }
        _ => Ok(kind),
    }
}
