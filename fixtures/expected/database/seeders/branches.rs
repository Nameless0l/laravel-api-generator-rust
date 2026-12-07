use laravel::db::seeder;

use crate::models::Branch;

#[seeder]
pub async fn branches() -> laravel::Result<()> {
    Branch::factory().count(10).create().await?;

    Ok(())
}
