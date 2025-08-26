# Firebase Listener Architecture

## Overview
A Rust binary that listens to Firebase Firestore events and forwards them to HTTP endpoints based on YAML configuration.

## Core Components

### 1. Firebase Connection
- Uses Google Cloud service account for authentication
- Establishes real-time connection to Firestore via gRPC streaming
- Maintains persistent connection for instant updates

### 2. Real-time Event Listener
- Uses Firestore Listen API for real-time document changes
- Receives push notifications when documents are added
- In-memory state storage for listener resume tokens
- Supports multiple collection targets simultaneously

### 3. HTTP Forwarder
- Maps Firestore events to HTTP endpoints via YAML config
- Sends POST requests with event data and document content
- Handles retries and errors

### 4. Configuration
- YAML-based configuration for event-to-endpoint mapping
- Supports multiple collection listeners
- Configurable endpoints per event type

## Data Flow
1. Service account authenticates with Firebase
2. Listener establishes real-time stream with Firestore
3. Firestore pushes document changes to listener instantly (including initial snapshot)
4. For each document:
   - Attempts to send to configured HTTP endpoint
   - Retries with exponential backoff on failure
   - Based on HTTP response code:
     - 200: Document remains in collection (normal processing)
     - 202/208: Document is deleted (already processed/accepted)
     - Errors: Retry up to max_retries times
5. Documents are only deleted when endpoint explicitly requests it

## Document Processing Strategy
- **Response-driven behavior**: HTTP status codes control document lifecycle
- **Stateful processing**: Documents remain unless explicitly processed
- **Crash recovery**: If service restarts, unprocessed documents are still in collection
- **Retry mechanism**: Failed deliveries are retried with exponential backoff
- **No data loss**: Documents are only deleted on explicit success codes

## Implementation Details
- **Streaming Strategy**: Real-time gRPC streaming with Firestore Listen API
- **State Management**: In-memory storage for listener resume tokens
- **Concurrency**: All collections handled by single listener with multiple targets
- **Error Handling**: Automatic retry on connection errors
- **Efficiency**: Zero polling overhead, instant event delivery

## Technology Stack
- **Language**: Rust
- **Firebase SDK**: firestore-rs (gRPC-based)
- **HTTP Client**: reqwest with rustls
- **TLS**: rustls (pure Rust, no OpenSSL dependency)
- **Config Parser**: serde_yaml
- **Async Runtime**: tokio
- **Binary**: Statically linked with musl for portability
