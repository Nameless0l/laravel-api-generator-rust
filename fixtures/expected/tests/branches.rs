use app::models::{Branch, User};
use laravel::testing::prelude::*;

async fn valid_payload() -> laravel::Result<serde_json::Value> {
    let manager = User::factory().create().await?;

    Ok(json!({
        "manager_id": manager.id,
        "name": "Sample",
        "address": "Sample",
        "opens_at": "09:30:00",
        "closes_at": "09:30:00",
    }))
}

#[laravel::test]
async fn branches_are_listed_with_pagination(app: Application) -> laravel::Result<()> {
    Branch::factory().count(3).create().await?;

    app.get("/api/branches")
        .await
        .assert_ok()
        .assert_json_count_at("data", 3)
        .assert_json_path("total", 3);

    Ok(())
}

#[laravel::test]
async fn a_filter_narrows_the_list(app: Application) -> laravel::Result<()> {
    let branches = Branch::factory().count(3).create().await?;
    let branch = &branches[1];

    app.get(format!("/api/branches?filter[uuid]={}", branch.uuid))
        .await
        .assert_ok()
        .assert_json_count_at("data", 1)
        .assert_json_path("data.0.uuid", branch.uuid);

    Ok(())
}

#[laravel::test]
async fn unusable_filters_are_ignored(app: Application) -> laravel::Result<()> {
    Branch::factory().count(2).create().await?;

    app.get("/api/branches?filter[not_a_column]=1")
        .await
        .assert_ok()
        .assert_json_count_at("data", 2);
    app.get("/api/branches?filter[uuid]=invalid")
        .await
        .assert_ok()
        .assert_json_count_at("data", 2);

    Ok(())
}

#[laravel::test]
async fn sort_orders_the_list(app: Application) -> laravel::Result<()> {
    let branches = Branch::factory().count(2).create().await?;
    let mut expected: Vec<_> = branches.into_iter().map(|branch| branch.uuid).collect();
    expected.sort();

    app.get("/api/branches?sort=uuid")
        .await
        .assert_ok()
        .assert_json_path("data.0.uuid", expected[0]);
    app.get("/api/branches?sort=-uuid")
        .await
        .assert_ok()
        .assert_json_path("data.0.uuid", expected[1]);

    Ok(())
}

#[laravel::test]
async fn per_page_is_clamped(app: Application) -> laravel::Result<()> {
    Branch::factory().count(2).create().await?;

    app.get("/api/branches?per_page=1")
        .await
        .assert_ok()
        .assert_json_count_at("data", 1);
    app.get("/api/branches?per_page=500")
        .await
        .assert_ok()
        .assert_json_path("per_page", 100);
    app.get("/api/branches?per_page=-5")
        .await
        .assert_ok()
        .assert_json_path("per_page", 1);

    Ok(())
}

#[laravel::test]
async fn page_links_keep_the_query_string(app: Application) -> laravel::Result<()> {
    Branch::factory().count(2).create().await?;

    app.get("/api/branches?sort=uuid&per_page=1")
        .await
        .assert_ok()
        .assert_json_path_where("next_page_url", |url: String| {
            url.contains("sort=uuid") && url.contains("per_page=1")
        });

    Ok(())
}

#[laravel::test]
async fn a_single_branch_is_shown(app: Application) -> laravel::Result<()> {
    let branch = Branch::factory().create().await?;

    app.get(format!("/api/branches/{}", branch.uuid))
        .await
        .assert_ok()
        .assert_json_path("uuid", branch.uuid);

    Ok(())
}

#[laravel::test]
async fn a_missing_branch_is_not_found(app: Application) {
    app.get("/api/branches/00000000-0000-0000-0000-000000000000")
        .await
        .assert_not_found();
}

#[laravel::test]
async fn a_new_branch_is_created(app: Application) -> laravel::Result<()> {
    let payload = valid_payload().await?;

    let created = app.post("/api/branches").json(&payload).await.assert_created().json();
    let key = created["uuid"].as_str().unwrap_or_default();
    app.get(format!("/api/branches/{key}"))
        .await
        .assert_ok()
        .assert_json(&payload);

    Ok(())
}

#[laravel::test]
async fn missing_fields_are_rejected(app: Application) {
    app.post("/api/branches")
        .json(json!({}))
        .await
        .assert_unprocessable()
        .assert_invalid(&["manager_id", "name", "opens_at"]);
}

#[laravel::test]
async fn an_unknown_parent_is_rejected(app: Application) -> laravel::Result<()> {
    let mut payload = valid_payload().await?;
    payload["manager_id"] = json!(0);

    app.post("/api/branches")
        .json(&payload)
        .await
        .assert_unprocessable()
        .assert_invalid(&["manager_id"]);

    Ok(())
}

#[laravel::test]
async fn staff_are_synced(app: Application) -> laravel::Result<()> {
    let related = User::factory().count(2).create().await?;
    let mut payload = valid_payload().await?;
    payload["staff_ids"] = json!([related[0].id, related[1].id]);

    let created = app.post("/api/branches").json(&payload).await.assert_created().json();
    app.assert_database_count("branch_user", 2).await;

    let key = created["uuid"].as_str().unwrap_or_default();
    app.patch(format!("/api/branches/{key}"))
        .json(json!({ "staff_ids": [related[0].id] }))
        .await
        .assert_ok();
    app.assert_database_count("branch_user", 1).await;
    app.assert_database_has("branch_user", json!({ "user_id": related[0].id }))
        .await;

    Ok(())
}

#[laravel::test]
async fn an_existing_branch_is_updated(app: Application) -> laravel::Result<()> {
    let branch = Branch::factory().create().await?;
    let changes = json!({ "name": "Changed" });

    app.patch(format!("/api/branches/{}", branch.uuid))
        .json(&changes)
        .await
        .assert_ok()
        .assert_json(&changes);
    app.get(format!("/api/branches/{}", branch.uuid))
        .await
        .assert_ok()
        .assert_json(&changes);

    Ok(())
}

#[laravel::test]
async fn an_invalid_update_is_rejected(app: Application) -> laravel::Result<()> {
    let branch = Branch::factory().create().await?;

    app.patch(format!("/api/branches/{}", branch.uuid))
        .json(json!({ "manager_id": null }))
        .await
        .assert_unprocessable()
        .assert_invalid(&["manager_id"]);

    Ok(())
}

#[laravel::test]
async fn an_existing_branch_is_deleted(app: Application) -> laravel::Result<()> {
    let branch = Branch::factory().create().await?;

    app.delete(format!("/api/branches/{}", branch.uuid))
        .await
        .assert_no_content();

    app.assert_model_missing(&branch).await;

    Ok(())
}
