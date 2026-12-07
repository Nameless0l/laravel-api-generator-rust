use laravel::db::seeder;

use crate::models::Profile;

#[seeder]
pub async fn profiles() -> laravel::Result<()> {
    Profile::factory().count(10).create().await?;

    Ok(())
}
