use laravel::auth::RedirectIfAuthenticated;
use laravel::http::middleware::Throttle;
use laravel::prelude::*;

use crate::http::handlers::{sessions, welcome};

pub fn routes(route: &mut Router) {
    route.get("/", welcome::show);

    route.middleware(RedirectIfAuthenticated).group(|route| {
        route.get("/login", sessions::create);
        route
            .post("/login", sessions::store)
            .middleware(Throttle::per_minute(10).bucket("login"));
    });

    route.delete("/logout", sessions::destroy);

    route.fallback(async || laravel::abort(404));
}
