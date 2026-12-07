use laravel::db::col;
use laravel::http::{Created, NoContent};
use laravel::model::{MorphType, create};
use laravel::pagination::Paginator;
use laravel::prelude::*;
use laravel::validation::{Sometimes, invalid};

use crate::models::{Image, ImagePolicy, Imageable};

const PER_PAGE: i64 = 15;
const MAX_PER_PAGE: i64 = 100;
const SORTABLE: &[&str] = &[
    "id",
    "url",
    "imageable_type",
    "imageable_id",
    "created_at",
    "updated_at",
];

#[laravel::query]
pub struct ImageIndex {
    #[default]
    pub filter: serde_json::Map<String, serde_json::Value>,
    pub sort: Option<String>,
    pub per_page: Option<i64>,
}

#[laravel::input(fills = Image)]
#[validate(anyone)]
pub struct StoreImage {
    #[validate(required, max_length(255))]
    pub url: String,
    #[fill(skip)]
    #[validate(required_with(imageable_id), one_of("post"))]
    pub imageable_type: Option<String>,
    #[validate(required_with(imageable_type), max_value(9223372036854775807))]
    pub imageable_id: Option<u64>,
}

#[laravel::input(fills = Image)]
#[validate(anyone)]
pub struct UpdateImage {
    #[validate(required, max_length(255))]
    pub url: Sometimes<String>,
    #[fill(skip)]
    #[validate(required_with(imageable_id), one_of("post"))]
    pub imageable_type: Sometimes<Option<String>>,
    #[validate(required_with(imageable_type), max_value(9223372036854775807))]
    pub imageable_id: Sometimes<Option<u64>>,
}

pub async fn index(Query(query): Query<ImageIndex>) -> laravel::Result<Json<Paginator<Image>>> {
    laravel::abort_unless(ImagePolicy::view_any(None), 403)?;

    let mut images = Image::query();

    for (name, value) in &query.filter {
        let Some(text) = value.as_str() else { continue };
        let condition = match name.as_str() {
            "id" => text.parse().ok().map(|value: i64| Image::id.eq(value)),
            "url" => Some(Image::url.eq(text)),
            "imageable_type" => serde_json::from_value(value.clone())
                .ok()
                .map(|value: MorphType<Imageable>| Image::imageable_type.eq(value)),
            "imageable_id" => text.parse().ok().map(|value: i64| Image::imageable_id.eq(value)),
            _ => None,
        };
        images = images.filter(condition);
    }

    for token in query.sort.as_deref().unwrap_or_default().split(',') {
        let (name, descending) = match token.strip_prefix('-') {
            Some(name) => (name, true),
            None => (token, false),
        };
        if let Some(column) = SORTABLE.iter().find(|column| **column == name) {
            let column = col(column);
            images = images.order_by(if descending { column.desc() } else { column.asc() });
        }
    }

    let per_page = query.per_page.unwrap_or(PER_PAGE).clamp(1, MAX_PER_PAGE) as u64;
    let images = images.order_by(Image::id.desc()).paginate(per_page).await?;

    Ok(Json(images.with_query_string()))
}

pub async fn show(image: Image) -> laravel::Result<Json<Image>> {
    laravel::abort_unless(ImagePolicy::view(None, &image), 403)?;

    Ok(Json(image))
}

pub async fn store(Valid(input): Valid<StoreImage>) -> laravel::Result<Created<Image>> {
    laravel::abort_unless(ImagePolicy::create(None), 403)?;

    let imageable_type = check_imageable(input.imageable_type.as_deref(), input.imageable_id).await?;

    let image = create!(Image {
        imageable_type,
        ..&input
    })
    .await?;

    Ok(Created(image))
}

pub async fn update(mut image: Image, Valid(input): Valid<UpdateImage>) -> laravel::Result<Json<Image>> {
    laravel::abort_unless(ImagePolicy::update(None, &image), 403)?;

    let mut changes = image.update().fill(&input);
    if !input.imageable_type.is_missing() || !input.imageable_id.is_missing() {
        let name = input.imageable_type.present().and_then(Option::as_deref);
        let id = input.imageable_id.present().copied().flatten();
        changes = changes
            .imageable_type(check_imageable(name, id).await?)
            .imageable_id(id);
    }
    changes.await?;

    Ok(Json(image))
}

pub async fn destroy(image: Image) -> laravel::Result<NoContent> {
    laravel::abort_unless(ImagePolicy::delete(None, &image), 403)?;

    image.delete().await?;

    Ok(NoContent)
}

async fn check_imageable(name: Option<&str>, id: Option<u64>) -> laravel::Result<Option<MorphType<Imageable>>> {
    let kind = name.and_then(MorphType::parse);
    match (kind, id) {
        (Some(_), None) => {
            invalid!(imageable_id => "The imageable id field is required when imageable type is present.")
        }
        (None, Some(_)) => {
            invalid!(imageable_type => "The imageable type field is required when imageable id is present.")
        }
        (Some(kind), Some(id)) if Imageable::find(kind, id).await?.is_none() => {
            invalid!(imageable_id => "The selected imageable id is invalid.")
        }
        _ => Ok(kind),
    }
}
