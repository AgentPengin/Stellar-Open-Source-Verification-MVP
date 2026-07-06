use axum::{extract::DefaultBodyLimit, Router};
use tower_http::{cors::CorsLayer, trace::TraceLayer};

use crate::{routes, state::AppState};

pub fn router(state: AppState) -> Router {
    let max_source_upload_bytes = state.config.max_source_upload_bytes;
    Router::new()
        .merge(routes::router())
        .with_state(state)
        .layer(DefaultBodyLimit::max(max_source_upload_bytes))
        .layer(CorsLayer::permissive())
        .layer(TraceLayer::new_for_http())
}
