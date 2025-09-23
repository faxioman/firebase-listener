use anyhow::Result;
use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    response::Json,
    routing::{delete, get, post, put},
    Router,
};
use firestore::*;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::Arc;
use tower_http::cors::CorsLayer;
use tower_http::trace::TraceLayer;
use tracing::{error, info};

use crate::config::ApiConfig;
use crate::listener::firestore_value_to_json;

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

#[derive(Debug, Serialize, Deserialize)]
struct DocumentResponse {
    id: String,
    data: Value,
    create_time: Option<i64>,
    update_time: Option<i64>,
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
        .route("/api/collections/:collection", get(list_documents))
        .route("/api/collections/:collection", post(create_document))
        .route("/api/collections/:collection/:doc_id", get(get_document))
        .route("/api/collections/:collection/:doc_id", put(update_document))
        .route("/api/collections/:collection/:doc_id", delete(delete_document_handler))
        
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
) -> Result<Json<Vec<DocumentResponse>>, (StatusCode, Json<ErrorResponse>)> {
    // Get documents as raw Document type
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
    
    // Get raw documents
    let stream_result = query
        .stream_query_with_errors()
        .await;
    
    let mut documents = Vec::new();
    
    match stream_result {
        Ok(mut stream) => {
            use futures::StreamExt;
            while let Some(result) = stream.next().await {
                match result {
                    Ok(doc) => {
                        let mut data = serde_json::Map::new();
                        for (key, value) in &doc.fields {
                            data.insert(key.clone(), firestore_value_to_json(value));
                        }
                        
                        documents.push(DocumentResponse {
                            id: doc.name.split('/').last().unwrap_or("").to_string(),
                            data: Value::Object(data),
                            create_time: doc.create_time.as_ref().map(|t| t.seconds),
                            update_time: doc.update_time.as_ref().map(|t| t.seconds),
                        });
                    }
                    Err(e) => {
                        error!("Error in document stream: {}", e);
                    }
                }
            }
        }
        Err(e) => {
            error!("Failed to list documents: {}", e);
            return Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse {
                    error: format!("Failed to list documents: {}", e),
                }),
            ));
        }
    }
    
    Ok(Json(documents))
}

async fn create_document(
    Path(collection): Path<String>,
    State(state): State<Arc<AppState>>,
    Json(payload): Json<Value>,
) -> Result<(StatusCode, Json<DocumentResponse>), (StatusCode, Json<ErrorResponse>)> {
    // Generate document ID
    let doc_id = generate_document_id();
    
    // Create the document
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
    
    // Get the created document to return its metadata
    let created_doc: Option<Value> = state.db.fluent()
        .select()
        .by_id_in(&collection)
        .obj()
        .one(&doc_id)
        .await
        .map_err(|e| {
            error!("Failed to fetch created document: {}", e);
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse {
                    error: format!("Failed to fetch created document: {}", e),
                }),
            )
        })?;
    
    // Since we just created it, we know it exists
    let data = created_doc.unwrap_or(payload.clone());
    
    Ok((
        StatusCode::CREATED,
        Json(DocumentResponse {
            id: doc_id,
            data,
            create_time: Some(chrono::Utc::now().timestamp()),
            update_time: Some(chrono::Utc::now().timestamp()),
        }),
    ))
}

async fn get_document(
    Path((collection, doc_id)): Path<(String, String)>,
    State(state): State<Arc<AppState>>,
) -> Result<Json<DocumentResponse>, (StatusCode, Json<ErrorResponse>)> {
    // Get document as JSON Value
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
        Some(data) => {
            Ok(Json(DocumentResponse {
                id: doc_id,
                data,
                create_time: None,
                update_time: None,
            }))
        }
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
) -> Result<Json<DocumentResponse>, (StatusCode, Json<ErrorResponse>)> {
    // Update the document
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
    
    Ok(Json(DocumentResponse {
        id: doc_id,
        data: payload,
        create_time: None,
        update_time: Some(chrono::Utc::now().timestamp()),
    }))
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
    let mut rng = rand::thread_rng();
    
    (0..20)
        .map(|_| {
            let idx = rng.gen_range(0..CHARSET.len());
            CHARSET[idx] as char
        })
        .collect()
}
