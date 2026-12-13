mod events;

use crate::Context;

pub fn new() -> axum::Router<std::sync::Arc<Context>> {
    axum::Router::new()
        .route(
            "/tasks/{task_id}/events",
            axum::routing::get(crate::diagnose(events::groups)),
        )
        .route(
            "/tasks/{task_id}/events/{first}/{last}",
            axum::routing::get(crate::diagnose(events::events)),
        )
}
