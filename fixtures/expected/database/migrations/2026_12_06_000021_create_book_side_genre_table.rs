use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("book_side_genre", |table| {
            table.string("book_isbn");
            table
                .foreign(["book_isbn"])
                .references("books", ["isbn"])
                .cascade_on_delete();
            table
                .foreign_id("genre_code")
                .references("genres")
                .column("code")
                .cascade_on_delete();
            table.unique(["book_isbn", "genre_code"]);
        })
        .await
}
