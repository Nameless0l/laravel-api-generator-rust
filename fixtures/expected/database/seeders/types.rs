use laravel::db::seeder;

use crate::models::Type;

#[seeder]
pub async fn types() -> laravel::Result<()> {
    Type::factory().count(10).create().await?;

    Ok(())
}
