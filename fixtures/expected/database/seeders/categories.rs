use laravel::db::seeder;

use crate::models::Category;

#[seeder]
pub async fn categories() -> laravel::Result<()> {
    Category::factory().count(10).create().await?;

    Ok(())
}
