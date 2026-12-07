use app::models::APIKey;
use laravel::model::create;
use laravel::testing::prelude::*;

fn valid_payload() -> serde_json::Value {
    json!({
        "secret": "Samplexxxxxxxxxxxxxxxxxxxxxxxxxx",
        "secret_confirmation": "Samplexxxxxxxxxxxxxxxxxxxxxxxxxx",
        "revoked": true,
    })
}

#[laravel::test]
async fn a_p_i_keys_are_listed_with_pagination(app: Application) -> laravel::Result<()> {
    APIKey::factory().count(3).create().await?;

    app.get("/api/a-p-i-keys")
        .await
        .assert_ok()
        .assert_json_count_at("data", 3)
        .assert_json_path("total", 3);

    Ok(())
}

#[laravel::test]
async fn a_filter_narrows_the_list(app: Application) -> laravel::Result<()> {
    let a_p_i_keys = APIKey::factory().count(3).create().await?;
    let a_p_i_key = &a_p_i_keys[1];

    app.get(format!("/api/a-p-i-keys?filter[id]={}", a_p_i_key.id))
        .await
        .assert_ok()
        .assert_json_count_at("data", 1)
        .assert_json_path("data.0.id", a_p_i_key.id);

    Ok(())
}

#[laravel::test]
async fn unusable_filters_are_ignored(app: Application) -> laravel::Result<()> {
    APIKey::factory().count(2).create().await?;

    app.get("/api/a-p-i-keys?filter[not_a_column]=1")
        .await
        .assert_ok()
        .assert_json_count_at("data", 2);
    app.get("/api/a-p-i-keys?filter[id]=invalid")
        .await
        .assert_ok()
        .assert_json_count_at("data", 2);

    Ok(())
}

#[laravel::test]
async fn sort_orders_the_list(app: Application) -> laravel::Result<()> {
    let a_p_i_keys = APIKey::factory().count(2).create().await?;
    let mut expected: Vec<_> = a_p_i_keys.into_iter().map(|a_p_i_key| a_p_i_key.id).collect();
    expected.sort();

    app.get("/api/a-p-i-keys?sort=id")
        .await
        .assert_ok()
        .assert_json_path("data.0.id", expected[0]);
    app.get("/api/a-p-i-keys?sort=-id")
        .await
        .assert_ok()
        .assert_json_path("data.0.id", expected[1]);

    Ok(())
}

#[laravel::test]
async fn per_page_is_clamped(app: Application) -> laravel::Result<()> {
    APIKey::factory().count(2).create().await?;

    app.get("/api/a-p-i-keys?per_page=1")
        .await
        .assert_ok()
        .assert_json_count_at("data", 1);
    app.get("/api/a-p-i-keys?per_page=500")
        .await
        .assert_ok()
        .assert_json_path("per_page", 100);
    app.get("/api/a-p-i-keys?per_page=-5")
        .await
        .assert_ok()
        .assert_json_path("per_page", 1);

    Ok(())
}

#[laravel::test]
async fn page_links_keep_the_query_string(app: Application) -> laravel::Result<()> {
    APIKey::factory().count(2).create().await?;

    app.get("/api/a-p-i-keys?sort=id&per_page=1")
        .await
        .assert_ok()
        .assert_json_path_where("next_page_url", |url: String| {
            url.contains("sort=id") && url.contains("per_page=1")
        });

    Ok(())
}

#[laravel::test]
async fn a_single_a_p_i_key_is_shown(app: Application) -> laravel::Result<()> {
    let a_p_i_key = APIKey::factory().create().await?;

    app.get(format!("/api/a-p-i-keys/{}", a_p_i_key.id))
        .await
        .assert_ok()
        .assert_json_path("id", a_p_i_key.id);

    Ok(())
}

#[laravel::test]
async fn a_missing_a_p_i_key_is_not_found(app: Application) {
    app.get("/api/a-p-i-keys/0").await.assert_not_found();
}

#[laravel::test]
async fn a_new_a_p_i_key_is_created(app: Application) -> laravel::Result<()> {
    let payload = valid_payload();

    let created = app.post("/api/a-p-i-keys").json(&payload).await.assert_created().json();
    app.get(format!("/api/a-p-i-keys/{}", created["id"]))
        .await
        .assert_ok()
        .assert_json(json!({
            "secret": payload["secret"],
            "revoked": payload["revoked"],
        }));

    Ok(())
}

#[laravel::test]
async fn missing_fields_are_rejected(app: Application) {
    app.post("/api/a-p-i-keys")
        .json(json!({}))
        .await
        .assert_unprocessable()
        .assert_invalid(&["secret"]);
}

#[laravel::test]
async fn an_existing_a_p_i_key_is_updated(app: Application) -> laravel::Result<()> {
    let a_p_i_key = create!(APIKey::factory() { revoked: false }).await?;
    let changes = json!({ "revoked": true });

    app.patch(format!("/api/a-p-i-keys/{}", a_p_i_key.id))
        .json(&changes)
        .await
        .assert_ok()
        .assert_json(&changes);
    app.get(format!("/api/a-p-i-keys/{}", a_p_i_key.id))
        .await
        .assert_ok()
        .assert_json(&changes);

    Ok(())
}

#[laravel::test]
async fn an_invalid_update_is_rejected(app: Application) -> laravel::Result<()> {
    let a_p_i_key = APIKey::factory().create().await?;

    app.patch(format!("/api/a-p-i-keys/{}", a_p_i_key.id))
        .json(json!({ "secret": null }))
        .await
        .assert_unprocessable()
        .assert_invalid(&["secret"]);

    Ok(())
}

#[laravel::test]
async fn an_existing_a_p_i_key_is_deleted(app: Application) -> laravel::Result<()> {
    let a_p_i_key = APIKey::factory().create().await?;

    app.delete(format!("/api/a-p-i-keys/{}", a_p_i_key.id))
        .await
        .assert_no_content();

    app.assert_model_missing(&a_p_i_key).await;

    Ok(())
}
