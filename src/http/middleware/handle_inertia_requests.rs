use laravel::inertia::{self, Props, props};
use laravel::prelude::*;
use serde::Serialize;

use crate::models::User;

#[derive(Serialize)]
struct SharedUser {
    id: u64,
    name: String,
    email: String,
}

#[derive(Serialize)]
struct SharedAuth {
    user: Option<SharedUser>,
}

pub struct HandleInertiaRequests;

impl inertia::Middleware for HandleInertiaRequests {
    async fn share(&self, request: &Request) -> laravel::Result<Props> {
        let user: Option<User> = request.user().await?;
        let auth = SharedAuth {
            user: user.map(|u| SharedUser {
                id: u.id,
                name: u.name,
                email: u.email,
            }),
        };

        Ok(props! {
            name => laravel::config().app.name.clone(),
            auth => auth,
            status => request.session().ok().and_then(|session| session.get::<String>("status")),
        })
    }

    fn error_page(&self) -> Option<&str> {
        Some("Error")
    }
}
