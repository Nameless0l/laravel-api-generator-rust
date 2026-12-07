use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("profiles", |table| {
            table.id();
            table.foreign_id("author_id").references("authors").cascade_on_delete();
            table.text("bio").nullable();
            table.string("website").nullable();
            table.timestamps();
        })
        .await
}
