use app::models::Author;
use laravel::testing::prelude::*;

fn valid_payload() -> serde_json::Value {
    json!({
        "fullName": "Sample",
        "email": "sample@example.com",
        "born_on": "2020-01-31",
    })
}

#[laravel::test]
async fn authors_are_listed_with_pagination(app: Application) -> laravel::Result<()> {
    Author::factory().count(3).create().await?;

    app.get("/api/authors")
        .await
        .assert_ok()
        .assert_json_count_at("data", 3)
        .assert_json_path("total", 3);

    Ok(())
}

#[laravel::test]
async fn a_filter_narrows_the_list(app: Application) -> laravel::Result<()> {
    let authors = Author::factory().count(3).create().await?;
    let author = &authors[1];

    app.get(format!("/api/authors?filter[id]={}", author.id))
        .await
        .assert_ok()
        .assert_json_count_at("data", 1)
        .assert_json_path("data.0.id", author.id);

    Ok(())
}

#[laravel::test]
async fn unusable_filters_are_ignored(app: Application) -> laravel::Result<()> {
    Author::factory().count(2).create().await?;

    app.get("/api/authors?filter[not_a_column]=1")
        .await
        .assert_ok()
        .assert_json_count_at("data", 2);
    app.get("/api/authors?filter[id]=invalid")
        .await
        .assert_ok()
        .assert_json_count_at("data", 2);

    Ok(())
}

#[laravel::test]
async fn sort_orders_the_list(app: Application) -> laravel::Result<()> {
    let authors = Author::factory().count(2).create().await?;
    let mut expected: Vec<_> = authors.into_iter().map(|author| author.id).collect();
    expected.sort();

    app.get("/api/authors?sort=id")
        .await
        .assert_ok()
        .assert_json_path("data.0.id", expected[0]);
    app.get("/api/authors?sort=-id")
        .await
        .assert_ok()
        .assert_json_path("data.0.id", expected[1]);

    Ok(())
}

#[laravel::test]
async fn per_page_is_clamped(app: Application) -> laravel::Result<()> {
    Author::factory().count(2).create().await?;

    app.get("/api/authors?per_page=1")
        .await
        .assert_ok()
        .assert_json_count_at("data", 1);
    app.get("/api/authors?per_page=500")
        .await
        .assert_ok()
        .assert_json_path("per_page", 100);
    app.get("/api/authors?per_page=-5")
        .await
        .assert_ok()
        .assert_json_path("per_page", 1);

    Ok(())
}

#[laravel::test]
async fn page_links_keep_the_query_string(app: Application) -> laravel::Result<()> {
    Author::factory().count(2).create().await?;

    app.get("/api/authors?sort=id&per_page=1")
        .await
        .assert_ok()
        .assert_json_path_where("next_page_url", |url: String| {
            url.contains("sort=id") && url.contains("per_page=1")
        });

    Ok(())
}

#[laravel::test]
async fn a_single_author_is_shown(app: Application) -> laravel::Result<()> {
    let author = Author::factory().create().await?;

    app.get(format!("/api/authors/{}", author.id))
        .await
        .assert_ok()
        .assert_json_path("id", author.id);

    Ok(())
}

#[laravel::test]
async fn a_missing_author_is_not_found(app: Application) {
    app.get("/api/authors/0").await.assert_not_found();
}

#[laravel::test]
async fn a_new_author_is_created(app: Application) -> laravel::Result<()> {
    let payload = valid_payload();

    let created = app.post("/api/authors").json(&payload).await.assert_created().json();
    app.get(format!("/api/authors/{}", created["id"]))
        .await
        .assert_ok()
        .assert_json(&payload);

    Ok(())
}

#[laravel::test]
async fn missing_fields_are_rejected(app: Application) {
    app.post("/api/authors")
        .json(json!({}))
        .await
        .assert_unprocessable()
        .assert_invalid(&["fullName", "email", "born_on"]);
}

#[laravel::test]
async fn an_unknown_parent_is_rejected(app: Application) -> laravel::Result<()> {
    let mut payload = valid_payload();
    payload["favorite_book_isbn"] = json!("missing");

    app.post("/api/authors")
        .json(&payload)
        .await
        .assert_unprocessable()
        .assert_invalid(&["favorite_book_isbn"]);

    Ok(())
}

#[laravel::test]
async fn a_duplicate_value_is_rejected(app: Application) -> laravel::Result<()> {
    let payload = valid_payload();

    app.post("/api/authors").json(&payload).await.assert_created();
    app.post("/api/authors")
        .json(&payload)
        .await
        .assert_unprocessable()
        .assert_invalid(&["email"]);

    let author = Author::query().first_or_fail().await?;
    app.patch(format!("/api/authors/{}", author.id))
        .json(&payload)
        .await
        .assert_ok();

    Ok(())
}

#[laravel::test]
async fn an_existing_author_is_updated(app: Application) -> laravel::Result<()> {
    let author = Author::factory().create().await?;
    let changes = json!({ "fullName": "Changed" });

    app.patch(format!("/api/authors/{}", author.id))
        .json(&changes)
        .await
        .assert_ok()
        .assert_json(&changes);
    app.get(format!("/api/authors/{}", author.id))
        .await
        .assert_ok()
        .assert_json(&changes);

    Ok(())
}

#[laravel::test]
async fn an_invalid_update_is_rejected(app: Application) -> laravel::Result<()> {
    let author = Author::factory().create().await?;

    app.patch(format!("/api/authors/{}", author.id))
        .json(json!({ "fullName": null }))
        .await
        .assert_unprocessable()
        .assert_invalid(&["fullName"]);

    Ok(())
}

#[laravel::test]
async fn an_existing_author_is_deleted(app: Application) -> laravel::Result<()> {
    let author = Author::factory().create().await?;

    app.delete(format!("/api/authors/{}", author.id))
        .await
        .assert_no_content();

    app.assert_model_missing(&author).await;

    Ok(())
}
