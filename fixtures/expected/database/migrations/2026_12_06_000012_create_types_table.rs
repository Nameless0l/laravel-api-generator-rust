use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("types", |table| {
            table.increments("number");
            table.string("query").nullable();
            table.timestamps();
        })
        .await
}
