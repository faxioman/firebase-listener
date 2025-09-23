mod config;
mod crud;
mod listener;

use anyhow::{Result, Context};
use clap::Parser;
use firestore::FirestoreDb;
use std::path::PathBuf;
use tracing::info;
use tracing_subscriber;

#[derive(Parser, Debug)]
#[command(name = "firebase-bridge")]
#[command(author, version, about = "Firebase Bridge - Real-time listener and CRUD API for Firestore", long_about = None)]
struct Args {
    #[arg(short, long, help = "Path to Google Cloud service account JSON file")]
    service_account: PathBuf,

    #[arg(short, long, help = "Path to configuration YAML file")]
    config: PathBuf,

    #[arg(short, long, help = "Firebase project ID")]
    project_id: String,
}

#[tokio::main]
async fn main() -> Result<()> {
    // Install the TLS provider for rustls
    rustls::crypto::ring::default_provider()
        .install_default()
        .expect("Failed to install rustls crypto provider");

    tracing_subscriber::fmt::init();

    let args = Args::parse();
    info!("Starting Firebase Bridge");

    // Load configuration
    let config = config::load_config(&args.config)
        .context("Failed to load configuration")?;
    info!("Loaded configuration with {} listeners", config.listeners.len());

    // Initialize Firestore client
    let db = initialize_firestore_client(&args.service_account, &args.project_id).await?;
    info!("Connected to Firestore");

    // Clone necessary data for the spawned tasks
    let db_listener = db.clone();
    let db_crud = db.clone();
    let listener_configs = config.listeners.clone();
    let api_config = config.api.clone();

    // Start the listener module in a separate task
    let listener_handle = tokio::spawn(async move {
        if let Err(e) = listener::start_listener(db_listener, listener_configs).await {
            tracing::error!("Listener module failed: {}", e);
        }
    });

    // Start the CRUD API module in a separate task
    let crud_handle = tokio::spawn(async move {
        if let Err(e) = crud::start_crud_api(db_crud, api_config).await {
            tracing::error!("CRUD API module failed: {}", e);
        }
    });

    info!("Firebase Bridge is running. Press Ctrl+C to stop.");
    info!("- Listener module: Active (real-time listening)");
    info!("- CRUD API module: Active on http://{}:{}", config.api.host, config.api.port);
    
    // Wait for shutdown signal
    tokio::select! {
        _ = tokio::signal::ctrl_c() => {
            info!("Shutting down Firebase Bridge...");
        }
        _ = listener_handle => {
            tracing::error!("Listener module unexpectedly terminated");
        }
        _ = crud_handle => {
            tracing::error!("CRUD API module unexpectedly terminated");
        }
    }
    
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
