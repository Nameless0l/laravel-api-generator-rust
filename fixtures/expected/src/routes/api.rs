use laravel::prelude::*;
use laravel::routing::resource;
use serde_json::json;

use crate::http::handlers::a_p_i_keys;
use crate::http::handlers::authors;
use crate::http::handlers::books;
use crate::http::handlers::branches;
use crate::http::handlers::categories;
use crate::http::handlers::cities;
use crate::http::handlers::comments;
use crate::http::handlers::countries;
use crate::http::handlers::genres;
use crate::http::handlers::images;
use crate::http::handlers::leaves;
use crate::http::handlers::loans;
use crate::http::handlers::notes;
use crate::http::handlers::posts;
use crate::http::handlers::profiles;
use crate::http::handlers::tags;
use crate::http::handlers::types;
use crate::http::handlers::videos;

pub fn routes(route: &mut Router) {
    route.get("/version", async || Json(json!({ "laravel": laravel::VERSION })));
    resource!(a_p_i_keys);
    resource!(authors);
    resource!(books);
    resource!(branches);
    resource!(categories);
    resource!(cities);
    resource!(comments);
    resource!(countries);
    resource!(genres);
    resource!(images);
    resource!(leaves).parameters([("leaves", "leave")]);
    resource!(loans);
    resource!(notes);
    resource!(posts);
    resource!(profiles);
    resource!(tags);
    resource!(types);
    resource!(videos);

    route.fallback(async || laravel::abort(404));
}
