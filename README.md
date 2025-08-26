# Firebase Listener

A lightweight Rust service that listens to Firebase Firestore collections in real-time and forwards document events to HTTP endpoints.

## Features
- Real-time Firestore collection listening using gRPC streaming
- Document addition detection
- Smart document handling based on HTTP response codes
- Retry logic with exponential backoff
- Configurable event-to-HTTP endpoint mapping  
- Service account authentication
- Async event processing
- Multiple collection support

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
docker pull faxioman/firebase-listener:latest
```

### Build Docker image locally
```bash
docker build -t firebase-listener .
```

## Usage

### Native Binary
```bash
./target/release/firebase-listener \
    --service-account path/to/service-account.json \
    --config config.yaml \
    --project-id your-project-id
```

### Docker
```bash
docker run -v $(pwd)/config.yaml:/config/config.yaml \
           -v $(pwd)/service-account.json:/config/service-account.json \
           faxioman/firebase-listener:latest \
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
Create a `config.yaml` file to map Firestore events to HTTP endpoints:

```yaml
listeners:
  - collection: "sessions"
    max_retries: 3  # Optional: number of retry attempts (default: 3)
    events:
      - type: "document_added"
        endpoint: "https://your-api.com/webhook/session-created"
```

### Configuration Options
- `collection`: Source collection to monitor (required)
- `max_retries`: Maximum retry attempts with exponential backoff (optional, default: 3)
- `events`: List of event mappings (required)

### HTTP Response Handling
The service handles different HTTP status codes:
- **200 OK**: Event processed successfully, document remains in collection
- **202 Accepted**: Event accepted for processing, document will be deleted
- **208 Already Reported**: Event was already processed, document will be deleted
- **Other success codes (2xx)**: Treated as success, document remains
- **Error codes (4xx, 5xx)**: Retry with exponential backoff

## Development
```bash
cargo run -- \
    --service-account path/to/service-account.json \
    --config config.yaml \
    --project-id your-project-id
```

## Testing
```bash
cargo test
```

## Troubleshooting

### TLS Provider Error
The application automatically configures the TLS provider at startup. If you encounter any TLS-related issues, ensure that the `rustls` dependency with the `ring` feature is properly installed.
