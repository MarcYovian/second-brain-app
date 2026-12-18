use laravel::foundation::ApplicationBuilder;
use laravel::{Application, inertia, model};

use crate::config::EmbedderConfig;
use crate::http::middleware::{HandleInertiaRequests, example_middleware};
use crate::models::User;
use crate::routes;
use crate::services::Embedder;

laravel::db::migrations!(fn migrations = "database/migrations");

pub fn configure() -> ApplicationBuilder {
    Application::configure()
        .with_migrations(migrations())
        .with_schema(laravel::db::schema!("database/schema"))
        .with_auth(|auth, _| {
            auth.session::<model::Users<User>>();
        })
        .with_routing(|routing, _| {
            routing
                .web(routes::web::routes)
                .api(routes::api::routes)
                .channels(routes::channels::routes)
                .health("/up");
        })
        .with_services(|app| {
            let embedder = Embedder::from_config(app.config().section::<EmbedderConfig>());
            app.instance(embedder.clone());
            app.search().embed_with(move |texts| {
                let embedder = embedder.clone();
                async move { embedder.embed_texts(texts).await }
            });
        })
        .with_middleware(|middleware, _| {
            middleware.trust_proxies(["*"]).web(|web| {
                web.append(inertia::middleware(HandleInertiaRequests))
                    .append(example_middleware);
            });
        })
}

pub fn create() -> Application {
    configure().create()
}
