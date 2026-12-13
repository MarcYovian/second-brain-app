use laravel::auth::{Authenticate, RedirectIfAuthenticated};
use laravel::http::middleware::Throttle;
use laravel::prelude::*;

use crate::http::handlers::{
    api_tokens, automation_runs, dashboard, graph, index_rebuilds, integrations, notes, search, sessions, tasks,
    vault_syncs,
};

pub fn routes(route: &mut Router) {
    route.middleware(RedirectIfAuthenticated).group(|route| {
        route.get("/login", sessions::create);
        route
            .post("/login", sessions::store)
            .middleware(Throttle::per_minute(10).bucket("login"));
    });

    route.middleware(Authenticate).group(|route| {
        route.delete("/logout", sessions::destroy);

        route.get("/", dashboard::show);

        route.get("/notes", notes::index);
        route.get("/notes/create", notes::create);
        route.post("/notes", notes::store);
        route.get("/notes/{note}", notes::show);
        route.get("/notes/{note}/edit", notes::edit);
        route.put("/notes/{note}", notes::update);
        route.delete("/notes/{note}", notes::destroy);

        route.get("/graph", graph::show);

        route.get("/tasks", tasks::index);
        route.put("/tasks/{note_task}", tasks::update);

        route.get("/search", search::index);

        route.get("/integrations", integrations::index);

        route.get("/api-tokens", api_tokens::index);
        route.post("/api-tokens", api_tokens::store);
        route.delete("/api-tokens/{api_token}", api_tokens::destroy);

        route.get("/automations", automation_runs::index);
        route.post("/automations", automation_runs::store);

        route.post("/vault-syncs", vault_syncs::store);
        route.post("/index-rebuilds", index_rebuilds::store);
    });

    route.fallback(async || laravel::abort(404));
}
