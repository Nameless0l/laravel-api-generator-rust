use laravel::db::seeder;

use crate::models::Image;

#[seeder]
pub async fn images() -> laravel::Result<()> {
    Image::factory().count(10).create().await?;

    Ok(())
}
