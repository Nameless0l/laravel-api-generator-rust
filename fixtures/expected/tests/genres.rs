use app::models::{Book, Genre};
use laravel::testing::prelude::*;

fn valid_payload() -> serde_json::Value {
    json!({
        "label": "Sample",
    })
}

#[laravel::test]
async fn genres_are_listed_with_pagination(app: Application) -> laravel::Result<()> {
    Genre::factory().count(3).create().await?;

    app.get("/api/genres")
        .await
        .assert_ok()
        .assert_json_count_at("data", 3)
        .assert_json_path("total", 3);

    Ok(())
}

#[laravel::test]
async fn a_filter_narrows_the_list(app: Application) -> laravel::Result<()> {
    let genres = Genre::factory().count(3).create().await?;
    let genre = &genres[1];

    app.get(format!("/api/genres?filter[code]={}", genre.code))
        .await
        .assert_ok()
        .assert_json_count_at("data", 1)
        .assert_json_path("data.0.code", genre.code);

    Ok(())
}

#[laravel::test]
async fn unusable_filters_are_ignored(app: Application) -> laravel::Result<()> {
    Genre::factory().count(2).create().await?;

    app.get("/api/genres?filter[not_a_column]=1")
        .await
        .assert_ok()
        .assert_json_count_at("data", 2);
    app.get("/api/genres?filter[code]=invalid")
        .await
        .assert_ok()
        .assert_json_count_at("data", 2);

    Ok(())
}

#[laravel::test]
async fn sort_orders_the_list(app: Application) -> laravel::Result<()> {
    let genres = Genre::factory().count(2).create().await?;
    let mut expected: Vec<_> = genres.into_iter().map(|genre| genre.code).collect();
    expected.sort();

    app.get("/api/genres?sort=code")
        .await
        .assert_ok()
        .assert_json_path("data.0.code", expected[0]);
    app.get("/api/genres?sort=-code")
        .await
        .assert_ok()
        .assert_json_path("data.0.code", expected[1]);

    Ok(())
}

#[laravel::test]
async fn per_page_is_clamped(app: Application) -> laravel::Result<()> {
    Genre::factory().count(2).create().await?;

    app.get("/api/genres?per_page=1")
        .await
        .assert_ok()
        .assert_json_count_at("data", 1);
    app.get("/api/genres?per_page=500")
        .await
        .assert_ok()
        .assert_json_path("per_page", 100);
    app.get("/api/genres?per_page=-5")
        .await
        .assert_ok()
        .assert_json_path("per_page", 1);

    Ok(())
}

#[laravel::test]
async fn page_links_keep_the_query_string(app: Application) -> laravel::Result<()> {
    Genre::factory().count(2).create().await?;

    app.get("/api/genres?sort=code&per_page=1")
        .await
        .assert_ok()
        .assert_json_path_where("next_page_url", |url: String| {
            url.contains("sort=code") && url.contains("per_page=1")
        });

    Ok(())
}

#[laravel::test]
async fn a_single_genre_is_shown(app: Application) -> laravel::Result<()> {
    let genre = Genre::factory().create().await?;

    app.get(format!("/api/genres/{}", genre.code))
        .await
        .assert_ok()
        .assert_json_path("code", genre.code);

    Ok(())
}

#[laravel::test]
async fn a_missing_genre_is_not_found(app: Application) {
    app.get("/api/genres/0").await.assert_not_found();
}

#[laravel::test]
async fn a_new_genre_is_created(app: Application) -> laravel::Result<()> {
    let payload = valid_payload();

    let created = app.post("/api/genres").json(&payload).await.assert_created().json();
    app.get(format!("/api/genres/{}", created["code"]))
        .await
        .assert_ok()
        .assert_json(&payload);

    Ok(())
}

#[laravel::test]
async fn missing_fields_are_rejected(app: Application) {
    app.post("/api/genres")
        .json(json!({}))
        .await
        .assert_unprocessable()
        .assert_invalid(&["label"]);
}

#[laravel::test]
async fn an_unknown_parent_is_rejected(app: Application) -> laravel::Result<()> {
    let mut payload = valid_payload();
    payload["parent_code"] = json!(0);

    app.post("/api/genres")
        .json(&payload)
        .await
        .assert_unprocessable()
        .assert_invalid(&["parent_code"]);

    Ok(())
}

#[laravel::test]
async fn a_duplicate_value_is_rejected(app: Application) -> laravel::Result<()> {
    let payload = valid_payload();

    app.post("/api/genres").json(&payload).await.assert_created();
    app.post("/api/genres")
        .json(&payload)
        .await
        .assert_unprocessable()
        .assert_invalid(&["label"]);

    let genre = Genre::query().first_or_fail().await?;
    app.patch(format!("/api/genres/{}", genre.code))
        .json(&payload)
        .await
        .assert_ok();

    Ok(())
}

#[laravel::test]
async fn books_are_synced(app: Application) -> laravel::Result<()> {
    let related = Book::factory().count(2).create().await?;
    let mut payload = valid_payload();
    payload["book_ids"] = json!([related[0].isbn, related[1].isbn]);

    let created = app.post("/api/genres").json(&payload).await.assert_created().json();
    app.assert_database_count("book_genre", 2).await;

    app.patch(format!("/api/genres/{}", created["code"]))
        .json(json!({ "book_ids": [related[0].isbn] }))
        .await
        .assert_ok();
    app.assert_database_count("book_genre", 1).await;
    app.assert_database_has("book_genre", json!({ "book_isbn": related[0].isbn }))
        .await;

    Ok(())
}

#[laravel::test]
async fn an_existing_genre_is_updated(app: Application) -> laravel::Result<()> {
    let genre = Genre::factory().create().await?;
    let changes = json!({ "label": "Changed" });

    app.patch(format!("/api/genres/{}", genre.code))
        .json(&changes)
        .await
        .assert_ok()
        .assert_json(&changes);
    app.get(format!("/api/genres/{}", genre.code))
        .await
        .assert_ok()
        .assert_json(&changes);

    Ok(())
}

#[laravel::test]
async fn an_invalid_update_is_rejected(app: Application) -> laravel::Result<()> {
    let genre = Genre::factory().create().await?;

    app.patch(format!("/api/genres/{}", genre.code))
        .json(json!({ "parent_code": "invalid" }))
        .await
        .assert_unprocessable()
        .assert_invalid(&["parent_code"]);

    Ok(())
}

#[laravel::test]
async fn an_existing_genre_is_deleted(app: Application) -> laravel::Result<()> {
    let genre = Genre::factory().create().await?;

    app.delete(format!("/api/genres/{}", genre.code))
        .await
        .assert_no_content();

    app.assert_model_missing(&genre).await;

    Ok(())
}
