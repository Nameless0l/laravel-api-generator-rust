use app::models::{Category, Post, Tag};
use laravel::testing::prelude::*;

async fn valid_payload() -> laravel::Result<serde_json::Value> {
    let category = Category::factory().create().await?;

    Ok(json!({
        "category_id": category.id,
        "title": "Sample",
        "content": "Sample",
        "status": "published",
        "views": 1,
        "price": "9.99",
        "published_on": "2026-01-31",
        "meta": { "key": "value" },
        "featured": true,
    }))
}

#[laravel::test]
async fn posts_are_listed_with_pagination(app: Application) -> laravel::Result<()> {
    Post::factory().count(3).create().await?;

    app.get("/api/posts")
        .await
        .assert_ok()
        .assert_json_count_at("data", 3)
        .assert_json_path("total", 3);

    Ok(())
}

#[laravel::test]
async fn a_filter_narrows_the_list(app: Application) -> laravel::Result<()> {
    let posts = Post::factory().count(3).create().await?;
    let post = &posts[1];

    app.get(format!("/api/posts?filter[id]={}", post.id))
        .await
        .assert_ok()
        .assert_json_count_at("data", 1)
        .assert_json_path("data.0.id", post.id);

    Ok(())
}

#[laravel::test]
async fn unusable_filters_are_ignored(app: Application) -> laravel::Result<()> {
    Post::factory().count(2).create().await?;

    app.get("/api/posts?filter[not_a_column]=1")
        .await
        .assert_ok()
        .assert_json_count_at("data", 2);
    app.get("/api/posts?filter[id]=invalid")
        .await
        .assert_ok()
        .assert_json_count_at("data", 2);

    Ok(())
}

#[laravel::test]
async fn sort_orders_the_list(app: Application) -> laravel::Result<()> {
    let posts = Post::factory().count(2).create().await?;
    let mut expected: Vec<_> = posts.into_iter().map(|post| post.id).collect();
    expected.sort();

    app.get("/api/posts?sort=id")
        .await
        .assert_ok()
        .assert_json_path("data.0.id", expected[0]);
    app.get("/api/posts?sort=-id")
        .await
        .assert_ok()
        .assert_json_path("data.0.id", expected[1]);

    Ok(())
}

#[laravel::test]
async fn per_page_is_clamped(app: Application) -> laravel::Result<()> {
    Post::factory().count(2).create().await?;

    app.get("/api/posts?per_page=1")
        .await
        .assert_ok()
        .assert_json_count_at("data", 1);
    app.get("/api/posts?per_page=500")
        .await
        .assert_ok()
        .assert_json_path("per_page", 100);
    app.get("/api/posts?per_page=-5")
        .await
        .assert_ok()
        .assert_json_path("per_page", 1);

    Ok(())
}

#[laravel::test]
async fn page_links_keep_the_query_string(app: Application) -> laravel::Result<()> {
    Post::factory().count(2).create().await?;

    app.get("/api/posts?sort=id&per_page=1")
        .await
        .assert_ok()
        .assert_json_path_where("next_page_url", |url: String| {
            url.contains("sort=id") && url.contains("per_page=1")
        });

    Ok(())
}

#[laravel::test]
async fn a_single_post_is_shown(app: Application) -> laravel::Result<()> {
    let post = Post::factory().create().await?;

    app.get(format!("/api/posts/{}", post.id))
        .await
        .assert_ok()
        .assert_json_path("id", post.id);

    Ok(())
}

#[laravel::test]
async fn a_missing_post_is_not_found(app: Application) {
    app.get("/api/posts/0").await.assert_not_found();
}

#[laravel::test]
async fn a_new_post_is_created(app: Application) -> laravel::Result<()> {
    let payload = valid_payload().await?;

    app.post("/api/posts").json(&payload).await.assert_created();

    let stored = json!({
        "category_id": payload["category_id"],
        "title": payload["title"],
        "content": payload["content"],
        "status": payload["status"],
        "views": payload["views"],
        "featured": payload["featured"],
    });
    app.assert_database_has("posts", stored).await;

    Ok(())
}

#[laravel::test]
async fn missing_fields_are_rejected(app: Application) {
    app.post("/api/posts")
        .json(json!({}))
        .await
        .assert_unprocessable()
        .assert_invalid(&["category_id", "title"]);
}

#[laravel::test]
async fn an_unknown_parent_is_rejected(app: Application) -> laravel::Result<()> {
    let mut payload = valid_payload().await?;
    payload["category_id"] = json!(0);

    app.post("/api/posts")
        .json(&payload)
        .await
        .assert_unprocessable()
        .assert_invalid(&["category_id"]);

    Ok(())
}

#[laravel::test]
async fn an_invalid_choice_is_rejected(app: Application) -> laravel::Result<()> {
    let mut payload = valid_payload().await?;
    payload["status"] = json!("not-a-choice");

    app.post("/api/posts")
        .json(&payload)
        .await
        .assert_unprocessable()
        .assert_invalid(&["status"]);

    Ok(())
}

#[laravel::test]
async fn tags_are_synced(app: Application) -> laravel::Result<()> {
    let related = Tag::factory().count(2).create().await?;
    let mut payload = valid_payload().await?;
    payload["tag_ids"] = json!([related[0].id, related[1].id]);

    app.post("/api/posts").json(&payload).await.assert_created();
    app.assert_database_count("post_tag", 2).await;

    let post = Post::query().first_or_fail().await?;
    app.patch(format!("/api/posts/{}", post.id))
        .json(json!({ "tag_ids": [related[0].id] }))
        .await
        .assert_ok();
    app.assert_database_count("post_tag", 1).await;
    app.assert_database_has("post_tag", json!({ "tag_id": related[0].id }))
        .await;

    Ok(())
}

#[laravel::test]
async fn an_existing_post_is_updated(app: Application) -> laravel::Result<()> {
    let post = Post::factory().create().await?;

    app.patch(format!("/api/posts/{}", post.id))
        .json(json!({ "title": "Changed" }))
        .await
        .assert_ok()
        .assert_json_path("title", "Changed");

    app.assert_database_has("posts", json!({ "title": "Changed" })).await;

    Ok(())
}

#[laravel::test]
async fn an_invalid_update_is_rejected(app: Application) -> laravel::Result<()> {
    let post = Post::factory().create().await?;

    app.patch(format!("/api/posts/{}", post.id))
        .json(json!({ "category_id": null }))
        .await
        .assert_unprocessable()
        .assert_invalid(&["category_id"]);

    Ok(())
}

#[laravel::test]
async fn an_existing_post_is_deleted(app: Application) -> laravel::Result<()> {
    let post = Post::factory().create().await?;

    app.delete(format!("/api/posts/{}", post.id)).await.assert_no_content();

    app.assert_model_missing(&post).await;

    Ok(())
}
