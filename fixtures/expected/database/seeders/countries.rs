use laravel::db::seeder;

use crate::models::Country;

#[seeder]
pub async fn countries() -> laravel::Result<()> {
    Country::factory().count(10).create().await?;

    Ok(())
}
