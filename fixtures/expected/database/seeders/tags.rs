use laravel::db::seeder;

use crate::models::Tag;

#[seeder]
pub async fn tags() -> laravel::Result<()> {
    Tag::factory().count(10).create().await?;

    Ok(())
}
