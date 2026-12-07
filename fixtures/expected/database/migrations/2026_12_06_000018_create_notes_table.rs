use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("notes", |table| {
            table.id();
            table.text("body");
            table.nullable_uuid_morphs("subject");
            table.string("source_type").nullable();
            table.string("source_id").nullable();
            table.index(["source_type", "source_id"]);
            table.timestamps();
        })
        .await
}
