use app::models::Video;
use laravel::testing::prelude::*;

fn valid_payload() -> serde_json::Value {
    json!({
        "title": "Sample",
        "type": "Sample",
    })
}

#[laravel::test]
async fn videos_are_listed_with_pagination(app: Application) -> laravel::Result<()> {
    Video::factory().count(3).create().await?;

    app.get("/api/videos")
        .await
        .assert_ok()
        .assert_json_count_at("data", 3)
        .assert_json_path("total", 3);

    Ok(())
}

#[laravel::test]
async fn a_filter_narrows_the_list(app: Application) -> laravel::Result<()> {
    let videos = Video::factory().count(3).create().await?;
    let video = &videos[1];

    app.get(format!("/api/videos?filter[id]={}", video.id))
        .await
        .assert_ok()
        .assert_json_count_at("data", 1)
        .assert_json_path("data.0.id", video.id);

    Ok(())
}

#[laravel::test]
async fn unusable_filters_are_ignored(app: Application) -> laravel::Result<()> {
    Video::factory().count(2).create().await?;

    app.get("/api/videos?filter[not_a_column]=1")
        .await
        .assert_ok()
        .assert_json_count_at("data", 2);
    app.get("/api/videos?filter[id]=invalid")
        .await
        .assert_ok()
        .assert_json_count_at("data", 2);

    Ok(())
}

#[laravel::test]
async fn sort_orders_the_list(app: Application) -> laravel::Result<()> {
    let videos = Video::factory().count(2).create().await?;
    let mut expected: Vec<_> = videos.into_iter().map(|video| video.id).collect();
    expected.sort();

    app.get("/api/videos?sort=id")
        .await
        .assert_ok()
        .assert_json_path("data.0.id", expected[0]);
    app.get("/api/videos?sort=-id")
        .await
        .assert_ok()
        .assert_json_path("data.0.id", expected[1]);

    Ok(())
}

#[laravel::test]
async fn per_page_is_clamped(app: Application) -> laravel::Result<()> {
    Video::factory().count(2).create().await?;

    app.get("/api/videos?per_page=1")
        .await
        .assert_ok()
        .assert_json_count_at("data", 1);
    app.get("/api/videos?per_page=500")
        .await
        .assert_ok()
        .assert_json_path("per_page", 100);
    app.get("/api/videos?per_page=-5")
        .await
        .assert_ok()
        .assert_json_path("per_page", 1);

    Ok(())
}

#[laravel::test]
async fn page_links_keep_the_query_string(app: Application) -> laravel::Result<()> {
    Video::factory().count(2).create().await?;

    app.get("/api/videos?sort=id&per_page=1")
        .await
        .assert_ok()
        .assert_json_path_where("next_page_url", |url: String| {
            url.contains("sort=id") && url.contains("per_page=1")
        });

    Ok(())
}

#[laravel::test]
async fn a_single_video_is_shown(app: Application) -> laravel::Result<()> {
    let video = Video::factory().create().await?;

    app.get(format!("/api/videos/{}", video.id))
        .await
        .assert_ok()
        .assert_json_path("id", video.id);

    Ok(())
}

#[laravel::test]
async fn a_missing_video_is_not_found(app: Application) {
    app.get("/api/videos/0").await.assert_not_found();
}

#[laravel::test]
async fn a_new_video_is_created(app: Application) -> laravel::Result<()> {
    let payload = valid_payload();

    let created = app.post("/api/videos").json(&payload).await.assert_created().json();
    app.get(format!("/api/videos/{}", created["id"]))
        .await
        .assert_ok()
        .assert_json(&payload);

    Ok(())
}

#[laravel::test]
async fn missing_fields_are_rejected(app: Application) {
    app.post("/api/videos")
        .json(json!({}))
        .await
        .assert_unprocessable()
        .assert_invalid(&["title"]);
}

#[laravel::test]
async fn an_existing_video_is_updated(app: Application) -> laravel::Result<()> {
    let video = Video::factory().create().await?;
    let changes = json!({ "title": "Changed" });

    app.patch(format!("/api/videos/{}", video.id))
        .json(&changes)
        .await
        .assert_ok()
        .assert_json(&changes);
    app.get(format!("/api/videos/{}", video.id))
        .await
        .assert_ok()
        .assert_json(&changes);

    Ok(())
}

#[laravel::test]
async fn an_invalid_update_is_rejected(app: Application) -> laravel::Result<()> {
    let video = Video::factory().create().await?;

    app.patch(format!("/api/videos/{}", video.id))
        .json(json!({ "title": null }))
        .await
        .assert_unprocessable()
        .assert_invalid(&["title"]);

    Ok(())
}

#[laravel::test]
async fn an_existing_video_is_deleted(app: Application) -> laravel::Result<()> {
    let video = Video::factory().create().await?;

    app.delete(format!("/api/videos/{}", video.id))
        .await
        .assert_no_content();

    app.assert_model_missing(&video).await;

    Ok(())
}
