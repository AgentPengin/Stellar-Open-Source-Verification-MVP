# Hackathon Submission Guide

This document explains the project in the language a judge can evaluate quickly.

## Project Summary

Stellar Open Source Verification MVP is an RFS-ready MVP for Soroban contract
source verification.

The core question is simple:

> Given a deployed Soroban Contract ID, can we prove that a specific source tree
> rebuilds to the same Wasm hash that is deployed on Stellar?

The service answers this by:

1. Reading the deployed contract from Stellar RPC.
2. Resolving the on-chain Wasm hash and, when available, Wasm bytes.
3. Parsing SEP-58 metadata from the Wasm.
4. Fetching source from public Git, HTTPS tarball, uploaded tarball, IPFS, or
   private content-addressed source.
5. Rebuilding in a digest-pinned Docker build image.
6. Comparing rebuilt Wasm hash with on-chain Wasm hash.
7. Returning `verified`, `mismatch`, `failed`, `unsupported_source`, or
   `private_source_pending_auditor`.

## RFS Requirement Mapping

| RFS need | MVP status |
| --- | --- |
| Public hosted verification API | Implemented as Axum API under `/v1` |
| Verify Soroban source by rebuild | Implemented by background worker |
| Contract ID to on-chain Wasm hash | Implemented with Soroban RPC |
| SEP-58 metadata parsing | Implemented for `contractmetav0` |
| Public Git source | Implemented |
| Hosted tarball source | Implemented |
| Uploaded tarball source | Implemented as `rfs://sources/{sha256}` |
| IPFS source | Implemented through configurable gateway |
| Private content-addressed source | Represented as `private_source_pending_auditor` |
| Public query API by contract / Wasm | Implemented |
| Multi-verifier disagreement | Implemented through `/v1/verifiers` and `/v1/verifier-results` |
| SEP-55 attestation as separate signal | Implemented as separate attestation field |
| Testnet support | Implemented and used by demo |
| Mainnet support | Configurable; not the primary demo path |

## Architecture

```mermaid
flowchart TD
    A["User / UI / API client"] --> B["POST /v1/verifications/auto or /v1/verifications"]
    B --> C["Soroban RPC resolver"]
    C --> D["On-chain Wasm hash / Wasm bytes"]
    D --> E["SEP-58 metadata parser"]
    E --> F["Source resolver"]
    F --> G["Public Git / Tarball / Upload / IPFS / Private hash"]
    G --> H["Docker rebuild worker"]
    H --> I["Rebuilt Wasm hash"]
    I --> J["Compare with on-chain hash"]
    J --> K["Public API result"]
    K --> L["Explorer / Wallet / UI / Lab"]
```

## What Is In Scope For The Hackathon MVP

- Local or self-hosted demo.
- Testnet-focused verification.
- Public GitHub shortcut for easy demo.
- Generic public Git through the standard API.
- Tarball upload and content-addressed local artifact storage.
- Clear API responses for downstream tools.
- Multi-verifier result modeling.
- Basic build sandbox limits and digest-pinned build image policy.

## What Is Intentionally Not Production-Ready Yet

- No production uptime guarantee.
- No external object store requirement for local demo.
- No distributed queue requirement for local demo.
- No full security audit.
- No private Git credentials.
- No production-grade rate limiting.
- Mainnet RPC must be configured by the operator.

This is deliberate. For the hackathon, the important part is proving the source
verification workflow end to end.

## Main Demo Paths

1. **Verified**
   - UI: `Fill Verified sample`
   - Expected result: `VERIFIED`
   - Meaning: rebuilt Wasm hash equals on-chain Wasm hash.

2. **Mismatch**
   - UI: `Fill Mismatch sample`
   - Expected result: `MISMATCH`
   - Meaning: source builds, but it is not the same contract as the deployed one.

3. **Failed**
   - UI: `Fill Failed sample`
   - Expected result: `FAILED`
   - Meaning: source/build configuration is invalid, so verification cannot finish.

4. **Contract ID only**
   - UI: `Contract ID only (SEP-58 auto)`
   - Expected result:
     - If Wasm contains full SEP-58 metadata: backend verifies automatically.
     - If metadata is missing: UI explains that manual source submission is needed.

5. **API smoke test**
   - Run `.\scripts\demo-smoke.ps1`.
   - Expected result: health, public schema, upload, and multi-verifier checks pass.

## Privacy And Tracking

The MVP stores only verification-related technical data:

- network
- contract ID
- Wasm hash
- source metadata
- source artifact hash/URI
- build result
- verifier results

It does not require user accounts for local demo mode.

## Roadmap After Hackathon

1. Production deployment with object storage and queue workers.
2. Signed verifier results and stronger verifier identity.
3. Mainnet regression suite against real deployed contracts.
4. Trusted build image governance and SDF allowlist synchronization.
5. Audit, monitoring, retention policy, and abuse protection.
