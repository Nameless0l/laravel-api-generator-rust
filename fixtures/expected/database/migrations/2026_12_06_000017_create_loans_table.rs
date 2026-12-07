use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("loans", |table| {
            table.id();
            table.string("book_isbn");
            table
                .foreign(["book_isbn"])
                .references("books", ["isbn"])
                .cascade_on_delete();
            table
                .foreign_uuid("branch_uuid")
                .nullable()
                .references("branches")
                .column("uuid")
                .null_on_delete();
            table.foreign_id("reader_id").references("users").cascade_on_delete();
            table.enumeration("status", ["on_time", "Late fee", "2nd-notice"]);
            table.date("due_on").default("2026-12-31");
            table.timestamp("returned_at").nullable();
            table.timestamps();
        })
        .await
}
