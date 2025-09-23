use anyhow::Result;
use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    response::Json,
    routing::{delete, get, post, put},
    Router,
};
use firestore::*;
use futures::StreamExt;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::Arc;
use tower_http::cors::CorsLayer;
use tower_http::trace::TraceLayer;
use tracing::{error, info};

use crate::config::ApiConfig;

#[derive(Clone)]
struct AppState {
    db: FirestoreDb,
}

#[derive(Debug, Deserialize)]
struct ListQuery {
    #[serde(default = "default_limit")]
    limit: u32,
    #[serde(default)]
    order_by: Option<String>,
    #[serde(default)]
    order_desc: bool,
}

fn default_limit() -> u32 {
    100
}

#[derive(Debug, Serialize)]
struct ErrorResponse {
    error: String,
}

pub async fn start_crud_api(db: FirestoreDb, config: ApiConfig) -> Result<()> {
    info!("Starting CRUD API module on {}:{}", config.host, config.port);

    let state = Arc::new(AppState { db });

    let app = Router::new()
        // Collection routes
        .route("/api/collections/{collection}", get(list_documents))
        .route("/api/collections/{collection}", post(create_document))
        .route("/api/collections/{collection}/{doc_id}", get(get_document))
        .route("/api/collections/{collection}/{doc_id}", put(update_document))
        .route("/api/collections/{collection}/{doc_id}", delete(delete_document_handler))
        
        // Health check
        .route("/health", get(health_check))
        
        .layer(CorsLayer::permissive())
        .layer(TraceLayer::new_for_http())
        .with_state(state);

    let listener = tokio::net::TcpListener::bind(format!("{}:{}", config.host, config.port))
        .await?;
    
    info!("CRUD API listening on http://{}:{}", config.host, config.port);
    
    axum::serve(listener, app).await?;
    
    Ok(())
}

async fn health_check() -> StatusCode {
    StatusCode::OK
}

async fn list_documents(
    Path(collection): Path<String>,
    Query(params): Query<ListQuery>,
    State(state): State<Arc<AppState>>,
) -> Result<Json<Vec<Value>>, (StatusCode, Json<ErrorResponse>)> {
    // Build query
    let mut query = state.db.fluent()
        .select()
        .from(collection.as_str());
    
    // Apply ordering if specified
    if let Some(order_field) = params.order_by {
        query = query.order_by([(
            order_field,
            if params.order_desc {
                FirestoreQueryDirection::Descending
            } else {
                FirestoreQueryDirection::Ascending
            },
        )]);
    }
    
    // Apply limit
    query = query.limit(params.limit);
    
    // Get documents as JSON directly
    let mut stream = query
        .obj()
        .stream_query_with_errors()
        .await
        .map_err(|e| {
            error!("Failed to list documents: {}", e);
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse {
                    error: format!("Failed to list documents: {}", e),
                }),
            )
        })?;
    
    let mut documents = Vec::new();
    while let Some(result) = stream.next().await {
        match result {
            Ok(doc) => documents.push(doc),
            Err(e) => {
                error!("Error in document stream: {}", e);
            }
        }
    }
    
    Ok(Json(documents))
}

async fn create_document(
    Path(collection): Path<String>,
    State(state): State<Arc<AppState>>,
    Json(payload): Json<Value>,
) -> Result<(StatusCode, Json<Value>), (StatusCode, Json<ErrorResponse>)> {
    // Generate document ID
    let doc_id = generate_document_id();
    
    // Create the document with the exact payload
    state.db.fluent()
        .insert()
        .into(&collection)
        .document_id(&doc_id)
        .object(&payload)
        .execute::<()>()
        .await
        .map_err(|e| {
            error!("Failed to create document: {}", e);
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse {
                    error: format!("Failed to create document: {}", e),
                }),
            )
        })?;
    
    // Return the exact document that was created
    Ok((
        StatusCode::CREATED,
        Json(payload),
    ))
}

async fn get_document(
    Path((collection, doc_id)): Path<(String, String)>,
    State(state): State<Arc<AppState>>,
) -> Result<Json<Value>, (StatusCode, Json<ErrorResponse>)> {
    // Get document as JSON Value directly
    let doc: Option<Value> = state.db.fluent()
        .select()
        .by_id_in(&collection)
        .obj()
        .one(&doc_id)
        .await
        .map_err(|e| {
            error!("Failed to get document: {}", e);
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse {
                    error: format!("Failed to get document: {}", e),
                }),
            )
        })?;
    
    match doc {
        Some(data) => Ok(Json(data)),
        None => Err((
            StatusCode::NOT_FOUND,
            Json(ErrorResponse {
                error: "Document not found".to_string(),
            }),
        )),
    }
}

async fn update_document(
    Path((collection, doc_id)): Path<(String, String)>,
    State(state): State<Arc<AppState>>,
    Json(payload): Json<Value>,
) -> Result<Json<Value>, (StatusCode, Json<ErrorResponse>)> {
    // Update the document with the exact payload
    state.db.fluent()
        .update()
        .in_col(&collection)
        .document_id(&doc_id)
        .object(&payload)
        .execute::<()>()
        .await
        .map_err(|e| {
            error!("Failed to update document: {}", e);
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse {
                    error: format!("Failed to update document: {}", e),
                }),
            )
        })?;
    
    // Return the exact updated document
    Ok(Json(payload))
}

async fn delete_document_handler(
    Path((collection, doc_id)): Path<(String, String)>,
    State(state): State<Arc<AppState>>,
) -> Result<StatusCode, (StatusCode, Json<ErrorResponse>)> {
    state.db.fluent()
        .delete()
        .from(&collection)
        .document_id(&doc_id)
        .execute()
        .await
        .map_err(|e| {
            error!("Failed to delete document: {}", e);
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse {
                    error: format!("Failed to delete document: {}", e),
                }),
            )
        })?;
    
    Ok(StatusCode::NO_CONTENT)
}

fn generate_document_id() -> String {
    // Generate a unique document ID similar to Firestore's auto-generated IDs
    use rand::Rng;
    const CHARSET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";
    let mut rng = rand::rng();
    
    (0..20)
        .map(|_| {
            let idx = rng.random_range(0..CHARSET.len());
            CHARSET[idx] as char
        })
        .collect()
}
