# MVP UI Integration

This document describes how the static UI talks to the backend.

## Main User Modes

The UI supports six verification modes:

1. `Contract ID only (SEP-58 auto)`
2. `GitHub shortcut`
3. `Public Git repo`
4. `Hosted tarball URL`
5. `Upload tarball`
6. `IPFS source`

The preferred RFS flow is Contract ID only:

```http
POST /v1/verifications/auto
```

If the contract Wasm has complete SEP-58 metadata, the backend can infer source
location and queue the rebuild automatically. If metadata is missing, the UI
shows a simple fallback message and the user can submit source manually.

## GitHub Shortcut

The GitHub shortcut is a demo convenience endpoint:

```http
POST /v1/verifications/github
```

Minimum request:

```json
{
  "network": "testnet",
  "contract_id": "C...",
  "source_repo": "https://github.com/owner/repo"
}
```

The backend resolves the default branch HEAD to a full commit SHA before
queueing the request.

Use advanced fields when needed:

```json
{
  "network": "testnet",
  "contract_id": "C...",
  "source_repo": "https://github.com/owner/repo",
  "source_rev": "0123456789abcdef0123456789abcdef01234567",
  "source_path": "contracts/hello",
  "wasm_output": "target/wasm32v1-none/release/hello.wasm"
}
```

## Generic Source Submission

The standard endpoint is:

```http
POST /v1/verifications
```

Public Git:

```json
{
  "network": "testnet",
  "contract_id": "C...",
  "source_mode": "public_git",
  "sep58_metadata": {
    "source_repo": "https://gitlab.com/owner/repo.git",
    "source_rev": "0123456789abcdef0123456789abcdef01234567"
  }
}
```

Hosted tarball:

```json
{
  "network": "testnet",
  "contract_id": "C...",
  "source_mode": "hosted_tarball",
  "sep58_metadata": {
    "source_uri": "https://example.com/source.tar.gz",
    "source_sha256": "64_hex_chars"
  }
}
```

IPFS:

```json
{
  "network": "testnet",
  "contract_id": "C...",
  "source_mode": "ipfs",
  "sep58_metadata": {
    "source_uri": "ipfs://CID",
    "source_sha256": "64_hex_chars"
  }
}
```

Uploaded tarball:

```http
POST /v1/source-artifacts
Content-Type: multipart/form-data
```

Then use the returned `rfs://sources/{sha256}` URI:

```json
{
  "network": "testnet",
  "contract_id": "C...",
  "source_mode": "hosted_tarball",
  "sep58_metadata": {
    "source_uri": "rfs://sources/64_hex_chars",
    "source_sha256": "64_hex_chars"
  }
}
```

## Polling

After submission, the UI polls:

```http
GET /v1/verifications/{verification_id}
```

Final statuses:

- `verified`
- `mismatch`
- `failed`
- `unsupported_source`
- `private_source_pending_auditor`

## UI Result Fields

The UI displays:

- Contract ID
- Source mode
- Source commit
- On-chain Wasm hash
- Rebuilt Wasm hash
- Source URI
- Build image
- Image trust
- Verifier results
- Build log summary

## Demo Samples

The UI has three sample buttons:

- `Fill Verified sample`: expected final status is `VERIFIED`.
- `Fill Mismatch sample`: expected final status is `MISMATCH`.
- `Fill Failed sample`: expected final status is `FAILED`.

These samples are meant to show the three most important outcomes quickly.
