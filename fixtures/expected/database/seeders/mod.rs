use laravel::db::seeder;
use laravel::model::create;

use crate::models::User;

mod a_p_i_keys;
mod authors;
mod books;
mod branches;
mod categories;
mod cities;
mod comments;
mod countries;
mod genres;
mod images;
mod leaves;
mod loans;
mod notes;
mod posts;
mod profiles;
mod tags;
mod types;
mod videos;

pub use a_p_i_keys::a_p_i_keys;
pub use authors::authors;
pub use books::books;
pub use branches::branches;
pub use categories::categories;
pub use cities::cities;
pub use comments::comments;
pub use countries::countries;
pub use genres::genres;
pub use images::images;
pub use leaves::leaves;
pub use loans::loans;
pub use notes::notes;
pub use posts::posts;
pub use profiles::profiles;
pub use tags::tags;
pub use types::types;
pub use videos::videos;

#[seeder(default, without_events)]
pub async fn database() -> laravel::Result<()> {
    // User::factory().count(10).create().await?;

    create!(User::factory() {
        name: "Test User",
        email: "test@example.com",
    })
    .await?;
    categories().await?;
    posts().await?;
    tags().await?;
    videos().await?;
    comments().await?;
    images().await?;
    countries().await?;
    cities().await?;
    branches().await?;
    genres().await?;
    leaves().await?;
    types().await?;
    a_p_i_keys().await?;
    authors().await?;
    profiles().await?;
    books().await?;
    loans().await?;
    notes().await?;

    Ok(())
}
