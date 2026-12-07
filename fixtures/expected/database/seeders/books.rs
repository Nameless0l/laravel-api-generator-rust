use laravel::db::seeder;

use crate::models::Book;

#[seeder]
pub async fn books() -> laravel::Result<()> {
    Book::factory().count(10).create().await?;

    Ok(())
}
