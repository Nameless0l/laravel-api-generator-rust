use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("images", |table| {
            table.id();
            table.string("url");
            table.nullable_morphs("imageable");
            table.timestamps();
        })
        .await
}
