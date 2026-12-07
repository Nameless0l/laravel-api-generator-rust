use app::models::{Post, Tag};
use laravel::testing::prelude::*;

fn valid_payload() -> serde_json::Value {
    json!({
        "name": "Sample",
    })
}

#[laravel::test]
async fn tags_are_listed_with_pagination(app: Application) -> laravel::Result<()> {
    Tag::factory().count(3).create().await?;

    app.get("/api/tags")
        .await
        .assert_ok()
        .assert_json_count_at("data", 3)
        .assert_json_path("total", 3);

    Ok(())
}

#[laravel::test]
async fn a_filter_narrows_the_list(app: Application) -> laravel::Result<()> {
    let tags = Tag::factory().count(3).create().await?;
    let tag = &tags[1];

    app.get(format!("/api/tags?filter[id]={}", tag.id))
        .await
        .assert_ok()
        .assert_json_count_at("data", 1)
        .assert_json_path("data.0.id", tag.id);

    Ok(())
}

#[laravel::test]
async fn unusable_filters_are_ignored(app: Application) -> laravel::Result<()> {
    Tag::factory().count(2).create().await?;

    app.get("/api/tags?filter[not_a_column]=1")
        .await
        .assert_ok()
        .assert_json_count_at("data", 2);
    app.get("/api/tags?filter[id]=invalid")
        .await
        .assert_ok()
        .assert_json_count_at("data", 2);

    Ok(())
}

#[laravel::test]
async fn sort_orders_the_list(app: Application) -> laravel::Result<()> {
    let tags = Tag::factory().count(2).create().await?;
    let mut expected: Vec<_> = tags.into_iter().map(|tag| tag.id).collect();
    expected.sort();

    app.get("/api/tags?sort=id")
        .await
        .assert_ok()
        .assert_json_path("data.0.id", expected[0]);
    app.get("/api/tags?sort=-id")
        .await
        .assert_ok()
        .assert_json_path("data.0.id", expected[1]);

    Ok(())
}

#[laravel::test]
async fn per_page_is_clamped(app: Application) -> laravel::Result<()> {
    Tag::factory().count(2).create().await?;

    app.get("/api/tags?per_page=1")
        .await
        .assert_ok()
        .assert_json_count_at("data", 1);
    app.get("/api/tags?per_page=500")
        .await
        .assert_ok()
        .assert_json_path("per_page", 100);
    app.get("/api/tags?per_page=-5")
        .await
        .assert_ok()
        .assert_json_path("per_page", 1);

    Ok(())
}

#[laravel::test]
async fn page_links_keep_the_query_string(app: Application) -> laravel::Result<()> {
    Tag::factory().count(2).create().await?;

    app.get("/api/tags?sort=id&per_page=1")
        .await
        .assert_ok()
        .assert_json_path_where("next_page_url", |url: String| {
            url.contains("sort=id") && url.contains("per_page=1")
        });

    Ok(())
}

#[laravel::test]
async fn a_single_tag_is_shown(app: Application) -> laravel::Result<()> {
    let tag = Tag::factory().create().await?;

    app.get(format!("/api/tags/{}", tag.id))
        .await
        .assert_ok()
        .assert_json_path("id", tag.id);

    Ok(())
}

#[laravel::test]
async fn a_missing_tag_is_not_found(app: Application) {
    app.get("/api/tags/0").await.assert_not_found();
}

#[laravel::test]
async fn a_new_tag_is_created(app: Application) -> laravel::Result<()> {
    let payload = valid_payload();

    let created = app.post("/api/tags").json(&payload).await.assert_created().json();
    app.get(format!("/api/tags/{}", created["id"]))
        .await
        .assert_ok()
        .assert_json(&payload);

    Ok(())
}

#[laravel::test]
async fn missing_fields_are_rejected(app: Application) {
    app.post("/api/tags")
        .json(json!({}))
        .await
        .assert_unprocessable()
        .assert_invalid(&["name"]);
}

#[laravel::test]
async fn a_duplicate_value_is_rejected(app: Application) -> laravel::Result<()> {
    let payload = valid_payload();

    app.post("/api/tags").json(&payload).await.assert_created();
    app.post("/api/tags")
        .json(&payload)
        .await
        .assert_unprocessable()
        .assert_invalid(&["name"]);

    let tag = Tag::query().first_or_fail().await?;
    app.patch(format!("/api/tags/{}", tag.id))
        .json(&payload)
        .await
        .assert_ok();

    Ok(())
}

#[laravel::test]
async fn posts_are_synced(app: Application) -> laravel::Result<()> {
    let related = Post::factory().count(2).create().await?;
    let mut payload = valid_payload();
    payload["post_ids"] = json!([related[0].id, related[1].id]);

    let created = app.post("/api/tags").json(&payload).await.assert_created().json();
    app.assert_database_count("post_tag", 2).await;

    app.patch(format!("/api/tags/{}", created["id"]))
        .json(json!({ "post_ids": [related[0].id] }))
        .await
        .assert_ok();
    app.assert_database_count("post_tag", 1).await;
    app.assert_database_has("post_tag", json!({ "post_id": related[0].id }))
        .await;

    Ok(())
}

#[laravel::test]
async fn an_existing_tag_is_updated(app: Application) -> laravel::Result<()> {
    let tag = Tag::factory().create().await?;
    let changes = json!({ "name": "Changed" });

    app.patch(format!("/api/tags/{}", tag.id))
        .json(&changes)
        .await
        .assert_ok()
        .assert_json(&changes);
    app.get(format!("/api/tags/{}", tag.id))
        .await
        .assert_ok()
        .assert_json(&changes);

    Ok(())
}

#[laravel::test]
async fn an_invalid_update_is_rejected(app: Application) -> laravel::Result<()> {
    let tag = Tag::factory().create().await?;

    app.patch(format!("/api/tags/{}", tag.id))
        .json(json!({ "name": null }))
        .await
        .assert_unprocessable()
        .assert_invalid(&["name"]);

    Ok(())
}

#[laravel::test]
async fn an_existing_tag_is_deleted(app: Application) -> laravel::Result<()> {
    let tag = Tag::factory().create().await?;

    app.delete(format!("/api/tags/{}", tag.id)).await.assert_no_content();

    app.assert_model_missing(&tag).await;

    Ok(())
}
