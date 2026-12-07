use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("authors", |table| {
            table.id();
            table.string("favorite_book_isbn").nullable();
            table.string("fullName");
            table.string("email").unique();
            table.date("born_on");
            table.timestamps();
        })
        .await
}
