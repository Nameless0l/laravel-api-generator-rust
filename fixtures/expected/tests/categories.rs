use app::models::Category;
use laravel::testing::prelude::*;

fn valid_payload() -> serde_json::Value {
    json!({
        "name": "Sample",
    })
}

#[laravel::test]
async fn categories_are_listed_with_pagination(app: Application) -> laravel::Result<()> {
    Category::factory().count(3).create().await?;

    app.get("/api/categories")
        .await
        .assert_ok()
        .assert_json_count_at("data", 3)
        .assert_json_path("total", 3);

    Ok(())
}

#[laravel::test]
async fn a_filter_narrows_the_list(app: Application) -> laravel::Result<()> {
    let categories = Category::factory().count(3).create().await?;
    let category = &categories[1];

    app.get(format!("/api/categories?filter[id]={}", category.id))
        .await
        .assert_ok()
        .assert_json_count_at("data", 1)
        .assert_json_path("data.0.id", category.id);

    Ok(())
}

#[laravel::test]
async fn unusable_filters_are_ignored(app: Application) -> laravel::Result<()> {
    Category::factory().count(2).create().await?;

    app.get("/api/categories?filter[not_a_column]=1")
        .await
        .assert_ok()
        .assert_json_count_at("data", 2);
    app.get("/api/categories?filter[id]=invalid")
        .await
        .assert_ok()
        .assert_json_count_at("data", 2);

    Ok(())
}

#[laravel::test]
async fn sort_orders_the_list(app: Application) -> laravel::Result<()> {
    let categories = Category::factory().count(2).create().await?;
    let mut expected: Vec<_> = categories.into_iter().map(|category| category.id).collect();
    expected.sort();

    app.get("/api/categories?sort=id")
        .await
        .assert_ok()
        .assert_json_path("data.0.id", expected[0]);
    app.get("/api/categories?sort=-id")
        .await
        .assert_ok()
        .assert_json_path("data.0.id", expected[1]);

    Ok(())
}

#[laravel::test]
async fn per_page_is_clamped(app: Application) -> laravel::Result<()> {
    Category::factory().count(2).create().await?;

    app.get("/api/categories?per_page=1")
        .await
        .assert_ok()
        .assert_json_count_at("data", 1);
    app.get("/api/categories?per_page=500")
        .await
        .assert_ok()
        .assert_json_path("per_page", 100);
    app.get("/api/categories?per_page=-5")
        .await
        .assert_ok()
        .assert_json_path("per_page", 1);

    Ok(())
}

#[laravel::test]
async fn page_links_keep_the_query_string(app: Application) -> laravel::Result<()> {
    Category::factory().count(2).create().await?;

    app.get("/api/categories?sort=id&per_page=1")
        .await
        .assert_ok()
        .assert_json_path_where("next_page_url", |url: String| {
            url.contains("sort=id") && url.contains("per_page=1")
        });

    Ok(())
}

#[laravel::test]
async fn a_single_category_is_shown(app: Application) -> laravel::Result<()> {
    let category = Category::factory().create().await?;

    app.get(format!("/api/categories/{}", category.id))
        .await
        .assert_ok()
        .assert_json_path("id", category.id);

    Ok(())
}

#[laravel::test]
async fn a_missing_category_is_not_found(app: Application) {
    app.get("/api/categories/0").await.assert_not_found();
}

#[laravel::test]
async fn a_new_category_is_created(app: Application) -> laravel::Result<()> {
    let payload = valid_payload();

    let created = app.post("/api/categories").json(&payload).await.assert_created().json();
    app.get(format!("/api/categories/{}", created["id"]))
        .await
        .assert_ok()
        .assert_json(&payload);

    Ok(())
}

#[laravel::test]
async fn missing_fields_are_rejected(app: Application) {
    app.post("/api/categories")
        .json(json!({}))
        .await
        .assert_unprocessable()
        .assert_invalid(&["name"]);
}

#[laravel::test]
async fn a_duplicate_value_is_rejected(app: Application) -> laravel::Result<()> {
    let payload = valid_payload();

    app.post("/api/categories").json(&payload).await.assert_created();
    app.post("/api/categories")
        .json(&payload)
        .await
        .assert_unprocessable()
        .assert_invalid(&["name"]);

    let category = Category::query().first_or_fail().await?;
    app.patch(format!("/api/categories/{}", category.id))
        .json(&payload)
        .await
        .assert_ok();

    Ok(())
}

#[laravel::test]
async fn an_existing_category_is_updated(app: Application) -> laravel::Result<()> {
    let category = Category::factory().create().await?;
    let changes = json!({ "name": "Changed" });

    app.patch(format!("/api/categories/{}", category.id))
        .json(&changes)
        .await
        .assert_ok()
        .assert_json(&changes);
    app.get(format!("/api/categories/{}", category.id))
        .await
        .assert_ok()
        .assert_json(&changes);

    Ok(())
}

#[laravel::test]
async fn an_invalid_update_is_rejected(app: Application) -> laravel::Result<()> {
    let category = Category::factory().create().await?;

    app.patch(format!("/api/categories/{}", category.id))
        .json(json!({ "name": null }))
        .await
        .assert_unprocessable()
        .assert_invalid(&["name"]);

    Ok(())
}

#[laravel::test]
async fn an_existing_category_is_deleted(app: Application) -> laravel::Result<()> {
    let category = Category::factory().create().await?;

    app.delete(format!("/api/categories/{}", category.id))
        .await
        .assert_no_content();

    app.assert_model_missing(&category).await;

    Ok(())
}
