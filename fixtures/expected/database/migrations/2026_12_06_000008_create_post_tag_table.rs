use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("post_tag", |table| {
            table.foreign_id("post_id").references("posts").cascade_on_delete();
            table.foreign_id("tag_id").references("tags").cascade_on_delete();
            table.unique(["post_id", "tag_id"]);
        })
        .await
}
