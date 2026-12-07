use app::models::Type;
use laravel::testing::prelude::*;

fn valid_payload() -> serde_json::Value {
    json!({
        "query": "Sample",
    })
}

#[laravel::test]
async fn types_are_listed_with_pagination(app: Application) -> laravel::Result<()> {
    Type::factory().count(3).create().await?;

    app.get("/api/types")
        .await
        .assert_ok()
        .assert_json_count_at("data", 3)
        .assert_json_path("total", 3);

    Ok(())
}

#[laravel::test]
async fn a_filter_narrows_the_list(app: Application) -> laravel::Result<()> {
    let types = Type::factory().count(3).create().await?;
    let type_ = &types[1];

    app.get(format!("/api/types?filter[number]={}", type_.number))
        .await
        .assert_ok()
        .assert_json_count_at("data", 1)
        .assert_json_path("data.0.number", type_.number);

    Ok(())
}

#[laravel::test]
async fn unusable_filters_are_ignored(app: Application) -> laravel::Result<()> {
    Type::factory().count(2).create().await?;

    app.get("/api/types?filter[not_a_column]=1")
        .await
        .assert_ok()
        .assert_json_count_at("data", 2);
    app.get("/api/types?filter[number]=invalid")
        .await
        .assert_ok()
        .assert_json_count_at("data", 2);

    Ok(())
}

#[laravel::test]
async fn sort_orders_the_list(app: Application) -> laravel::Result<()> {
    let types = Type::factory().count(2).create().await?;
    let mut expected: Vec<_> = types.into_iter().map(|type_| type_.number).collect();
    expected.sort();

    app.get("/api/types?sort=number")
        .await
        .assert_ok()
        .assert_json_path("data.0.number", expected[0]);
    app.get("/api/types?sort=-number")
        .await
        .assert_ok()
        .assert_json_path("data.0.number", expected[1]);

    Ok(())
}

#[laravel::test]
async fn per_page_is_clamped(app: Application) -> laravel::Result<()> {
    Type::factory().count(2).create().await?;

    app.get("/api/types?per_page=1")
        .await
        .assert_ok()
        .assert_json_count_at("data", 1);
    app.get("/api/types?per_page=500")
        .await
        .assert_ok()
        .assert_json_path("per_page", 100);
    app.get("/api/types?per_page=-5")
        .await
        .assert_ok()
        .assert_json_path("per_page", 1);

    Ok(())
}

#[laravel::test]
async fn page_links_keep_the_query_string(app: Application) -> laravel::Result<()> {
    Type::factory().count(2).create().await?;

    app.get("/api/types?sort=number&per_page=1")
        .await
        .assert_ok()
        .assert_json_path_where("next_page_url", |url: String| {
            url.contains("sort=number") && url.contains("per_page=1")
        });

    Ok(())
}

#[laravel::test]
async fn a_single_type_is_shown(app: Application) -> laravel::Result<()> {
    let type_ = Type::factory().create().await?;

    app.get(format!("/api/types/{}", type_.number))
        .await
        .assert_ok()
        .assert_json_path("number", type_.number);

    Ok(())
}

#[laravel::test]
async fn a_missing_type_is_not_found(app: Application) {
    app.get("/api/types/0").await.assert_not_found();
}

#[laravel::test]
async fn a_new_type_is_created(app: Application) -> laravel::Result<()> {
    let payload = valid_payload();

    let created = app.post("/api/types").json(&payload).await.assert_created().json();
    app.get(format!("/api/types/{}", created["number"]))
        .await
        .assert_ok()
        .assert_json(&payload);

    Ok(())
}

#[laravel::test]
async fn an_existing_type_is_updated(app: Application) -> laravel::Result<()> {
    let type_ = Type::factory().create().await?;
    let changes = json!({ "query": "Changed" });

    app.patch(format!("/api/types/{}", type_.number))
        .json(&changes)
        .await
        .assert_ok()
        .assert_json(&changes);
    app.get(format!("/api/types/{}", type_.number))
        .await
        .assert_ok()
        .assert_json(&changes);

    Ok(())
}

#[laravel::test]
async fn an_existing_type_is_deleted(app: Application) -> laravel::Result<()> {
    let type_ = Type::factory().create().await?;

    app.delete(format!("/api/types/{}", type_.number))
        .await
        .assert_no_content();

    app.assert_model_missing(&type_).await;

    Ok(())
}
