use app::models::Leave;
use laravel::testing::prelude::*;

fn valid_payload() -> serde_json::Value {
    json!({
        "reason": "holiday",
    })
}

#[laravel::test]
async fn leaves_are_listed_with_pagination(app: Application) -> laravel::Result<()> {
    Leave::factory().count(3).create().await?;

    app.get("/api/leaves")
        .await
        .assert_ok()
        .assert_json_count_at("data", 3)
        .assert_json_path("total", 3);

    Ok(())
}

#[laravel::test]
async fn a_filter_narrows_the_list(app: Application) -> laravel::Result<()> {
    let leaves = Leave::factory().count(3).create().await?;
    let leave = &leaves[1];

    app.get(format!("/api/leaves?filter[id]={}", leave.id))
        .await
        .assert_ok()
        .assert_json_count_at("data", 1)
        .assert_json_path("data.0.id", leave.id);

    Ok(())
}

#[laravel::test]
async fn unusable_filters_are_ignored(app: Application) -> laravel::Result<()> {
    Leave::factory().count(2).create().await?;

    app.get("/api/leaves?filter[not_a_column]=1")
        .await
        .assert_ok()
        .assert_json_count_at("data", 2);
    app.get("/api/leaves?filter[id]=invalid")
        .await
        .assert_ok()
        .assert_json_count_at("data", 2);

    Ok(())
}

#[laravel::test]
async fn sort_orders_the_list(app: Application) -> laravel::Result<()> {
    let leaves = Leave::factory().count(2).create().await?;
    let mut expected: Vec<_> = leaves.into_iter().map(|leave| leave.id).collect();
    expected.sort();

    app.get("/api/leaves?sort=id")
        .await
        .assert_ok()
        .assert_json_path("data.0.id", expected[0]);
    app.get("/api/leaves?sort=-id")
        .await
        .assert_ok()
        .assert_json_path("data.0.id", expected[1]);

    Ok(())
}

#[laravel::test]
async fn per_page_is_clamped(app: Application) -> laravel::Result<()> {
    Leave::factory().count(2).create().await?;

    app.get("/api/leaves?per_page=1")
        .await
        .assert_ok()
        .assert_json_count_at("data", 1);
    app.get("/api/leaves?per_page=500")
        .await
        .assert_ok()
        .assert_json_path("per_page", 100);
    app.get("/api/leaves?per_page=-5")
        .await
        .assert_ok()
        .assert_json_path("per_page", 1);

    Ok(())
}

#[laravel::test]
async fn page_links_keep_the_query_string(app: Application) -> laravel::Result<()> {
    Leave::factory().count(2).create().await?;

    app.get("/api/leaves?sort=id&per_page=1")
        .await
        .assert_ok()
        .assert_json_path_where("next_page_url", |url: String| {
            url.contains("sort=id") && url.contains("per_page=1")
        });

    Ok(())
}

#[laravel::test]
async fn a_single_leave_is_shown(app: Application) -> laravel::Result<()> {
    let leave = Leave::factory().create().await?;

    app.get(format!("/api/leaves/{}", leave.id))
        .await
        .assert_ok()
        .assert_json_path("id", leave.id);

    Ok(())
}

#[laravel::test]
async fn a_missing_leave_is_not_found(app: Application) {
    app.get("/api/leaves/0").await.assert_not_found();
}

#[laravel::test]
async fn a_new_leave_is_created(app: Application) -> laravel::Result<()> {
    let payload = valid_payload();

    let created = app.post("/api/leaves").json(&payload).await.assert_created().json();
    app.get(format!("/api/leaves/{}", created["id"]))
        .await
        .assert_ok()
        .assert_json(&payload);

    Ok(())
}

#[laravel::test]
async fn missing_fields_are_rejected(app: Application) {
    app.post("/api/leaves")
        .json(json!({}))
        .await
        .assert_unprocessable()
        .assert_invalid(&["reason"]);
}

#[laravel::test]
async fn an_existing_leave_is_updated(app: Application) -> laravel::Result<()> {
    let leave = Leave::factory().create().await?;
    let changes = json!({ "reason": "training" });

    app.patch(format!("/api/leaves/{}", leave.id))
        .json(&changes)
        .await
        .assert_ok()
        .assert_json(&changes);
    app.get(format!("/api/leaves/{}", leave.id))
        .await
        .assert_ok()
        .assert_json(&changes);

    Ok(())
}

#[laravel::test]
async fn an_invalid_update_is_rejected(app: Application) -> laravel::Result<()> {
    let leave = Leave::factory().create().await?;

    app.patch(format!("/api/leaves/{}", leave.id))
        .json(json!({ "reason": null }))
        .await
        .assert_unprocessable()
        .assert_invalid(&["reason"]);

    Ok(())
}

#[laravel::test]
async fn an_existing_leave_is_deleted(app: Application) -> laravel::Result<()> {
    let leave = Leave::factory().create().await?;

    app.delete(format!("/api/leaves/{}", leave.id))
        .await
        .assert_no_content();

    app.assert_model_missing(&leave).await;

    Ok(())
}
