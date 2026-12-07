use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("a_p_i_keys", |table| {
            table.id();
            table.string("secret");
            table.boolean("revoked").default(false);
            table.timestamps();
        })
        .await
}
