use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("comments", |table| {
            table.id();
            table.text("body");
            table.nullable_morphs("commentable");
            table.timestamps();
        })
        .await
}
