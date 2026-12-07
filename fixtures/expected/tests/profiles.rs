use app::models::{Author, Profile};
use laravel::testing::prelude::*;

async fn valid_payload() -> laravel::Result<serde_json::Value> {
    let author = Author::factory().create().await?;

    Ok(json!({
        "author_id": author.id,
        "bio": "Sample",
        "website": "https://example.com/sample",
    }))
}

#[laravel::test]
async fn profiles_are_listed_with_pagination(app: Application) -> laravel::Result<()> {
    Profile::factory().count(3).create().await?;

    app.get("/api/profiles")
        .await
        .assert_ok()
        .assert_json_count_at("data", 3)
        .assert_json_path("total", 3);

    Ok(())
}

#[laravel::test]
async fn a_filter_narrows_the_list(app: Application) -> laravel::Result<()> {
    let profiles = Profile::factory().count(3).create().await?;
    let profile = &profiles[1];

    app.get(format!("/api/profiles?filter[id]={}", profile.id))
        .await
        .assert_ok()
        .assert_json_count_at("data", 1)
        .assert_json_path("data.0.id", profile.id);

    Ok(())
}

#[laravel::test]
async fn unusable_filters_are_ignored(app: Application) -> laravel::Result<()> {
    Profile::factory().count(2).create().await?;

    app.get("/api/profiles?filter[not_a_column]=1")
        .await
        .assert_ok()
        .assert_json_count_at("data", 2);
    app.get("/api/profiles?filter[id]=invalid")
        .await
        .assert_ok()
        .assert_json_count_at("data", 2);

    Ok(())
}

#[laravel::test]
async fn sort_orders_the_list(app: Application) -> laravel::Result<()> {
    let profiles = Profile::factory().count(2).create().await?;
    let mut expected: Vec<_> = profiles.into_iter().map(|profile| profile.id).collect();
    expected.sort();

    app.get("/api/profiles?sort=id")
        .await
        .assert_ok()
        .assert_json_path("data.0.id", expected[0]);
    app.get("/api/profiles?sort=-id")
        .await
        .assert_ok()
        .assert_json_path("data.0.id", expected[1]);

    Ok(())
}

#[laravel::test]
async fn per_page_is_clamped(app: Application) -> laravel::Result<()> {
    Profile::factory().count(2).create().await?;

    app.get("/api/profiles?per_page=1")
        .await
        .assert_ok()
        .assert_json_count_at("data", 1);
    app.get("/api/profiles?per_page=500")
        .await
        .assert_ok()
        .assert_json_path("per_page", 100);
    app.get("/api/profiles?per_page=-5")
        .await
        .assert_ok()
        .assert_json_path("per_page", 1);

    Ok(())
}

#[laravel::test]
async fn page_links_keep_the_query_string(app: Application) -> laravel::Result<()> {
    Profile::factory().count(2).create().await?;

    app.get("/api/profiles?sort=id&per_page=1")
        .await
        .assert_ok()
        .assert_json_path_where("next_page_url", |url: String| {
            url.contains("sort=id") && url.contains("per_page=1")
        });

    Ok(())
}

#[laravel::test]
async fn a_single_profile_is_shown(app: Application) -> laravel::Result<()> {
    let profile = Profile::factory().create().await?;

    app.get(format!("/api/profiles/{}", profile.id))
        .await
        .assert_ok()
        .assert_json_path("id", profile.id);

    Ok(())
}

#[laravel::test]
async fn a_missing_profile_is_not_found(app: Application) {
    app.get("/api/profiles/0").await.assert_not_found();
}

#[laravel::test]
async fn a_new_profile_is_created(app: Application) -> laravel::Result<()> {
    let payload = valid_payload().await?;

    let created = app.post("/api/profiles").json(&payload).await.assert_created().json();
    app.get(format!("/api/profiles/{}", created["id"]))
        .await
        .assert_ok()
        .assert_json(&payload);

    Ok(())
}

#[laravel::test]
async fn missing_fields_are_rejected(app: Application) {
    app.post("/api/profiles")
        .json(json!({}))
        .await
        .assert_unprocessable()
        .assert_invalid(&["author_id"]);
}

#[laravel::test]
async fn an_unknown_parent_is_rejected(app: Application) -> laravel::Result<()> {
    let mut payload = valid_payload().await?;
    payload["author_id"] = json!(0);

    app.post("/api/profiles")
        .json(&payload)
        .await
        .assert_unprocessable()
        .assert_invalid(&["author_id"]);

    Ok(())
}

#[laravel::test]
async fn an_existing_profile_is_updated(app: Application) -> laravel::Result<()> {
    let profile = Profile::factory().create().await?;
    let changes = json!({ "bio": "Changed" });

    app.patch(format!("/api/profiles/{}", profile.id))
        .json(&changes)
        .await
        .assert_ok()
        .assert_json(&changes);
    app.get(format!("/api/profiles/{}", profile.id))
        .await
        .assert_ok()
        .assert_json(&changes);

    Ok(())
}

#[laravel::test]
async fn an_invalid_update_is_rejected(app: Application) -> laravel::Result<()> {
    let profile = Profile::factory().create().await?;

    app.patch(format!("/api/profiles/{}", profile.id))
        .json(json!({ "author_id": null }))
        .await
        .assert_unprocessable()
        .assert_invalid(&["author_id"]);

    Ok(())
}

#[laravel::test]
async fn an_existing_profile_is_deleted(app: Application) -> laravel::Result<()> {
    let profile = Profile::factory().create().await?;

    app.delete(format!("/api/profiles/{}", profile.id))
        .await
        .assert_no_content();

    app.assert_model_missing(&profile).await;

    Ok(())
}
