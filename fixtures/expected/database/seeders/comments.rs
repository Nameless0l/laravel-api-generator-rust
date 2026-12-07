use laravel::db::seeder;

use crate::models::Comment;

#[seeder]
pub async fn comments() -> laravel::Result<()> {
    Comment::factory().count(10).create().await?;

    Ok(())
}
