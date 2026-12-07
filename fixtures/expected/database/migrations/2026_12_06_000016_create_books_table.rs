use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("books", |table| {
            table.string("isbn").primary();
            table.foreign_id("author_id").references("authors").cascade_on_delete();
            table.string("title");
            table.big_integer("pages");
            table.double("weight");
            table.decimal("price", 11, 2);
            table.boolean("lent");
            table.timestamp("printed_at");
            table.uuid("barcode").unique();
            table.json("details");
            table.timestamps();
        })
        .await
}
