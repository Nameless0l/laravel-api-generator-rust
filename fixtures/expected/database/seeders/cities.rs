use laravel::db::seeder;

use crate::models::City;

#[seeder]
pub async fn cities() -> laravel::Result<()> {
    City::factory().count(10).create().await?;

    Ok(())
}
