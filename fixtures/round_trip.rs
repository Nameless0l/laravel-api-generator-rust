use app::models::{Author, Book, Branch, Category, Post, User, Video};
use laravel::testing::prelude::*;
use serde_json::Value;

async fn assert_filters(app: &Application, route: &str, payloads: [Value; 2]) {
    let mut rows = Vec::new();
    for payload in &payloads {
        let response = app.post(format!("/api/{route}")).json(payload).await;
        rows.push(response.assert_created().json());
    }
    for column in payloads[0].as_object().unwrap().keys() {
        let shown = &rows[0][column];
        if shown.is_object() {
            continue;
        }
        let text = shown.as_str().map_or_else(|| shown.to_string(), str::to_string);
        app.get(format!("/api/{route}?filter[{column}]={}", text.replace(' ', "%20")))
            .await
            .assert_ok()
            .assert_json_count_at("data", 1)
            .assert_json_path(&format!("data.0.{column}"), shown);
    }
}

#[laravel::test]
async fn a_shown_post_can_be_found_by_each_of_its_values(app: Application) -> laravel::Result<()> {
    let categories = Category::factory().count(2).create().await?;
    let first = json!({
        "category_id": categories[0].id,
        "title": "First post",
        "content": "Some text",
        "status": "published",
        "views": 7,
        "price": "1.50",
        "published_on": "2026-01-31",
        "featured": true,
    });
    let second = json!({
        "category_id": categories[1].id,
        "title": "Second post",
        "content": "Another text",
        "status": "draft",
        "views": 8,
        "price": "2.50",
        "published_on": "2026-02-01",
        "featured": false,
    });

    assert_filters(&app, "posts", [first, second]).await;

    Ok(())
}

#[laravel::test]
async fn a_shown_book_can_be_found_by_each_of_its_values(app: Application) -> laravel::Result<()> {
    let authors = Author::factory().count(2).create().await?;
    let first = json!({
        "isbn": "0000000000001",
        "author_id": authors[0].id,
        "title": "First book",
        "pages": 10,
        "weight": 0.25,
        "price": "1500000.90",
        "lent": true,
        "printed_at": "2026-01-31T09:30:00Z",
        "barcode": "0190d1e4-8f3a-7c2b-9d4e-5f6a7b8c9d01",
        "details": { "shelf": 1 },
    });
    let second = json!({
        "isbn": "0000000000002",
        "author_id": authors[1].id,
        "title": "Second book",
        "pages": 20,
        "weight": 0.5,
        "price": "19.90",
        "lent": false,
        "printed_at": "2026-02-01T09:30:00Z",
        "barcode": "0190d1e4-8f3a-7c2b-9d4e-5f6a7b8c9d02",
        "details": { "shelf": 2 },
    });

    assert_filters(&app, "books", [first, second]).await;

    Ok(())
}

#[laravel::test]
async fn a_shown_loan_can_be_found_by_each_of_its_values(app: Application) -> laravel::Result<()> {
    let books = Book::factory().count(2).create().await?;
    let branches = Branch::factory().count(2).create().await?;
    let readers = User::factory().count(2).create().await?;
    let first = json!({
        "book_isbn": books[0].isbn,
        "branch_uuid": branches[0].uuid,
        "reader_id": readers[0].id,
        "status": "Late fee",
        "due_on": "2026-03-31",
        "returned_at": "2026-04-01T18:00:00Z",
    });
    let second = json!({
        "book_isbn": books[1].isbn,
        "branch_uuid": branches[1].uuid,
        "reader_id": readers[1].id,
        "status": "2nd-notice",
        "due_on": "2026-05-31",
        "returned_at": "2026-06-01T18:00:00Z",
    });

    assert_filters(&app, "loans", [first, second]).await;

    Ok(())
}

#[laravel::test]
async fn a_shown_branch_can_be_found_by_each_of_its_values(app: Application) -> laravel::Result<()> {
    let managers = User::factory().count(2).create().await?;
    let first = json!({
        "manager_id": managers[0].id,
        "name": "North side",
        "address": "1 North Street",
        "opens_at": "09:30:00",
        "closes_at": "18:00:00",
    });
    let second = json!({
        "manager_id": managers[1].id,
        "name": "South side",
        "address": "2 South Street",
        "opens_at": "10:00:00",
        "closes_at": "19:00:00",
    });

    assert_filters(&app, "branches", [first, second]).await;

    Ok(())
}

#[laravel::test]
async fn a_shown_comment_can_be_found_by_its_parent(app: Application) -> laravel::Result<()> {
    let post = Post::factory().create().await?;
    let videos = Video::factory().count(2).create().await?;
    let video = videos.iter().find(|video| video.id != post.id).unwrap();
    let first = json!({ "body": "On a post", "commentable_type": "post", "commentable_id": post.id });
    let second = json!({ "body": "On a video", "commentable_type": "video", "commentable_id": video.id });

    assert_filters(&app, "comments", [first, second]).await;

    Ok(())
}

#[laravel::test]
async fn a_shown_note_can_be_found_by_its_parents(app: Application) -> laravel::Result<()> {
    let branch = Branch::factory().create().await?;
    let book = Book::factory().create().await?;
    let first = json!({
        "body": "On a branch and a book",
        "subject_type": "branch",
        "subject_id": branch.uuid,
        "source_type": "book",
        "source_id": book.isbn,
    });
    let second = json!({ "body": "On nothing" });

    assert_filters(&app, "notes", [first, second]).await;

    Ok(())
}

#[laravel::test]
async fn an_unusable_filter_does_not_cancel_the_others(app: Application) -> laravel::Result<()> {
    let posts = Post::factory().count(3).create().await?;

    app.get(format!("/api/posts?filter[status]=bogus&filter[id]={}", posts[1].id))
        .await
        .assert_ok()
        .assert_json_count_at("data", 1)
        .assert_json_path("data.0.id", posts[1].id);

    Ok(())
}

#[laravel::test]
async fn sorts_apply_in_order(app: Application) -> laravel::Result<()> {
    let category = Category::factory().create().await?;
    for (title, views) in [("a", 1), ("b", 2), ("c", 2)] {
        let post = json!({ "category_id": category.id, "title": title, "views": views });
        app.post("/api/posts").json(post).await.assert_created();
    }

    app.get("/api/posts?sort=-views,-title")
        .await
        .assert_ok()
        .assert_json_path("data.0.title", "c")
        .assert_json_path("data.1.title", "b")
        .assert_json_path("data.2.title", "a");

    Ok(())
}
