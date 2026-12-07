use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("branches", |table| {
            table.uuid("uuid").primary();
            table.foreign_id("manager_id").references("users").cascade_on_delete();
            table.string("name");
            table.string("address").length(500).nullable();
            table.time("opens_at");
            table.time("closes_at").nullable();
            table.timestamps();
        })
        .await
}
