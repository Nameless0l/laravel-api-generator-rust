use laravel::db::seeder;

use crate::models::APIKey;

#[seeder]
pub async fn a_p_i_keys() -> laravel::Result<()> {
    APIKey::factory().count(10).create().await?;

    Ok(())
}
