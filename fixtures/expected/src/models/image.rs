use laravel::auth::policy;
use laravel::model::{Faker, IntoCreate, MorphTo, MorphType, create, factory, model, morph};
use laravel::time::Timestamp;

use crate::models::{Post, User};

#[morph]
#[allow(clippy::large_enum_variant)]
pub enum Imageable {
    Post(Post),
}

#[model(table = "images")]
pub struct Image {
    pub id: u64,
    pub url: String,
    pub imageable_type: Option<MorphType<Imageable>>,
    pub imageable_id: Option<u64>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[morph_to]
    pub imageable: MorphTo<Option<Imageable>>,
}

pub struct ImagePolicy;

#[policy]
impl ImagePolicy {
    pub fn view_any(_user: Option<&User>) -> bool {
        true
    }

    pub fn view(_user: Option<&User>, _image: &Image) -> bool {
        true
    }

    pub fn create(_user: Option<&User>) -> bool {
        true
    }

    pub fn update(_user: Option<&User>, _image: &Image) -> bool {
        true
    }

    pub fn delete(_user: Option<&User>, _image: &Image) -> bool {
        true
    }
}

#[factory(Image)]
pub struct ImageFactory;

impl ImageFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Image> {
        create!(Image {
            url: fake.url(),
            imageable: Post::factory(),
        })
    }
}
