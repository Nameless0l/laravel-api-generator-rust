use app::models::{Author, Book, Genre};
use laravel::testing::prelude::*;

async fn valid_payload() -> laravel::Result<serde_json::Value> {
    let author = Author::factory().create().await?;

    Ok(json!({
        "isbn": "0000000000000",
        "author_id": author.id,
        "title": "Sample",
        "pages": 1,
        "weight": 1.5,
        "price": "9.99",
        "lent": true,
        "printed_at": "2026-01-31T09:30:00Z",
        "barcode": "0190d1e4-8f3a-7c2b-9d4e-5f6a7b8c9d0e",
        "details": { "key": "value" },
    }))
}

#[laravel::test]
async fn books_are_listed_with_pagination(app: Application) -> laravel::Result<()> {
    Book::factory().count(3).create().await?;

    app.get("/api/books")
        .await
        .assert_ok()
        .assert_json_count_at("data", 3)
        .assert_json_path("total", 3);

    Ok(())
}

#[laravel::test]
async fn a_filter_narrows_the_list(app: Application) -> laravel::Result<()> {
    let books = Book::factory().count(3).create().await?;
    let book = &books[1];

    app.get(format!("/api/books?filter[isbn]={}", book.isbn))
        .await
        .assert_ok()
        .assert_json_count_at("data", 1)
        .assert_json_path("data.0.isbn", &book.isbn);

    Ok(())
}

#[laravel::test]
async fn unusable_filters_are_ignored(app: Application) -> laravel::Result<()> {
    Book::factory().count(2).create().await?;

    app.get("/api/books?filter[not_a_column]=1")
        .await
        .assert_ok()
        .assert_json_count_at("data", 2);

    Ok(())
}

#[laravel::test]
async fn sort_orders_the_list(app: Application) -> laravel::Result<()> {
    let books = Book::factory().count(2).create().await?;
    let mut expected: Vec<_> = books.into_iter().map(|book| book.isbn).collect();
    expected.sort();

    app.get("/api/books?sort=isbn")
        .await
        .assert_ok()
        .assert_json_path("data.0.isbn", &expected[0]);
    app.get("/api/books?sort=-isbn")
        .await
        .assert_ok()
        .assert_json_path("data.0.isbn", &expected[1]);

    Ok(())
}

#[laravel::test]
async fn per_page_is_clamped(app: Application) -> laravel::Result<()> {
    Book::factory().count(2).create().await?;

    app.get("/api/books?per_page=1")
        .await
        .assert_ok()
        .assert_json_count_at("data", 1);
    app.get("/api/books?per_page=500")
        .await
        .assert_ok()
        .assert_json_path("per_page", 100);
    app.get("/api/books?per_page=-5")
        .await
        .assert_ok()
        .assert_json_path("per_page", 1);

    Ok(())
}

#[laravel::test]
async fn page_links_keep_the_query_string(app: Application) -> laravel::Result<()> {
    Book::factory().count(2).create().await?;

    app.get("/api/books?sort=isbn&per_page=1")
        .await
        .assert_ok()
        .assert_json_path_where("next_page_url", |url: String| {
            url.contains("sort=isbn") && url.contains("per_page=1")
        });

    Ok(())
}

#[laravel::test]
async fn a_single_book_is_shown(app: Application) -> laravel::Result<()> {
    let book = Book::factory().create().await?;

    app.get(format!("/api/books/{}", book.isbn))
        .await
        .assert_ok()
        .assert_json_path("isbn", &book.isbn);

    Ok(())
}

#[laravel::test]
async fn a_missing_book_is_not_found(app: Application) {
    app.get("/api/books/missing").await.assert_not_found();
}

#[laravel::test]
async fn a_new_book_is_created(app: Application) -> laravel::Result<()> {
    let payload = valid_payload().await?;

    let created = app.post("/api/books").json(&payload).await.assert_created().json();
    let key = created["isbn"].as_str().unwrap_or_default();
    app.get(format!("/api/books/{key}"))
        .await
        .assert_ok()
        .assert_json(&payload);

    Ok(())
}

#[laravel::test]
async fn missing_fields_are_rejected(app: Application) {
    app.post("/api/books")
        .json(json!({}))
        .await
        .assert_unprocessable()
        .assert_invalid(&[
            "isbn",
            "author_id",
            "title",
            "pages",
            "weight",
            "price",
            "lent",
            "printed_at",
            "barcode",
            "details",
        ]);
}

#[laravel::test]
async fn an_unknown_parent_is_rejected(app: Application) -> laravel::Result<()> {
    let mut payload = valid_payload().await?;
    payload["author_id"] = json!(0);

    app.post("/api/books")
        .json(&payload)
        .await
        .assert_unprocessable()
        .assert_invalid(&["author_id"]);

    Ok(())
}

#[laravel::test]
async fn a_duplicate_value_is_rejected(app: Application) -> laravel::Result<()> {
    let payload = valid_payload().await?;

    app.post("/api/books").json(&payload).await.assert_created();
    app.post("/api/books")
        .json(&payload)
        .await
        .assert_unprocessable()
        .assert_invalid(&["isbn", "barcode"]);

    let book = Book::query().first_or_fail().await?;
    app.patch(format!("/api/books/{}", book.isbn))
        .json(&payload)
        .await
        .assert_ok();

    Ok(())
}

#[laravel::test]
async fn genres_are_synced(app: Application) -> laravel::Result<()> {
    let related = Genre::factory().count(2).create().await?;
    let mut payload = valid_payload().await?;
    payload["genre_ids"] = json!([related[0].code, related[1].code]);

    let created = app.post("/api/books").json(&payload).await.assert_created().json();
    app.assert_database_count("book_genre", 2).await;

    let key = created["isbn"].as_str().unwrap_or_default();
    app.patch(format!("/api/books/{key}"))
        .json(json!({ "genre_ids": [related[0].code] }))
        .await
        .assert_ok();
    app.assert_database_count("book_genre", 1).await;
    app.assert_database_has("book_genre", json!({ "genre_code": related[0].code }))
        .await;

    Ok(())
}

#[laravel::test]
async fn side_genres_are_synced(app: Application) -> laravel::Result<()> {
    let related = Genre::factory().count(2).create().await?;
    let mut payload = valid_payload().await?;
    payload["side_genre_ids"] = json!([related[0].code, related[1].code]);

    let created = app.post("/api/books").json(&payload).await.assert_created().json();
    app.assert_database_count("book_side_genre", 2).await;

    let key = created["isbn"].as_str().unwrap_or_default();
    app.patch(format!("/api/books/{key}"))
        .json(json!({ "side_genre_ids": [related[0].code] }))
        .await
        .assert_ok();
    app.assert_database_count("book_side_genre", 1).await;
    app.assert_database_has("book_side_genre", json!({ "genre_code": related[0].code }))
        .await;

    Ok(())
}

#[laravel::test]
async fn an_existing_book_is_updated(app: Application) -> laravel::Result<()> {
    let book = Book::factory().create().await?;
    let changes = json!({ "title": "Changed" });

    app.patch(format!("/api/books/{}", book.isbn))
        .json(&changes)
        .await
        .assert_ok()
        .assert_json(&changes);
    app.get(format!("/api/books/{}", book.isbn))
        .await
        .assert_ok()
        .assert_json(&changes);

    Ok(())
}

#[laravel::test]
async fn an_invalid_update_is_rejected(app: Application) -> laravel::Result<()> {
    let book = Book::factory().create().await?;

    app.patch(format!("/api/books/{}", book.isbn))
        .json(json!({ "author_id": null }))
        .await
        .assert_unprocessable()
        .assert_invalid(&["author_id"]);

    Ok(())
}

#[laravel::test]
async fn an_existing_book_is_deleted(app: Application) -> laravel::Result<()> {
    let book = Book::factory().create().await?;

    app.delete(format!("/api/books/{}", book.isbn))
        .await
        .assert_no_content();

    app.assert_model_missing(&book).await;

    Ok(())
}
