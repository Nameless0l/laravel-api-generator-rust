use app::models::{Image, Post};
use laravel::testing::prelude::*;

async fn valid_payload() -> laravel::Result<serde_json::Value> {
    let imageable = Post::factory().create().await?;

    Ok(json!({
        "url": "https://example.com/sample",
        "imageable_type": "post",
        "imageable_id": imageable.id,
    }))
}

#[laravel::test]
async fn images_are_listed_with_pagination(app: Application) -> laravel::Result<()> {
    Image::factory().count(3).create().await?;

    app.get("/api/images")
        .await
        .assert_ok()
        .assert_json_count_at("data", 3)
        .assert_json_path("total", 3);

    Ok(())
}

#[laravel::test]
async fn a_filter_narrows_the_list(app: Application) -> laravel::Result<()> {
    let images = Image::factory().count(3).create().await?;
    let image = &images[1];

    app.get(format!("/api/images?filter[id]={}", image.id))
        .await
        .assert_ok()
        .assert_json_count_at("data", 1)
        .assert_json_path("data.0.id", image.id);

    Ok(())
}

#[laravel::test]
async fn unusable_filters_are_ignored(app: Application) -> laravel::Result<()> {
    Image::factory().count(2).create().await?;

    app.get("/api/images?filter[not_a_column]=1")
        .await
        .assert_ok()
        .assert_json_count_at("data", 2);
    app.get("/api/images?filter[id]=invalid")
        .await
        .assert_ok()
        .assert_json_count_at("data", 2);

    Ok(())
}

#[laravel::test]
async fn sort_orders_the_list(app: Application) -> laravel::Result<()> {
    let images = Image::factory().count(2).create().await?;
    let mut expected: Vec<_> = images.into_iter().map(|image| image.id).collect();
    expected.sort();

    app.get("/api/images?sort=id")
        .await
        .assert_ok()
        .assert_json_path("data.0.id", expected[0]);
    app.get("/api/images?sort=-id")
        .await
        .assert_ok()
        .assert_json_path("data.0.id", expected[1]);

    Ok(())
}

#[laravel::test]
async fn per_page_is_clamped(app: Application) -> laravel::Result<()> {
    Image::factory().count(2).create().await?;

    app.get("/api/images?per_page=1")
        .await
        .assert_ok()
        .assert_json_count_at("data", 1);
    app.get("/api/images?per_page=500")
        .await
        .assert_ok()
        .assert_json_path("per_page", 100);
    app.get("/api/images?per_page=-5")
        .await
        .assert_ok()
        .assert_json_path("per_page", 1);

    Ok(())
}

#[laravel::test]
async fn page_links_keep_the_query_string(app: Application) -> laravel::Result<()> {
    Image::factory().count(2).create().await?;

    app.get("/api/images?sort=id&per_page=1")
        .await
        .assert_ok()
        .assert_json_path_where("next_page_url", |url: String| {
            url.contains("sort=id") && url.contains("per_page=1")
        });

    Ok(())
}

#[laravel::test]
async fn a_single_image_is_shown(app: Application) -> laravel::Result<()> {
    let image = Image::factory().create().await?;

    app.get(format!("/api/images/{}", image.id))
        .await
        .assert_ok()
        .assert_json_path("id", image.id);

    Ok(())
}

#[laravel::test]
async fn a_missing_image_is_not_found(app: Application) {
    app.get("/api/images/0").await.assert_not_found();
}

#[laravel::test]
async fn a_new_image_is_created(app: Application) -> laravel::Result<()> {
    let payload = valid_payload().await?;

    app.post("/api/images").json(&payload).await.assert_created();

    let stored = json!({
        "url": payload["url"],
        "imageable_type": payload["imageable_type"],
        "imageable_id": payload["imageable_id"],
    });
    app.assert_database_has("images", stored).await;

    Ok(())
}

#[laravel::test]
async fn missing_fields_are_rejected(app: Application) {
    app.post("/api/images")
        .json(json!({}))
        .await
        .assert_unprocessable()
        .assert_invalid(&["url"]);
}

#[laravel::test]
async fn an_unknown_imageable_id_is_rejected(app: Application) -> laravel::Result<()> {
    let mut payload = valid_payload().await?;
    payload["imageable_type"] = json!("post");
    payload["imageable_id"] = json!(0);

    app.post("/api/images")
        .json(&payload)
        .await
        .assert_unprocessable()
        .assert_invalid(&["imageable_id"]);

    Ok(())
}

#[laravel::test]
async fn an_incomplete_imageable_is_rejected(app: Application) -> laravel::Result<()> {
    let image = Image::factory().create().await?;
    let mut payload = valid_payload().await?;
    payload["imageable_type"] = json!("post");
    payload["imageable_id"] = json!(null);

    app.post("/api/images")
        .json(&payload)
        .await
        .assert_unprocessable()
        .assert_invalid(&["imageable_id"]);
    app.patch(format!("/api/images/{}", image.id))
        .json(json!({ "imageable_type": "post" }))
        .await
        .assert_unprocessable()
        .assert_invalid(&["imageable_id"]);

    Ok(())
}

#[laravel::test]
async fn the_imageable_is_changed_then_emptied(app: Application) -> laravel::Result<()> {
    let image = Image::factory().create().await?;
    let related = Post::factory().count(2).create().await?;

    for payload in [
        json!({ "imageable_type": "post", "imageable_id": related[1].id }),
        json!({ "imageable_type": null, "imageable_id": null }),
    ] {
        app.patch(format!("/api/images/{}", image.id))
            .json(&payload)
            .await
            .assert_ok()
            .assert_json(&payload);
        app.get(format!("/api/images/{}", image.id))
            .await
            .assert_ok()
            .assert_json(&payload);
    }

    Ok(())
}

#[laravel::test]
async fn an_existing_image_is_updated(app: Application) -> laravel::Result<()> {
    let image = Image::factory().create().await?;

    app.patch(format!("/api/images/{}", image.id))
        .json(json!({ "url": "https://example.com/changed" }))
        .await
        .assert_ok()
        .assert_json_path("url", "https://example.com/changed");

    app.assert_database_has("images", json!({ "url": "https://example.com/changed" }))
        .await;

    Ok(())
}

#[laravel::test]
async fn an_invalid_update_is_rejected(app: Application) -> laravel::Result<()> {
    let image = Image::factory().create().await?;

    app.patch(format!("/api/images/{}", image.id))
        .json(json!({ "url": null }))
        .await
        .assert_unprocessable()
        .assert_invalid(&["url"]);

    Ok(())
}

#[laravel::test]
async fn an_existing_image_is_deleted(app: Application) -> laravel::Result<()> {
    let image = Image::factory().create().await?;

    app.delete(format!("/api/images/{}", image.id))
        .await
        .assert_no_content();

    app.assert_model_missing(&image).await;

    Ok(())
}
