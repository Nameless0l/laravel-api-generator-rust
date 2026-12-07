use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("posts", |table| {
            table.id();
            table
                .foreign_id("category_id")
                .references("categories")
                .cascade_on_delete();
            table.string("title");
            table.text("content").nullable();
            table.enumeration("status", ["draft", "published"]).default("draft");
            table.integer("views").default(0);
            table.decimal("price", 8, 2).nullable();
            table.date("published_on").nullable();
            table.json("meta").nullable();
            table.boolean("featured").default(false);
            table.timestamps();
        })
        .await
}
