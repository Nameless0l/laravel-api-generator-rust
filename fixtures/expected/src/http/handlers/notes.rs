use laravel::db::col;
use laravel::http::{Created, NoContent};
use laravel::model::{MorphType, create};
use laravel::pagination::Paginator;
use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::validation::{Sometimes, invalid};

use crate::models::{Note, NotePolicy, Source, Subject};

const PER_PAGE: i64 = 15;
const MAX_PER_PAGE: i64 = 100;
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
    pub per_page: Option<i64>,
}

#[laravel::input(fills = Note)]
#[validate(anyone)]
pub struct StoreNote {
    #[validate(required)]
    pub body: String,
    #[fill(skip)]
    #[validate(required_with(subject_id), one_of("branch"))]
    pub subject_type: Option<String>,
    #[validate(required_with(subject_type))]
    pub subject_id: Option<Uuid>,
    #[fill(skip)]
    #[validate(required_with(source_id), one_of("book"))]
    pub source_type: Option<String>,
    #[validate(required_with(source_type), max_length(255))]
    pub source_id: Option<String>,
}

#[laravel::input(fills = Note)]
#[validate(anyone)]
pub struct UpdateNote {
    #[validate(required)]
    pub body: Sometimes<String>,
    #[fill(skip)]
    #[validate(required_with(subject_id), one_of("branch"))]
    pub subject_type: Sometimes<Option<String>>,
    #[validate(required_with(subject_type))]
    pub subject_id: Sometimes<Option<Uuid>>,
    #[fill(skip)]
    #[validate(required_with(source_id), one_of("book"))]
    pub source_type: Sometimes<Option<String>>,
    #[validate(required_with(source_type), max_length(255))]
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

    let per_page = query.per_page.unwrap_or(PER_PAGE).clamp(1, MAX_PER_PAGE) as u64;
    let notes = notes.order_by(Note::id.desc()).paginate(per_page).await?;

    Ok(Json(notes.with_query_string()))
}

pub async fn show(note: Note) -> laravel::Result<Json<Note>> {
    laravel::abort_unless(NotePolicy::view(None, &note), 403)?;

    Ok(Json(note))
}

pub async fn store(Valid(input): Valid<StoreNote>) -> laravel::Result<Created<Note>> {
    laravel::abort_unless(NotePolicy::create(None), 403)?;

    let subject_type = check_subject(input.subject_type.as_deref(), input.subject_id).await?;
    let source_type = check_source(input.source_type.as_deref(), input.source_id.as_deref()).await?;

    let note = create!(Note {
        subject_type,
        source_type,
        ..&input
    })
    .await?;

    Ok(Created(note))
}

pub async fn update(mut note: Note, Valid(input): Valid<UpdateNote>) -> laravel::Result<Json<Note>> {
    laravel::abort_unless(NotePolicy::update(None, &note), 403)?;

    let mut changes = note.update().fill(&input);
    if !input.subject_type.is_missing() || !input.subject_id.is_missing() {
        let name = input.subject_type.present().and_then(Option::as_deref);
        let id = input.subject_id.present().copied().flatten();
        changes = changes.subject_type(check_subject(name, id).await?).subject_id(id);
    }
    if !input.source_type.is_missing() || !input.source_id.is_missing() {
        let name = input.source_type.present().and_then(Option::as_deref);
        let id = input.source_id.present().and_then(Option::as_deref);
        changes = changes.source_type(check_source(name, id).await?).source_id(id);
    }
    changes.await?;

    Ok(Json(note))
}

pub async fn destroy(note: Note) -> laravel::Result<NoContent> {
    laravel::abort_unless(NotePolicy::delete(None, &note), 403)?;

    note.delete().await?;

    Ok(NoContent)
}

async fn check_subject(name: Option<&str>, id: Option<Uuid>) -> laravel::Result<Option<MorphType<Subject>>> {
    let kind = name.and_then(MorphType::parse);
    match (kind, id) {
        (Some(_), None) => invalid!(subject_id => "The subject id field is required when subject type is present."),
        (None, Some(_)) => invalid!(subject_type => "The subject type field is required when subject id is present."),
        (Some(kind), Some(id)) if Subject::find(kind, id).await?.is_none() => {
            invalid!(subject_id => "The selected subject id is invalid.")
        }
        _ => Ok(kind),
    }
}

async fn check_source(name: Option<&str>, id: Option<&str>) -> laravel::Result<Option<MorphType<Source>>> {
    let kind = name.and_then(MorphType::parse);
    match (kind, id) {
        (Some(_), None) => invalid!(source_id => "The source id field is required when source type is present."),
        (None, Some(_)) => invalid!(source_type => "The source type field is required when source id is present."),
        (Some(kind), Some(id)) if Source::find(kind, id.to_owned()).await?.is_none() => {
            invalid!(source_id => "The selected source id is invalid.")
        }
        _ => Ok(kind),
    }
}
