use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("genres", |table| {
            table.big_increments("code");
            table
                .foreign_id("parent_code")
                .nullable()
                .references("genres")
                .column("code")
                .null_on_delete();
            table.string("label").unique();
            table.timestamps();
        })
        .await
}
