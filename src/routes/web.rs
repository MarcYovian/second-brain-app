use laravel::auth::{Authenticate, RedirectIfAuthenticated};
use laravel::http::middleware::{PreventRequestForgery, Throttle};
use laravel::prelude::*;

use crate::http::handlers::{
    api_tokens, automation_runs, dashboard, graph, index_rebuilds, integrations, notes, oauth, oauth_clients,
    oauth_metadata, search, sessions, tasks, vault_syncs,
};

pub fn routes(route: &mut Router) {
    route.get(
        "/.well-known/oauth-protected-resource",
        oauth_metadata::protected_resource,
    );
    route.get(
        "/.well-known/oauth-protected-resource/api/mcp",
        oauth_metadata::protected_resource_mcp,
    );
    route.get(
        "/.well-known/oauth-authorization-server",
        oauth_metadata::authorization_server,
    );

    route
        .post("/oauth/token", oauth::token)
        .without_middleware::<PreventRequestForgery>()
        .middleware(Throttle::per_minute(30).bucket("oauth"));
    route
        .post("/oauth/register", oauth::register)
        .without_middleware::<PreventRequestForgery>()
        .middleware(Throttle::per_minute(10).bucket("oauth-dcr"));

    route.middleware(RedirectIfAuthenticated).group(|route| {
        route.get("/login", sessions::create);
        route
            .post("/login", sessions::store)
            .middleware(Throttle::per_minute(10).bucket("login"));
    });

    route.middleware(Authenticate).group(|route| {
        route.delete("/logout", sessions::destroy);

        route.get("/oauth/authorize", oauth::authorize_show);
        route.post("/oauth/authorize", oauth::authorize_store);
        route.post("/oauth-clients", oauth_clients::store);
        route.delete("/oauth-clients/{o_auth_client}", oauth_clients::destroy);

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
