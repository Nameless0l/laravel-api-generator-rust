use laravel::db::seeder;

use crate::models::Video;

#[seeder]
pub async fn videos() -> laravel::Result<()> {
    Video::factory().count(10).create().await?;

    Ok(())
}
