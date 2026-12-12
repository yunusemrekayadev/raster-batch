# Raster Batch

A bilingual workspace for converting image batches for websites, product pages and design handoffs. Choose output formats and a maximum edge, see each job’s status, then download and verify the finished files.

![Raster Batch desktop workspace with image picker and conversion settings](docs/screenshots/workspace-en.png)

[Finished downloads](docs/screenshots/results-en.png) · [Turkish mobile workspace](docs/screenshots/workspace-tr.png)

## Features

- Select or drop up to eight JPEG, PNG or WebP files per batch, up to 8 MiB each.
- Choose WebP, JPEG and PNG outputs, with a longest edge of 640, 1280 or 1920 pixels.
- Preserve the aspect ratio, respect orientation metadata, and keep smaller images at their original size.
- Encode normalized 8-bit channels as lossless WebP, and composite transparency over white when converting to JPEG.
- Track uploads, queue progress, retries and failures. Download each output and inspect its SHA-256 digest.
- Switch between English and Turkish without losing the current image selection.
- Try the workspace with the included sample image. Jobs are scoped to the browser workspace.

## Technology

| Technology | Reason |
| --- | --- |
| React, TypeScript and Vite | Keep batch selection and job states typed and provide a small SPA build. |
| Rust, Axum and Tokio | Validate API inputs, serve the SPA and separate CPU-bound decoding from async I/O. |
| PostgreSQL and SQLx | Persist job state and claim work transactionally with `FOR UPDATE SKIP LOCKED`. |
| RustFS, Apache Arrow Object Store and AWS SigV4 | Store bytes privately, sign downloads, and bind direct upload tickets to a specific content length. |
| Rust image codecs | Decode JPEG, PNG and WebP, preserve aspect ratio and restrict decoder resource use. |
| Vitest, Rust tests and Playwright | Verify selection rules, queue recovery, storage integration and the production browser path. |

## Architecture

```mermaid
flowchart LR
    UI["React workspace"] -->|"Plan batch and read status"| API["Axum API"]
    UI -->|"Length-bound signed PUT"| S3[("Private S3 bucket")]
    API -->|"Seal source and sign downloads"| S3
    API --> PG[("PostgreSQL job queue")]
    PG --> Workers["Bounded Tokio workers"]
    Workers -->|"Read original and write variants"| S3
    Workers -->|"Publish job result and SHA-256"| PG
```

The browser sends image bytes directly to the S3 endpoint with a five-minute PUT URL bound to the expected content length. When the browser confirms the upload, Axum checks its length, performs an S3 copy into a separate private input key, and queues the job. Repeating confirmation for an already queued upload is safe. A later PUT to the staging key cannot change a sealed input.

The worker pool defaults to two. Each worker claims one job and performs image processing on Tokio’s blocking pool. A two-minute lease allows recovery after an interruption. A stale worker cannot replace the result recorded by a newer lease. Transient failures are retried with backoff, up to three attempts. Invalid media fails immediately. Dimensions are capped at 8,192 pixels on either axis and 24 million pixels total. The browser polls for progress and obtains a fresh three-minute signed URL for each download.

## Data model

```mermaid
erDiagram
    JOBS {
        uuid id PK
        string workspace
        string filename
        bigint source_bytes
        int edge
        array formats
        string status
        int attempts
        datetime run_after
        uuid lease
        datetime lease_until
        jsonb outputs
        string error
        datetime created_at
        datetime updated_at
    }
```

The [SQLx migration](migrations/20261213000000_create_jobs.sql) sets the state, size, and lease constraints. PostgreSQL stores the SHA-256 digest of the browser’s workspace token, and the token is held in an HTTP-only cookie. Source bytes and output bytes stay in the private bucket. The app signs only fixed object keys scoped to a job.

## Run locally

1. Install Docker with Compose v2 and clone the repository.
2. Copy `.env.example` to `.env`. Set a database password and unique S3 access and secret keys.
3. Build and start the service. Compose provisions the private RustFS bucket, and the application runs the database migration.

   ```sh
   docker compose up --build -d --wait
   ```

4. Open the [English workspace](http://127.0.0.1:4209/en) or the [Turkish workspace](http://127.0.0.1:4209/tr). Use the sample image or choose files, select output settings, and run the conversion.

The app and S3 API bind to loopback by default. PostgreSQL has no published port. For a hosted installation, put the app behind access controls and TLS, enable secure cookies, and set the exact app and S3 origins and the bucket CORS allowlist. Apply a storage lifecycle to expired incoming objects and adopt a retention policy for originals and outputs. The demo uses a browser-scoped workspace and has no account or organization provisioning.

## Tests

```sh
npm ci
npm run build
npm test
docker compose --profile verify run --rm --build verify
npx playwright install chromium
npm run test:e2e
npm run screenshots
```

Frontend tests cover file selection and translated values. The Rust suite checks codec results, input validation, checksums, duplicate confirmation, job lease recovery and browser workspace ownership. The storage test creates a separate PostgreSQL schema and uses its own S3 keys. Browser tests cover actual signed PUTs, checksum verification against downloaded bytes, failure handling, Turkish and English navigation, keyboard focus and automated accessibility.

GitHub Actions verifies pushes to `main`, `dev` and `test`, publishes the container image and test report, and records success in the matching GitHub Environment. The workflow produces build artifacts for each branch. Hosting is external.

## Project structure

```text
src/                     Axum API, PostgreSQL queue, storage, domain and Rust workers
migrations/              PostgreSQL schema
web/                     React and TypeScript workspace
ops/                     Private bucket initialization
tests/pipeline.rs         PostgreSQL and object-storage integration
tests/browser/            Chromium end-to-end tests
docs/screenshots/         English desktop and Turkish mobile previews
.github/workflows/       Branch and environment verification
```

## Portfolio focus

The project demonstrates direct object storage operations, bounded background processing, lease-based retries and checksum verification of stored artifacts.

## Future improvements

Add organization accounts, saved presets, aggregate batch downloads and scheduled storage cleanup.

## Visual asset

The built-in ImageGen tool created the [Alpine lake sample](web/public/media/alpine-lake.jpg). The workspace uses it as a real conversion input. DM Sans is self-hosted under the [SIL Open Font License](web/public/media/DM-Sans-LICENSE.txt).

<details>
<summary>Image generation prompt</summary>

Create a photorealistic editorial landscape photograph for a premium image-optimization workspace. A quiet bend of turquoise glacial lake surrounded by pale granite and dark alpine pines, cool smoky-blue mountain layers in the distance, with one small warm rust-colored trail hut near the middle-right for scale. Late-afternoon soft light, natural subdued color grading, finely resolved water, forest and stone detail useful for comparing image compression. Shot from a low overlook with clean horizontal layers in a wide landscape composition. No readable text, no watermarks, no signs, no people.

</details>

## License

[MIT](LICENSE)
