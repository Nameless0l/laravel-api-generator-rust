use laravel::auth::policy;
use laravel::model::{Faker, IntoCreate, MorphTo, MorphType, create, factory, model, morph};
use laravel::str::Uuid;
use laravel::time::Timestamp;

use crate::models::{Book, Branch, User};

#[morph]
#[allow(clippy::large_enum_variant)]
pub enum Subject {
    Branch(Branch),
}

#[morph]
#[allow(clippy::large_enum_variant)]
pub enum Source {
    Book(Book),
}

#[model(table = "notes")]
pub struct Note {
    pub id: u64,
    pub body: String,
    pub subject_type: Option<MorphType<Subject>>,
    pub subject_id: Option<Uuid>,
    pub source_type: Option<MorphType<Source>>,
    pub source_id: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[morph_to]
    pub subject: MorphTo<Option<Subject>>,
    #[morph_to]
    pub source: MorphTo<Option<Source>>,
}

pub struct NotePolicy;

#[policy]
impl NotePolicy {
    pub fn view_any(_user: Option<&User>) -> bool {
        true
    }

    pub fn view(_user: Option<&User>, _note: &Note) -> bool {
        true
    }

    pub fn create(_user: Option<&User>) -> bool {
        true
    }

    pub fn update(_user: Option<&User>, _note: &Note) -> bool {
        true
    }

    pub fn delete(_user: Option<&User>, _note: &Note) -> bool {
        true
    }
}

#[factory(Note)]
pub struct NoteFactory;

impl NoteFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Note> {
        create!(Note {
            body: fake.paragraph(),
            subject: Branch::factory(),
            source: Book::factory(),
        })
    }
}
