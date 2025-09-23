# Firebase Bridge Architecture

## Overview
Firebase Bridge is a Rust service that provides two main functionalities:
1. **Real-time Listener**: Listens to Firebase Firestore events and forwards them to HTTP endpoints
2. **CRUD API**: RESTful API for Create, Read, Update, and Delete operations on Firestore documents

Both modules run concurrently when the service starts.

## Core Components

### 1. Firebase Connection
- Uses Google Cloud service account for authentication
- Single shared connection used by both modules
- Maintains persistent connection for real-time updates and API operations

### 2. Listener Module (`listener.rs`)
**Purpose**: Real-time event processing and forwarding

- Uses Firestore Listen API for real-time document changes
- Receives push notifications when documents are added or modified
- In-memory state storage for listener resume tokens
- Supports multiple collection targets simultaneously
- Maps Firestore document changes to HTTP endpoints via YAML config
- Handles retries with exponential backoff

**Data Flow**:
1. Establishes real-time stream with Firestore
2. Firestore pushes document changes instantly (additions and modifications)
3. For each document change:
   - Sends a `document_changed` event to configured HTTP endpoint
   - Retries with exponential backoff on failure
   - Based on HTTP response code:
     - 200: Document remains in collection (normal processing)
     - 202/208: Document is deleted (already processed/accepted)
     - Other 2xx: Document remains in collection
     - Errors (4xx, 5xx): Retry up to max_retries times
4. Documents are only deleted when endpoint explicitly requests it

**Important Implementation Detail**: The listener runs in an infinite loop to maintain the gRPC stream connection alive. Without this, the listener handle would be dropped prematurely, causing connection errors.

### 3. CRUD API Module (`crud.rs`)
**Purpose**: RESTful interface for Firestore operations

**Endpoints**:
- `GET /api/collections/{collection}` - List documents with optional filtering
  - Query params: `limit`, `order_by`, `order_desc`
- `POST /api/collections/{collection}` - Create new document
- `GET /api/collections/{collection}/{doc_id}` - Get specific document
- `PUT /api/collections/{collection}/{doc_id}` - Update document
- `DELETE /api/collections/{collection}/{doc_id}` - Delete document
- `GET /health` - Health check endpoint

**Features**:
- No authentication (internal use only)
- CORS enabled for development
- JSON request/response format
- Auto-generated document IDs for POST requests
- Tracing middleware for request logging
- Documents are returned exactly as stored (no wrapping or modification)

### 4. Configuration Module (`config.rs`)
- YAML-based configuration for both modules
- Listener configuration: collections, events, endpoints, retry logic
- API configuration: host, port
- Shared configuration structure

## Module Architecture
```
main.rs
├── config.rs       # Configuration parsing and structures
├── listener.rs     # Real-time event listener module
└── crud.rs         # RESTful CRUD API module
```

## Concurrent Execution
- Both modules start as separate async tasks
- Share the same Firestore connection
- Independent failure handling - one module can fail without affecting the other
- Graceful shutdown on Ctrl+C

## Document Processing Strategy (Listener)
- **Event-driven behavior**: All document changes trigger `document_changed` events
- **Response-driven deletion**: Documents deleted only when endpoint returns 202/208
- **Simplified processing**: No distinction between additions and modifications
- **Retry mechanism**: Failed deliveries are retried with exponential backoff
- **Stateful processing**: Documents remain unless explicitly processed

## Implementation Details
- **Concurrency**: Modules run in separate Tokio tasks
- **HTTP Framework**: Axum for CRUD API, reqwest for listener HTTP calls
- **Streaming Strategy**: Real-time gRPC streaming with Firestore Listen API
- **State Management**: In-memory storage for listener resume tokens
- **Error Handling**: Automatic retry on connection errors
- **Efficiency**: Zero polling overhead for listener, instant event delivery

## Technology Stack
- **Language**: Rust
- **Firebase SDK**: firestore-rs (gRPC-based)
- **HTTP Server**: axum with tower middleware
- **HTTP Client**: reqwest with rustls
- **TLS**: rustls (pure Rust, no OpenSSL dependency)
- **Config Parser**: serde_yaml
- **Async Runtime**: tokio
- **Binary**: Statically linked with musl for portability

## API Response Format

### Document Response
Documents are returned exactly as they are stored in Firestore, without any wrapping or modification:
```json
{
  "field1": "value1",
  "field2": "value2",
  "nested": {
    "field": "value"
  }
}
```

### List Response
When listing documents, an array of documents is returned:
```json
[
  {
    "field1": "value1",
    "field2": "value2"
  },
  {
    "field1": "value3",
    "field2": "value4"
  }
]
```

### Error Response
```json
{
  "error": "Error description"
}
```

## Configuration Example
```yaml
# API settings (optional)
api:
  host: "0.0.0.0"
  port: 8080

# Listener settings
listeners:
  - collection: "sessions"
    endpoint: "https://api.example.com/webhook"
    max_retries: 3
```
