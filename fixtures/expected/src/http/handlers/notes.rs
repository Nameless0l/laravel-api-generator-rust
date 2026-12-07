use laravel::db::col;
use laravel::http::{Created, NoContent};
use laravel::model::{MorphType, create};
use laravel::pagination::Paginator;
use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::validation::Sometimes;

use crate::models::{Note, NotePolicy, Source, Subject};

const PER_PAGE: u64 = 15;
const MAX_PER_PAGE: u64 = 100;
const SORTABLE: &[&str] = &[
    "id",
    "body",
    "subject_type",
    "subject_id",
    "source_type",
    "source_id",
    "created_at",
    "updated_at",
];

#[laravel::query]
pub struct NoteIndex {
    #[default]
    pub filter: serde_json::Map<String, serde_json::Value>,
    pub sort: Option<String>,
    pub per_page: Option<u64>,
}

#[laravel::input(fills = Note)]
#[validate(anyone)]
pub struct StoreNote {
    #[validate(required)]
    pub body: String,
    #[fill(skip)]
    #[validate(one_of("branch"))]
    pub subject_type: Option<String>,
    pub subject_id: Option<Uuid>,
    #[fill(skip)]
    #[validate(one_of("book"))]
    pub source_type: Option<String>,
    #[validate(max_length(255))]
    pub source_id: Option<String>,
}

#[laravel::input(fills = Note)]
#[validate(anyone)]
pub struct UpdateNote {
    #[validate(required)]
    pub body: Sometimes<String>,
    #[fill(skip)]
    #[validate(one_of("branch"))]
    pub subject_type: Sometimes<Option<String>>,
    pub subject_id: Sometimes<Option<Uuid>>,
    #[fill(skip)]
    #[validate(one_of("book"))]
    pub source_type: Sometimes<Option<String>>,
    #[validate(max_length(255))]
    pub source_id: Sometimes<Option<String>>,
}

pub async fn index(Query(query): Query<NoteIndex>) -> laravel::Result<Json<Paginator<Note>>> {
    laravel::abort_unless(NotePolicy::view_any(None), 403)?;

    let mut notes = Note::query();

    for (name, value) in &query.filter {
        let Some(text) = value.as_str() else { continue };
        let condition = match name.as_str() {
            "id" => text.parse().ok().map(|value: i64| Note::id.eq(value)),
            "body" => Some(Note::body.eq(text)),
            "subject_type" => serde_json::from_value(value.clone())
                .ok()
                .map(|value: MorphType<Subject>| Note::subject_type.eq(value)),
            "subject_id" => text.parse().ok().map(|value: Uuid| Note::subject_id.eq(value)),
            "source_type" => serde_json::from_value(value.clone())
                .ok()
                .map(|value: MorphType<Source>| Note::source_type.eq(value)),
            "source_id" => Some(Note::source_id.eq(text)),
            _ => None,
        };
        notes = notes.filter(condition);
    }

    for token in query.sort.as_deref().unwrap_or_default().split(',') {
        let (name, descending) = match token.strip_prefix('-') {
            Some(name) => (name, true),
            None => (token, false),
        };
        if let Some(column) = SORTABLE.iter().find(|column| **column == name) {
            let column = col(column);
            notes = notes.order_by(if descending { column.desc() } else { column.asc() });
        }
    }

    let per_page = query.per_page.unwrap_or(PER_PAGE).clamp(1, MAX_PER_PAGE);
    let notes = notes.order_by(Note::id.desc()).paginate(per_page).await?;

    Ok(Json(notes.with_query_string()))
}

pub async fn show(note: Note) -> laravel::Result<Json<Note>> {
    laravel::abort_unless(NotePolicy::view(None, &note), 403)?;

    Ok(Json(note))
}

pub async fn store(Valid(input): Valid<StoreNote>) -> laravel::Result<Created<Note>> {
    laravel::abort_unless(NotePolicy::create(None), 403)?;

    let note = create!(Note {
        subject_type: input.subject_type.as_deref().and_then(MorphType::parse),
        source_type: input.source_type.as_deref().and_then(MorphType::parse),
        ..&input
    })
    .await?;

    Ok(Created(note))
}

pub async fn update(mut note: Note, Valid(input): Valid<UpdateNote>) -> laravel::Result<Json<Note>> {
    laravel::abort_unless(NotePolicy::update(None, &note), 403)?;

    let mut changes = note.update().fill(&input);
    if let Some(name) = input.subject_type.present() {
        changes = changes.subject_type(name.as_deref().and_then(MorphType::parse));
    }
    if let Some(name) = input.source_type.present() {
        changes = changes.source_type(name.as_deref().and_then(MorphType::parse));
    }
    changes.await?;

    Ok(Json(note))
}

pub async fn destroy(note: Note) -> laravel::Result<NoContent> {
    laravel::abort_unless(NotePolicy::delete(None, &note), 403)?;

    note.delete().await?;

    Ok(NoContent)
}
