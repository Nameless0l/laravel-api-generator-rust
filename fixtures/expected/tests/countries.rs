use app::models::Country;
use laravel::testing::prelude::*;

fn valid_payload() -> serde_json::Value {
    json!({
        "code": "Sample",
        "name": "Sample",
    })
}

#[laravel::test]
async fn countries_are_listed_with_pagination(app: Application) -> laravel::Result<()> {
    Country::factory().count(3).create().await?;

    app.get("/api/countries")
        .await
        .assert_ok()
        .assert_json_count_at("data", 3)
        .assert_json_path("total", 3);

    Ok(())
}

#[laravel::test]
async fn a_filter_narrows_the_list(app: Application) -> laravel::Result<()> {
    let countries = Country::factory().count(3).create().await?;
    let country = &countries[1];

    app.get(format!("/api/countries?filter[code]={}", country.code))
        .await
        .assert_ok()
        .assert_json_count_at("data", 1)
        .assert_json_path("data.0.code", &country.code);

    Ok(())
}

#[laravel::test]
async fn unusable_filters_are_ignored(app: Application) -> laravel::Result<()> {
    Country::factory().count(2).create().await?;

    app.get("/api/countries?filter[not_a_column]=1")
        .await
        .assert_ok()
        .assert_json_count_at("data", 2);

    Ok(())
}

#[laravel::test]
async fn sort_orders_the_list(app: Application) -> laravel::Result<()> {
    let countries = Country::factory().count(2).create().await?;
    let mut expected: Vec<_> = countries.into_iter().map(|country| country.code).collect();
    expected.sort();

    app.get("/api/countries?sort=code")
        .await
        .assert_ok()
        .assert_json_path("data.0.code", &expected[0]);
    app.get("/api/countries?sort=-code")
        .await
        .assert_ok()
        .assert_json_path("data.0.code", &expected[1]);

    Ok(())
}

#[laravel::test]
async fn per_page_is_clamped(app: Application) -> laravel::Result<()> {
    Country::factory().count(2).create().await?;

    app.get("/api/countries?per_page=1")
        .await
        .assert_ok()
        .assert_json_count_at("data", 1);
    app.get("/api/countries?per_page=500")
        .await
        .assert_ok()
        .assert_json_path("per_page", 100);
    app.get("/api/countries?per_page=-5")
        .await
        .assert_ok()
        .assert_json_path("per_page", 1);

    Ok(())
}

#[laravel::test]
async fn page_links_keep_the_query_string(app: Application) -> laravel::Result<()> {
    Country::factory().count(2).create().await?;

    app.get("/api/countries?sort=code&per_page=1")
        .await
        .assert_ok()
        .assert_json_path_where("next_page_url", |url: String| {
            url.contains("sort=code") && url.contains("per_page=1")
        });

    Ok(())
}

#[laravel::test]
async fn a_single_country_is_shown(app: Application) -> laravel::Result<()> {
    let country = Country::factory().create().await?;

    app.get(format!("/api/countries/{}", country.code))
        .await
        .assert_ok()
        .assert_json_path("code", &country.code);

    Ok(())
}

#[laravel::test]
async fn a_missing_country_is_not_found(app: Application) {
    app.get("/api/countries/missing").await.assert_not_found();
}

#[laravel::test]
async fn a_new_country_is_created(app: Application) -> laravel::Result<()> {
    let payload = valid_payload();

    let created = app.post("/api/countries").json(&payload).await.assert_created().json();
    let key = created["code"].as_str().unwrap_or_default();
    app.get(format!("/api/countries/{key}"))
        .await
        .assert_ok()
        .assert_json(&payload);

    Ok(())
}

#[laravel::test]
async fn missing_fields_are_rejected(app: Application) {
    app.post("/api/countries")
        .json(json!({}))
        .await
        .assert_unprocessable()
        .assert_invalid(&["code", "name"]);
}

#[laravel::test]
async fn a_duplicate_value_is_rejected(app: Application) -> laravel::Result<()> {
    let payload = valid_payload();

    app.post("/api/countries").json(&payload).await.assert_created();
    app.post("/api/countries")
        .json(&payload)
        .await
        .assert_unprocessable()
        .assert_invalid(&["code"]);

    Ok(())
}

#[laravel::test]
async fn an_existing_country_is_updated(app: Application) -> laravel::Result<()> {
    let country = Country::factory().create().await?;
    let changes = json!({ "name": "Changed" });

    app.patch(format!("/api/countries/{}", country.code))
        .json(&changes)
        .await
        .assert_ok()
        .assert_json(&changes);
    app.get(format!("/api/countries/{}", country.code))
        .await
        .assert_ok()
        .assert_json(&changes);

    Ok(())
}

#[laravel::test]
async fn an_invalid_update_is_rejected(app: Application) -> laravel::Result<()> {
    let country = Country::factory().create().await?;

    app.patch(format!("/api/countries/{}", country.code))
        .json(json!({ "name": null }))
        .await
        .assert_unprocessable()
        .assert_invalid(&["name"]);

    Ok(())
}

#[laravel::test]
async fn an_existing_country_is_deleted(app: Application) -> laravel::Result<()> {
    let country = Country::factory().create().await?;

    app.delete(format!("/api/countries/{}", country.code))
        .await
        .assert_no_content();

    app.assert_model_missing(&country).await;

    Ok(())
}
