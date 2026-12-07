use laravel::db::seeder;

use crate::models::Genre;

#[seeder]
pub async fn genres() -> laravel::Result<()> {
    Genre::factory().count(10).create().await?;

    Ok(())
}
