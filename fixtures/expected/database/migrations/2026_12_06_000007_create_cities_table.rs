use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("cities", |table| {
            table.id();
            table.string("country_code");
            table
                .foreign(["country_code"])
                .references("countries", ["code"])
                .cascade_on_delete();
            table.string("name");
            table.timestamps();
        })
        .await
}
