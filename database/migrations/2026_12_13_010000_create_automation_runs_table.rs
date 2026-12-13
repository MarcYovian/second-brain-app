use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("automation_runs", |table| {
            table.id();
            table.text("name");
            table.text("trigger");
            table.text("status").index();
            table.timestamp("started_at");
            table.timestamp("finished_at").nullable();
            table.text("summary").default("");
            table.text("output").default("");
            table.timestamps();

            table.index(["name", "started_at"]);
        })
        .await
}
