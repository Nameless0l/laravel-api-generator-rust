use app::models::{Book, Loan, LoanStatus, User};
use laravel::model::create;
use laravel::testing::prelude::*;

async fn valid_payload() -> laravel::Result<serde_json::Value> {
    let book = Book::factory().create().await?;
    let borrower = User::factory().create().await?;

    Ok(json!({
        "book_isbn": book.isbn,
        "reader_id": borrower.id,
        "status": "on_time",
        "due_on": "2026-01-31",
        "returned_at": "2026-01-31T09:30:00Z",
    }))
}

#[laravel::test]
async fn loans_are_listed_with_pagination(app: Application) -> laravel::Result<()> {
    Loan::factory().count(3).create().await?;

    app.get("/api/loans")
        .await
        .assert_ok()
        .assert_json_count_at("data", 3)
        .assert_json_path("total", 3);

    Ok(())
}

#[laravel::test]
async fn a_filter_narrows_the_list(app: Application) -> laravel::Result<()> {
    let loans = Loan::factory().count(3).create().await?;
    let loan = &loans[1];

    app.get(format!("/api/loans?filter[id]={}", loan.id))
        .await
        .assert_ok()
        .assert_json_count_at("data", 1)
        .assert_json_path("data.0.id", loan.id);

    Ok(())
}

#[laravel::test]
async fn unusable_filters_are_ignored(app: Application) -> laravel::Result<()> {
    Loan::factory().count(2).create().await?;

    app.get("/api/loans?filter[not_a_column]=1")
        .await
        .assert_ok()
        .assert_json_count_at("data", 2);
    app.get("/api/loans?filter[id]=invalid")
        .await
        .assert_ok()
        .assert_json_count_at("data", 2);

    Ok(())
}

#[laravel::test]
async fn sort_orders_the_list(app: Application) -> laravel::Result<()> {
    let loans = Loan::factory().count(2).create().await?;
    let mut expected: Vec<_> = loans.into_iter().map(|loan| loan.id).collect();
    expected.sort();

    app.get("/api/loans?sort=id")
        .await
        .assert_ok()
        .assert_json_path("data.0.id", expected[0]);
    app.get("/api/loans?sort=-id")
        .await
        .assert_ok()
        .assert_json_path("data.0.id", expected[1]);

    Ok(())
}

#[laravel::test]
async fn per_page_is_clamped(app: Application) -> laravel::Result<()> {
    Loan::factory().count(2).create().await?;

    app.get("/api/loans?per_page=1")
        .await
        .assert_ok()
        .assert_json_count_at("data", 1);
    app.get("/api/loans?per_page=500")
        .await
        .assert_ok()
        .assert_json_path("per_page", 100);
    app.get("/api/loans?per_page=-5")
        .await
        .assert_ok()
        .assert_json_path("per_page", 1);

    Ok(())
}

#[laravel::test]
async fn page_links_keep_the_query_string(app: Application) -> laravel::Result<()> {
    Loan::factory().count(2).create().await?;

    app.get("/api/loans?sort=id&per_page=1")
        .await
        .assert_ok()
        .assert_json_path_where("next_page_url", |url: String| {
            url.contains("sort=id") && url.contains("per_page=1")
        });

    Ok(())
}

#[laravel::test]
async fn a_single_loan_is_shown(app: Application) -> laravel::Result<()> {
    let loan = Loan::factory().create().await?;

    app.get(format!("/api/loans/{}", loan.id))
        .await
        .assert_ok()
        .assert_json_path("id", loan.id);

    Ok(())
}

#[laravel::test]
async fn a_missing_loan_is_not_found(app: Application) {
    app.get("/api/loans/0").await.assert_not_found();
}

#[laravel::test]
async fn a_new_loan_is_created(app: Application) -> laravel::Result<()> {
    let payload = valid_payload().await?;

    app.post("/api/loans").json(&payload).await.assert_created();

    let stored = json!({
        "book_isbn": payload["book_isbn"],
        "reader_id": payload["reader_id"],
        "status": payload["status"],
    });
    app.assert_database_has("loans", stored).await;

    Ok(())
}

#[laravel::test]
async fn missing_fields_are_rejected(app: Application) {
    app.post("/api/loans")
        .json(json!({}))
        .await
        .assert_unprocessable()
        .assert_invalid(&["book_isbn", "reader_id", "status"]);
}

#[laravel::test]
async fn an_unknown_parent_is_rejected(app: Application) -> laravel::Result<()> {
    let mut payload = valid_payload().await?;
    payload["book_isbn"] = json!("missing");

    app.post("/api/loans")
        .json(&payload)
        .await
        .assert_unprocessable()
        .assert_invalid(&["book_isbn"]);

    Ok(())
}

#[laravel::test]
async fn an_invalid_choice_is_rejected(app: Application) -> laravel::Result<()> {
    let mut payload = valid_payload().await?;
    payload["status"] = json!("not-a-choice");

    app.post("/api/loans")
        .json(&payload)
        .await
        .assert_unprocessable()
        .assert_invalid(&["status"]);

    Ok(())
}

#[laravel::test]
async fn an_existing_loan_is_updated(app: Application) -> laravel::Result<()> {
    let loan = create!(Loan::factory() { status: LoanStatus::OnTime }).await?;

    app.patch(format!("/api/loans/{}", loan.id))
        .json(json!({ "status": "Late fee" }))
        .await
        .assert_ok()
        .assert_json_path("status", "Late fee");

    app.assert_database_has("loans", json!({ "status": "Late fee" })).await;

    Ok(())
}

#[laravel::test]
async fn an_invalid_update_is_rejected(app: Application) -> laravel::Result<()> {
    let loan = Loan::factory().create().await?;

    app.patch(format!("/api/loans/{}", loan.id))
        .json(json!({ "book_isbn": null }))
        .await
        .assert_unprocessable()
        .assert_invalid(&["book_isbn"]);

    Ok(())
}

#[laravel::test]
async fn an_existing_loan_is_deleted(app: Application) -> laravel::Result<()> {
    let loan = Loan::factory().create().await?;

    app.delete(format!("/api/loans/{}", loan.id)).await.assert_no_content();

    app.assert_model_missing(&loan).await;

    Ok(())
}
