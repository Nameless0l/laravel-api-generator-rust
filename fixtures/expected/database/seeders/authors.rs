use laravel::db::seeder;

use crate::models::Author;

#[seeder]
pub async fn authors() -> laravel::Result<()> {
    Author::factory().count(10).create().await?;

    Ok(())
}
