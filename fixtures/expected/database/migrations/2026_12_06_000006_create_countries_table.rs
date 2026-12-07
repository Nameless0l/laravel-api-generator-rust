use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("countries", |table| {
            table.string("code").primary();
            table.string("name");
            table.timestamps();
        })
        .await
}
