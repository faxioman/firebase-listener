# Firebase Bridge

A comprehensive Rust service that bridges Firebase Firestore with external systems through real-time event listening and a RESTful CRUD API.

## Features

### Listener Module
- Real-time Firestore collection listening using gRPC streaming
- Document change detection (additions and modifications)
- Retry logic with exponential backoff
- Configurable collection-to-HTTP endpoint mapping
- Multiple collection support

### CRUD API Module
- RESTful API for Firestore operations
- Create, Read, Update, Delete documents
- List documents with filtering and sorting
- Auto-generated document IDs
- JSON request/response format
- No authentication (internal use only)

## Prerequisites
- Rust 1.70+
- Google Cloud service account JSON file
- Firebase project with Firestore enabled

**Note**: This project uses pure Rust TLS (rustls) and doesn't require OpenSSL.

## Installation

### Using Cargo
```bash
cargo build --release
```

### Using Docker
```bash
docker pull faxioman/firebase-bridge:latest
```

### Build Docker image locally
```bash
docker build -t firebase-bridge .
```

## Usage

### Native Binary
```bash
./target/release/firebase-bridge \
    --service-account path/to/service-account.json \
    --config config.yaml \
    --project-id your-project-id
```

### Docker
```bash
docker run -p 8080:8080 \
           -v $(pwd)/config.yaml:/config/config.yaml \
           -v $(pwd)/service-account.json:/config/service-account.json \
           faxioman/firebase-bridge:latest \
           --config /config/config.yaml \
           --service-account /config/service-account.json \
           --project-id your-project-id
```

### Docker Compose
1. Copy `.env.example` to `.env` and configure:
   ```bash
   cp .env.example .env
   # Edit .env with your PROJECT_ID
   ```

2. Ensure you have `config.yaml` and `service-account.json` in the project directory

3. Run:
   ```bash
   docker-compose up -d
   ```

## Configuration
Create a `config.yaml` file to configure both modules:

```yaml
# API Configuration (optional)
api:
  host: "0.0.0.0"  # defaults to 0.0.0.0
  port: 8080       # defaults to 8080

# Listener Configuration
listeners:
  - collection: "sessions"
    endpoint: "https://your-api.com/webhook/session-changed"
    max_retries: 3  # Optional: number of retry attempts (default: 3)
```

### Configuration Options
**API Module**:
- `api.host`: Bind address for the API server (optional, default: "0.0.0.0")
- `api.port`: Port for the API server (optional, default: 8080)

**Listener Module**:
- `collection`: Source collection to monitor (required)
- `endpoint`: HTTP endpoint to send document changes to (required)
- `max_retries`: Maximum retry attempts with exponential backoff (optional, default: 3)

## CRUD API Endpoints

### List Documents
```bash
GET /api/collections/{collection}?limit=50&order_by=name&order_desc=false
```

### Create Document
```bash
POST /api/collections/{collection}
Content-Type: application/json

{
  "name": "John Doe",
  "email": "john@example.com"
}
```

### Get Document
```bash
GET /api/collections/{collection}/{document_id}
```

### Update Document
```bash
PUT /api/collections/{collection}/{document_id}
Content-Type: application/json

{
  "name": "Jane Doe"
}
```

### Delete Document
```bash
DELETE /api/collections/{collection}/{document_id}
```

### Health Check
```bash
GET /health
```

## Listener HTTP Response Handling
The listener module handles different HTTP status codes:
- **200 OK**: Event processed successfully, document remains in collection
- **202 Accepted**: Event accepted for processing, document will be deleted
- **208 Already Reported**: Event was already processed, document will be deleted
- **Other success codes (2xx)**: Treated as success, document remains
- **Error codes (4xx, 5xx)**: Retry with exponential backoff

All document changes (additions and modifications) are sent as `document_changed` events to the configured endpoint.

## Development
```bash
cargo run -- \
    --service-account path/to/service-account.json \
    --config config.yaml \
    --project-id your-project-id

# The service will start both modules:
# - Listener: Real-time event processing
# - API: Available at http://localhost:8080
```

## Testing
```bash
cargo test
```

## Troubleshooting

### TLS Provider Error
The application automatically configures the TLS provider at startup. If you encounter any TLS-related issues, ensure that the `rustls` dependency with the `ring` feature is properly installed.
