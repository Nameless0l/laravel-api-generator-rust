use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("branch_user", |table| {
            table
                .foreign_uuid("branch_uuid")
                .references("branches")
                .column("uuid")
                .cascade_on_delete();
            table.foreign_id("user_id").references("users").cascade_on_delete();
            table.unique(["branch_uuid", "user_id"]);
        })
        .await
}
