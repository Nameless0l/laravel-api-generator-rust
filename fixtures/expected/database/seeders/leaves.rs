use laravel::db::seeder;

use crate::models::Leave;

#[seeder]
pub async fn leaves() -> laravel::Result<()> {
    Leave::factory().count(10).create().await?;

    Ok(())
}
