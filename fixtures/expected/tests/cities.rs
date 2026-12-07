use app::models::{City, Country};
use laravel::testing::prelude::*;

async fn valid_payload() -> laravel::Result<serde_json::Value> {
    let country = Country::factory().create().await?;

    Ok(json!({
        "country_code": country.code,
        "name": "Sample",
    }))
}

#[laravel::test]
async fn cities_are_listed_with_pagination(app: Application) -> laravel::Result<()> {
    City::factory().count(3).create().await?;

    app.get("/api/cities")
        .await
        .assert_ok()
        .assert_json_count_at("data", 3)
        .assert_json_path("total", 3);

    Ok(())
}

#[laravel::test]
async fn a_filter_narrows_the_list(app: Application) -> laravel::Result<()> {
    let cities = City::factory().count(3).create().await?;
    let city = &cities[1];

    app.get(format!("/api/cities?filter[id]={}", city.id))
        .await
        .assert_ok()
        .assert_json_count_at("data", 1)
        .assert_json_path("data.0.id", city.id);

    Ok(())
}

#[laravel::test]
async fn unusable_filters_are_ignored(app: Application) -> laravel::Result<()> {
    City::factory().count(2).create().await?;

    app.get("/api/cities?filter[not_a_column]=1")
        .await
        .assert_ok()
        .assert_json_count_at("data", 2);
    app.get("/api/cities?filter[id]=invalid")
        .await
        .assert_ok()
        .assert_json_count_at("data", 2);

    Ok(())
}

#[laravel::test]
async fn sort_orders_the_list(app: Application) -> laravel::Result<()> {
    let cities = City::factory().count(2).create().await?;
    let mut expected: Vec<_> = cities.into_iter().map(|city| city.id).collect();
    expected.sort();

    app.get("/api/cities?sort=id")
        .await
        .assert_ok()
        .assert_json_path("data.0.id", expected[0]);
    app.get("/api/cities?sort=-id")
        .await
        .assert_ok()
        .assert_json_path("data.0.id", expected[1]);

    Ok(())
}

#[laravel::test]
async fn per_page_is_clamped(app: Application) -> laravel::Result<()> {
    City::factory().count(2).create().await?;

    app.get("/api/cities?per_page=1")
        .await
        .assert_ok()
        .assert_json_count_at("data", 1);
    app.get("/api/cities?per_page=500")
        .await
        .assert_ok()
        .assert_json_path("per_page", 100);
    app.get("/api/cities?per_page=-5")
        .await
        .assert_ok()
        .assert_json_path("per_page", 1);

    Ok(())
}

#[laravel::test]
async fn page_links_keep_the_query_string(app: Application) -> laravel::Result<()> {
    City::factory().count(2).create().await?;

    app.get("/api/cities?sort=id&per_page=1")
        .await
        .assert_ok()
        .assert_json_path_where("next_page_url", |url: String| {
            url.contains("sort=id") && url.contains("per_page=1")
        });

    Ok(())
}

#[laravel::test]
async fn a_single_city_is_shown(app: Application) -> laravel::Result<()> {
    let city = City::factory().create().await?;

    app.get(format!("/api/cities/{}", city.id))
        .await
        .assert_ok()
        .assert_json_path("id", city.id);

    Ok(())
}

#[laravel::test]
async fn a_missing_city_is_not_found(app: Application) {
    app.get("/api/cities/0").await.assert_not_found();
}

#[laravel::test]
async fn a_new_city_is_created(app: Application) -> laravel::Result<()> {
    let payload = valid_payload().await?;

    let created = app.post("/api/cities").json(&payload).await.assert_created().json();
    app.get(format!("/api/cities/{}", created["id"]))
        .await
        .assert_ok()
        .assert_json(&payload);

    Ok(())
}

#[laravel::test]
async fn missing_fields_are_rejected(app: Application) {
    app.post("/api/cities")
        .json(json!({}))
        .await
        .assert_unprocessable()
        .assert_invalid(&["country_code", "name"]);
}

#[laravel::test]
async fn an_unknown_parent_is_rejected(app: Application) -> laravel::Result<()> {
    let mut payload = valid_payload().await?;
    payload["country_code"] = json!("missing");

    app.post("/api/cities")
        .json(&payload)
        .await
        .assert_unprocessable()
        .assert_invalid(&["country_code"]);

    Ok(())
}

#[laravel::test]
async fn an_existing_city_is_updated(app: Application) -> laravel::Result<()> {
    let city = City::factory().create().await?;
    let changes = json!({ "name": "Changed" });

    app.patch(format!("/api/cities/{}", city.id))
        .json(&changes)
        .await
        .assert_ok()
        .assert_json(&changes);
    app.get(format!("/api/cities/{}", city.id))
        .await
        .assert_ok()
        .assert_json(&changes);

    Ok(())
}

#[laravel::test]
async fn an_invalid_update_is_rejected(app: Application) -> laravel::Result<()> {
    let city = City::factory().create().await?;

    app.patch(format!("/api/cities/{}", city.id))
        .json(json!({ "country_code": null }))
        .await
        .assert_unprocessable()
        .assert_invalid(&["country_code"]);

    Ok(())
}

#[laravel::test]
async fn an_existing_city_is_deleted(app: Application) -> laravel::Result<()> {
    let city = City::factory().create().await?;

    app.delete(format!("/api/cities/{}", city.id)).await.assert_no_content();

    app.assert_model_missing(&city).await;

    Ok(())
}
