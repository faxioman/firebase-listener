use anyhow::{Result, Context};
use clap::Parser;
use firestore::*;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use tracing::{error, info, debug, warn};
use tracing_subscriber;

#[derive(Parser, Debug)]
#[command(author, version, about, long_about = None)]
struct Args {
    #[arg(short, long, help = "Path to Google Cloud service account JSON file")]
    service_account: PathBuf,

    #[arg(short, long, help = "Path to configuration YAML file")]
    config: PathBuf,

    #[arg(short, long, help = "Firebase project ID")]
    project_id: String,
}

#[derive(Debug, Deserialize, Serialize)]
struct Config {
    listeners: Vec<ListenerConfig>,
}

#[derive(Debug, Deserialize, Serialize, Clone)]
struct ListenerConfig {
    collection: String,
    events: Vec<EventConfig>,
    #[serde(default = "default_retry_count")]
    max_retries: u32,
}

fn default_retry_count() -> u32 {
    3
}

#[derive(Debug, Deserialize, Serialize, Clone)]
struct EventConfig {
    #[serde(rename = "type")]
    event_type: String,
    endpoint: String,
}

#[tokio::main]
async fn main() -> Result<()> {
    // Install the TLS provider for rustls
    rustls::crypto::ring::default_provider()
        .install_default()
        .expect("Failed to install rustls crypto provider");

    tracing_subscriber::fmt::init();

    let args = Args::parse();
    info!("Starting Firebase Listener");

    // Load configuration
    let config_content = std::fs::read_to_string(&args.config)
        .context("Failed to read configuration file")?;
    let config: Config = serde_yaml::from_str(&config_content)
        .context("Failed to parse configuration YAML")?;
    info!("Loaded configuration with {} listeners", config.listeners.len());

    // Initialize Firestore client
    let db = initialize_firestore_client(&args.service_account, &args.project_id).await?;
    info!("Connected to Firestore");

    // Create the listener with memory storage
    let mut listener = db.create_listener(
        FirestoreMemListenStateStorage::new()
    ).await?;

    // Add targets for each configured collection
    let mut target_id: u32 = 1;
    let mut target_configs: HashMap<u32, ListenerConfig> = HashMap::new();
    
    for listener_config in &config.listeners {
        info!("Setting up listener for collection: {}", listener_config.collection);
        
        // Create a target for this collection
        let target = FirestoreListenerTarget::new(target_id);
        
        // Add query listener for the collection
        db.fluent()
            .select()
            .from(listener_config.collection.as_str())
            .listen()
            .add_target(target, &mut listener)?;
        
        target_configs.insert(target_id, listener_config.clone());
        target_id += 1;
    }

    let db_clone = db.clone();

    // Start listening
    let _listener_handle = listener
        .start(move |event| {
            let target_configs = target_configs.clone();
            let db = db_clone.clone();
            
            async move {
                match event {
                    FirestoreListenEvent::DocumentChange(ref doc_change) => {
                        debug!("Document change detected: {:?}", doc_change);
                        
                        // Find which collection this belongs to by target_id
                        for target_id in &doc_change.target_ids {
                            let target_id_u32 = *target_id as u32;
                            if let Some(config) = target_configs.get(&target_id_u32) {
                                // Process document
                                if let Some(doc) = &doc_change.document {
                                    if let Err(e) = process_document(
                                        &db,
                                        doc,
                                        config
                                    ).await {
                                        error!("Failed to process document: {}", e);
                                    }
                                }
                            }
                        }
                    }
                    FirestoreListenEvent::TargetChange(ref target_change) => {
                        debug!("Target change: {:?}", target_change);
                    }
                    _ => {
                        debug!("Received other listen event: {:?}", event);
                    }
                }
                Ok(())
            }
        })
        .await?;

    info!("Firebase Listener is running (real-time listening). Press Ctrl+C to stop.");
    
    // Wait for shutdown signal
    tokio::signal::ctrl_c().await?;
    info!("Shutting down...");
    
    Ok(())
}

async fn initialize_firestore_client(
    service_account_path: &PathBuf,
    project_id: &str,
) -> Result<FirestoreDb> {
    // Set environment variable for Google credentials
    std::env::set_var("GOOGLE_APPLICATION_CREDENTIALS", service_account_path);
    
    // Create Firestore client
    let db = FirestoreDb::new(project_id).await
        .context("Failed to initialize Firestore client")?;
    
    Ok(db)
}

async fn process_document(
    db: &FirestoreDb,
    document: &gcloud_sdk::google::firestore::v1::Document,
    config: &ListenerConfig,
) -> Result<()> {
    // Extract document ID from the full path
    let doc_id = document.name
        .split('/')
        .last()
        .unwrap_or("unknown");

    info!("Processing document: {} from collection: {}", doc_id, config.collection);
    
    // Try to send to endpoints with retry logic
    for event_config in &config.events {
        if event_config.event_type == "document_added" {
            let mut attempts = 0;
            let mut should_delete = false;
            
            while attempts < config.max_retries {
                attempts += 1;
                match send_to_endpoint(
                    document,
                    &event_config.endpoint,
                    &config.collection,
                    attempts
                ).await {
                    Ok(status_code) => {
                        if status_code == 202 || status_code == 208 {
                            info!("Received status code {}. Will delete document.", status_code);
                            should_delete = true;
                        } else if status_code == 200 {
                            info!("Successfully sent document {} (status: 200)", doc_id);
                        } else {
                            warn!("Received unexpected status code: {}", status_code);
                        }
                        break; // Success, no need to retry
                    }
                    Err(e) => {
                        if attempts < config.max_retries {
                            warn!("Attempt {}/{} failed for document {}: {}. Retrying...", 
                                attempts, config.max_retries, doc_id, e);
                            // Exponential backoff
                            tokio::time::sleep(std::time::Duration::from_secs(2_u64.pow(attempts - 1))).await;
                        } else {
                            error!("Failed to send document {} after {} attempts: {}", 
                                doc_id, config.max_retries, e);
                        }
                    }
                }
            }
            
            // Delete document if requested by endpoint
            if should_delete {
                if let Err(e) = delete_document(db, &config.collection, doc_id).await {
                    error!("Failed to delete document {}: {}", doc_id, e);
                } else {
                    info!("Successfully deleted document {} from {}", doc_id, config.collection);
                }
            }
        }
    }
    
    Ok(())
}

async fn send_to_endpoint(
    document: &gcloud_sdk::google::firestore::v1::Document,
    endpoint: &str,
    collection: &str,
    attempt: u32,
) -> Result<u16> {
    let doc_id = document.name.split('/').last().unwrap_or("unknown");
    
    info!("Sending document {} to {} (attempt {})", doc_id, endpoint, attempt);
    
    // Convert Firestore document fields to JSON
    let mut json_fields = serde_json::Map::new();
    for (key, value) in &document.fields {
        json_fields.insert(
            key.clone(),
            firestore_value_to_json(value)
        );
    }
    
    // Prepare the payload
    let payload = serde_json::json!({
        "event_type": "document_added",
        "collection": collection,
        "document_id": doc_id,
        "data": json_fields,
        "created_time": document.create_time.as_ref().map(|t| t.seconds),
        "update_time": document.update_time.as_ref().map(|t| t.seconds),
        "timestamp": chrono::Utc::now().to_rfc3339(),
    });
    
    // Send HTTP POST request
    let client = reqwest::Client::new();
    let response = client
        .post(endpoint)
        .json(&payload)
        .timeout(std::time::Duration::from_secs(30))
        .send()
        .await
        .context("Failed to send HTTP request")?;
    
    let status = response.status().as_u16();
    
    if !response.status().is_success() && status != 202 && status != 208 {
        return Err(anyhow::anyhow!("HTTP request failed with status: {}", status));
    }
    
    Ok(status)
}

async fn delete_document(
    db: &FirestoreDb,
    collection: &str,
    doc_id: &str,
) -> Result<()> {
    db.fluent()
        .delete()
        .from(collection)
        .document_id(doc_id)
        .execute()
        .await
        .context("Failed to delete document")?;
    
    Ok(())
}

fn firestore_value_to_json(value: &gcloud_sdk::google::firestore::v1::Value) -> serde_json::Value {
    use gcloud_sdk::google::firestore::v1::value::ValueType;
    
    match &value.value_type {
        Some(ValueType::StringValue(s)) => serde_json::json!(s),
        Some(ValueType::IntegerValue(i)) => serde_json::json!(i),
        Some(ValueType::DoubleValue(d)) => serde_json::json!(d),
        Some(ValueType::BooleanValue(b)) => serde_json::json!(b),
        Some(ValueType::NullValue(_)) => serde_json::json!(null),
        Some(ValueType::MapValue(map)) => {
            let mut json_map = serde_json::Map::new();
            for (key, val) in &map.fields {
                json_map.insert(key.clone(), firestore_value_to_json(val));
            }
            serde_json::Value::Object(json_map)
        },
        Some(ValueType::ArrayValue(arr)) => {
            let json_array: Vec<serde_json::Value> = arr.values
                .iter()
                .map(firestore_value_to_json)
                .collect();
            serde_json::json!(json_array)
        },
        Some(ValueType::TimestampValue(ts)) => {
            serde_json::json!({
                "seconds": ts.seconds,
                "nanos": ts.nanos
            })
        },
        _ => serde_json::json!(null)
    }
}