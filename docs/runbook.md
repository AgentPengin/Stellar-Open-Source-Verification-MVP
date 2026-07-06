# Operations Runbook

## Local Startup

1. Install Rust.
2. Copy `.env.example` to `.env`.
3. Start dependencies:

```powershell
docker compose up -d postgres redis
```

4. Run the API:

```powershell
cargo run -p stellar-rfs-api
```

## Docker Startup

```powershell
docker compose up --build
```

The API container mounts `/var/run/docker.sock` so the worker can run build containers.

## Health Checks

- API: `GET /healthz`
- Version: `GET /version`
- Database: app startup applies migrations when `STELLAR_RFS_DATABASE_URL` is set.

## Worker Behavior

The background worker:

1. Polls queued verification requests.
2. Resolves target Wasm hash from request or local `contracts` table.
3. Fetches source from Git, tarball, IPFS gateway, or private source staging.
4. Runs Docker rebuild using `bldimg` and `bldopt`.
5. Selects `wasm_output`, or requires exactly one Wasm artifact.
6. Hashes the built Wasm.
7. Records `verified` or `mismatch`.
8. Records SEP-55 GitHub attestation status separately. Attestation lookup
   failures do not overwrite a successful rebuild result.
9. Publishes the local verifier result.

## Production Notes

- Put the API behind HTTPS.
- Add auth/rate limits to write endpoints.
- Run Postgres backups.
- Monitor queue depth, job duration, API latency, build failures, and Docker failures.
- Keep `STELLAR_RFS_REQUIRE_TRUSTED_BUILD_IMAGE=true` once SDF allowlist integration is ready.
