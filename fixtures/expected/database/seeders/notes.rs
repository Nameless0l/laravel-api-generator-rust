use laravel::db::seeder;

use crate::models::Note;

#[seeder]
pub async fn notes() -> laravel::Result<()> {
    Note::factory().count(10).create().await?;

    Ok(())
}
