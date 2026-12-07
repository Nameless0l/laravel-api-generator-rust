use app::models::{Comment, Post, Video};
use laravel::testing::prelude::*;

async fn valid_payload() -> laravel::Result<serde_json::Value> {
    let commentable = Post::factory().create().await?;

    Ok(json!({
        "body": "Sample",
        "commentable_type": "post",
        "commentable_id": commentable.id,
    }))
}

#[laravel::test]
async fn comments_are_listed_with_pagination(app: Application) -> laravel::Result<()> {
    Comment::factory().count(3).create().await?;

    app.get("/api/comments")
        .await
        .assert_ok()
        .assert_json_count_at("data", 3)
        .assert_json_path("total", 3);

    Ok(())
}

#[laravel::test]
async fn a_filter_narrows_the_list(app: Application) -> laravel::Result<()> {
    let comments = Comment::factory().count(3).create().await?;
    let comment = &comments[1];

    app.get(format!("/api/comments?filter[id]={}", comment.id))
        .await
        .assert_ok()
        .assert_json_count_at("data", 1)
        .assert_json_path("data.0.id", comment.id);

    Ok(())
}

#[laravel::test]
async fn unusable_filters_are_ignored(app: Application) -> laravel::Result<()> {
    Comment::factory().count(2).create().await?;

    app.get("/api/comments?filter[not_a_column]=1")
        .await
        .assert_ok()
        .assert_json_count_at("data", 2);
    app.get("/api/comments?filter[id]=invalid")
        .await
        .assert_ok()
        .assert_json_count_at("data", 2);

    Ok(())
}

#[laravel::test]
async fn sort_orders_the_list(app: Application) -> laravel::Result<()> {
    let comments = Comment::factory().count(2).create().await?;
    let mut expected: Vec<_> = comments.into_iter().map(|comment| comment.id).collect();
    expected.sort();

    app.get("/api/comments?sort=id")
        .await
        .assert_ok()
        .assert_json_path("data.0.id", expected[0]);
    app.get("/api/comments?sort=-id")
        .await
        .assert_ok()
        .assert_json_path("data.0.id", expected[1]);

    Ok(())
}

#[laravel::test]
async fn per_page_is_clamped(app: Application) -> laravel::Result<()> {
    Comment::factory().count(2).create().await?;

    app.get("/api/comments?per_page=1")
        .await
        .assert_ok()
        .assert_json_count_at("data", 1);
    app.get("/api/comments?per_page=500")
        .await
        .assert_ok()
        .assert_json_path("per_page", 100);
    app.get("/api/comments?per_page=-5")
        .await
        .assert_ok()
        .assert_json_path("per_page", 1);

    Ok(())
}

#[laravel::test]
async fn page_links_keep_the_query_string(app: Application) -> laravel::Result<()> {
    Comment::factory().count(2).create().await?;

    app.get("/api/comments?sort=id&per_page=1")
        .await
        .assert_ok()
        .assert_json_path_where("next_page_url", |url: String| {
            url.contains("sort=id") && url.contains("per_page=1")
        });

    Ok(())
}

#[laravel::test]
async fn a_single_comment_is_shown(app: Application) -> laravel::Result<()> {
    let comment = Comment::factory().create().await?;

    app.get(format!("/api/comments/{}", comment.id))
        .await
        .assert_ok()
        .assert_json_path("id", comment.id);

    Ok(())
}

#[laravel::test]
async fn a_missing_comment_is_not_found(app: Application) {
    app.get("/api/comments/0").await.assert_not_found();
}

#[laravel::test]
async fn a_new_comment_is_created(app: Application) -> laravel::Result<()> {
    let payload = valid_payload().await?;

    app.post("/api/comments").json(&payload).await.assert_created();

    let stored = json!({
        "body": payload["body"],
        "commentable_type": payload["commentable_type"],
        "commentable_id": payload["commentable_id"],
    });
    app.assert_database_has("comments", stored).await;

    Ok(())
}

#[laravel::test]
async fn missing_fields_are_rejected(app: Application) {
    app.post("/api/comments")
        .json(json!({}))
        .await
        .assert_unprocessable()
        .assert_invalid(&["body"]);
}

#[laravel::test]
async fn an_unknown_commentable_id_is_rejected(app: Application) -> laravel::Result<()> {
    let mut payload = valid_payload().await?;
    payload["commentable_type"] = json!("post");
    payload["commentable_id"] = json!(0);

    app.post("/api/comments")
        .json(&payload)
        .await
        .assert_unprocessable()
        .assert_invalid(&["commentable_id"]);

    Ok(())
}

#[laravel::test]
async fn an_incomplete_commentable_is_rejected(app: Application) -> laravel::Result<()> {
    let comment = Comment::factory().create().await?;
    let mut payload = valid_payload().await?;
    payload["commentable_type"] = json!("post");
    payload["commentable_id"] = json!(null);

    app.post("/api/comments")
        .json(&payload)
        .await
        .assert_unprocessable()
        .assert_invalid(&["commentable_id"]);
    app.patch(format!("/api/comments/{}", comment.id))
        .json(json!({ "commentable_type": "post" }))
        .await
        .assert_unprocessable()
        .assert_invalid(&["commentable_id"]);

    Ok(())
}

#[laravel::test]
async fn the_commentable_is_changed_then_emptied(app: Application) -> laravel::Result<()> {
    let comment = Comment::factory().create().await?;
    let related = Video::factory().count(2).create().await?;

    for payload in [
        json!({ "commentable_type": "video", "commentable_id": related[1].id }),
        json!({ "commentable_type": null, "commentable_id": null }),
    ] {
        app.patch(format!("/api/comments/{}", comment.id))
            .json(&payload)
            .await
            .assert_ok()
            .assert_json(&payload);
        app.get(format!("/api/comments/{}", comment.id))
            .await
            .assert_ok()
            .assert_json(&payload);
    }

    Ok(())
}

#[laravel::test]
async fn an_existing_comment_is_updated(app: Application) -> laravel::Result<()> {
    let comment = Comment::factory().create().await?;

    app.patch(format!("/api/comments/{}", comment.id))
        .json(json!({ "body": "Changed" }))
        .await
        .assert_ok()
        .assert_json_path("body", "Changed");

    app.assert_database_has("comments", json!({ "body": "Changed" })).await;

    Ok(())
}

#[laravel::test]
async fn an_invalid_update_is_rejected(app: Application) -> laravel::Result<()> {
    let comment = Comment::factory().create().await?;

    app.patch(format!("/api/comments/{}", comment.id))
        .json(json!({ "body": null }))
        .await
        .assert_unprocessable()
        .assert_invalid(&["body"]);

    Ok(())
}

#[laravel::test]
async fn an_existing_comment_is_deleted(app: Application) -> laravel::Result<()> {
    let comment = Comment::factory().create().await?;

    app.delete(format!("/api/comments/{}", comment.id))
        .await
        .assert_no_content();

    app.assert_model_missing(&comment).await;

    Ok(())
}
