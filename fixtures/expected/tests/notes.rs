use app::models::{Book, Branch, Note};
use laravel::testing::prelude::*;

async fn valid_payload() -> laravel::Result<serde_json::Value> {
    let subject = Branch::factory().create().await?;
    let source = Book::factory().create().await?;

    Ok(json!({
        "body": "Sample",
        "subject_type": "branch",
        "subject_id": subject.uuid,
        "source_type": "book",
        "source_id": source.isbn,
    }))
}

#[laravel::test]
async fn notes_are_listed_with_pagination(app: Application) -> laravel::Result<()> {
    Note::factory().count(3).create().await?;

    app.get("/api/notes")
        .await
        .assert_ok()
        .assert_json_count_at("data", 3)
        .assert_json_path("total", 3);

    Ok(())
}

#[laravel::test]
async fn a_filter_narrows_the_list(app: Application) -> laravel::Result<()> {
    let notes = Note::factory().count(3).create().await?;
    let note = &notes[1];

    app.get(format!("/api/notes?filter[id]={}", note.id))
        .await
        .assert_ok()
        .assert_json_count_at("data", 1)
        .assert_json_path("data.0.id", note.id);

    Ok(())
}

#[laravel::test]
async fn unusable_filters_are_ignored(app: Application) -> laravel::Result<()> {
    Note::factory().count(2).create().await?;

    app.get("/api/notes?filter[not_a_column]=1")
        .await
        .assert_ok()
        .assert_json_count_at("data", 2);
    app.get("/api/notes?filter[id]=invalid")
        .await
        .assert_ok()
        .assert_json_count_at("data", 2);

    Ok(())
}

#[laravel::test]
async fn sort_orders_the_list(app: Application) -> laravel::Result<()> {
    let notes = Note::factory().count(2).create().await?;
    let mut expected: Vec<_> = notes.into_iter().map(|note| note.id).collect();
    expected.sort();

    app.get("/api/notes?sort=id")
        .await
        .assert_ok()
        .assert_json_path("data.0.id", expected[0]);
    app.get("/api/notes?sort=-id")
        .await
        .assert_ok()
        .assert_json_path("data.0.id", expected[1]);

    Ok(())
}

#[laravel::test]
async fn per_page_is_clamped(app: Application) -> laravel::Result<()> {
    Note::factory().count(2).create().await?;

    app.get("/api/notes?per_page=1")
        .await
        .assert_ok()
        .assert_json_count_at("data", 1);
    app.get("/api/notes?per_page=500")
        .await
        .assert_ok()
        .assert_json_path("per_page", 100);
    app.get("/api/notes?per_page=-5")
        .await
        .assert_ok()
        .assert_json_path("per_page", 1);

    Ok(())
}

#[laravel::test]
async fn page_links_keep_the_query_string(app: Application) -> laravel::Result<()> {
    Note::factory().count(2).create().await?;

    app.get("/api/notes?sort=id&per_page=1")
        .await
        .assert_ok()
        .assert_json_path_where("next_page_url", |url: String| {
            url.contains("sort=id") && url.contains("per_page=1")
        });

    Ok(())
}

#[laravel::test]
async fn a_single_note_is_shown(app: Application) -> laravel::Result<()> {
    let note = Note::factory().create().await?;

    app.get(format!("/api/notes/{}", note.id))
        .await
        .assert_ok()
        .assert_json_path("id", note.id);

    Ok(())
}

#[laravel::test]
async fn a_missing_note_is_not_found(app: Application) {
    app.get("/api/notes/0").await.assert_not_found();
}

#[laravel::test]
async fn a_new_note_is_created(app: Application) -> laravel::Result<()> {
    let payload = valid_payload().await?;

    app.post("/api/notes").json(&payload).await.assert_created();

    let stored = json!({
        "body": payload["body"],
        "subject_type": payload["subject_type"],
        "source_type": payload["source_type"],
        "source_id": payload["source_id"],
    });
    app.assert_database_has("notes", stored).await;

    Ok(())
}

#[laravel::test]
async fn missing_fields_are_rejected(app: Application) {
    app.post("/api/notes")
        .json(json!({}))
        .await
        .assert_unprocessable()
        .assert_invalid(&["body"]);
}

#[laravel::test]
async fn an_unknown_subject_id_is_rejected(app: Application) -> laravel::Result<()> {
    let mut payload = valid_payload().await?;
    payload["subject_type"] = json!("branch");
    payload["subject_id"] = json!("00000000-0000-0000-0000-000000000000");

    app.post("/api/notes")
        .json(&payload)
        .await
        .assert_unprocessable()
        .assert_invalid(&["subject_id"]);

    Ok(())
}

#[laravel::test]
async fn an_incomplete_subject_is_rejected(app: Application) -> laravel::Result<()> {
    let note = Note::factory().create().await?;
    let mut payload = valid_payload().await?;
    payload["subject_type"] = json!("branch");
    payload["subject_id"] = json!(null);

    app.post("/api/notes")
        .json(&payload)
        .await
        .assert_unprocessable()
        .assert_invalid(&["subject_id"]);
    app.patch(format!("/api/notes/{}", note.id))
        .json(json!({ "subject_type": "branch" }))
        .await
        .assert_unprocessable()
        .assert_invalid(&["subject_id"]);

    Ok(())
}

#[laravel::test]
async fn an_unknown_source_id_is_rejected(app: Application) -> laravel::Result<()> {
    let mut payload = valid_payload().await?;
    payload["source_type"] = json!("book");
    payload["source_id"] = json!("missing");

    app.post("/api/notes")
        .json(&payload)
        .await
        .assert_unprocessable()
        .assert_invalid(&["source_id"]);

    Ok(())
}

#[laravel::test]
async fn an_incomplete_source_is_rejected(app: Application) -> laravel::Result<()> {
    let note = Note::factory().create().await?;
    let mut payload = valid_payload().await?;
    payload["source_type"] = json!("book");
    payload["source_id"] = json!(null);

    app.post("/api/notes")
        .json(&payload)
        .await
        .assert_unprocessable()
        .assert_invalid(&["source_id"]);
    app.patch(format!("/api/notes/{}", note.id))
        .json(json!({ "source_type": "book" }))
        .await
        .assert_unprocessable()
        .assert_invalid(&["source_id"]);

    Ok(())
}

#[laravel::test]
async fn the_subject_is_changed_then_emptied(app: Application) -> laravel::Result<()> {
    let note = Note::factory().create().await?;
    let related = Branch::factory().count(2).create().await?;

    for payload in [
        json!({ "subject_type": "branch", "subject_id": related[1].uuid }),
        json!({ "subject_type": null, "subject_id": null }),
    ] {
        app.patch(format!("/api/notes/{}", note.id))
            .json(&payload)
            .await
            .assert_ok()
            .assert_json(&payload);
        app.get(format!("/api/notes/{}", note.id))
            .await
            .assert_ok()
            .assert_json(&payload);
    }

    Ok(())
}

#[laravel::test]
async fn the_source_is_changed_then_emptied(app: Application) -> laravel::Result<()> {
    let note = Note::factory().create().await?;
    let related = Book::factory().count(2).create().await?;

    for payload in [
        json!({ "source_type": "book", "source_id": related[1].isbn }),
        json!({ "source_type": null, "source_id": null }),
    ] {
        app.patch(format!("/api/notes/{}", note.id))
            .json(&payload)
            .await
            .assert_ok()
            .assert_json(&payload);
        app.get(format!("/api/notes/{}", note.id))
            .await
            .assert_ok()
            .assert_json(&payload);
    }

    Ok(())
}

#[laravel::test]
async fn an_existing_note_is_updated(app: Application) -> laravel::Result<()> {
    let note = Note::factory().create().await?;

    app.patch(format!("/api/notes/{}", note.id))
        .json(json!({ "body": "Changed" }))
        .await
        .assert_ok()
        .assert_json_path("body", "Changed");

    app.assert_database_has("notes", json!({ "body": "Changed" })).await;

    Ok(())
}

#[laravel::test]
async fn an_invalid_update_is_rejected(app: Application) -> laravel::Result<()> {
    let note = Note::factory().create().await?;

    app.patch(format!("/api/notes/{}", note.id))
        .json(json!({ "body": null }))
        .await
        .assert_unprocessable()
        .assert_invalid(&["body"]);

    Ok(())
}

#[laravel::test]
async fn an_existing_note_is_deleted(app: Application) -> laravel::Result<()> {
    let note = Note::factory().create().await?;

    app.delete(format!("/api/notes/{}", note.id)).await.assert_no_content();

    app.assert_model_missing(&note).await;

    Ok(())
}
