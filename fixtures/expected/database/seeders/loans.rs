use laravel::db::seeder;

use crate::models::Loan;

#[seeder]
pub async fn loans() -> laravel::Result<()> {
    Loan::factory().count(10).create().await?;

    Ok(())
}
