use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("leaves", |table| {
            table.id();
            table.string("reason");
            table.timestamps();
        })
        .await
}
