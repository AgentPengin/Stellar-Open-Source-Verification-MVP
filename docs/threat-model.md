# Threat Model

## Assets

- Verification result integrity.
- Source artifact integrity.
- Build environment isolation.
- Image trust registry.
- Verifier result registry.
- Public query API availability.

## Main Threats

### Malicious Source Archive

Risk: tarball path traversal, symlink escape, oversized payload, or hidden build-time behavior.

Controls:

- Validate `tarball_sha256` before unpack.
- Use temporary isolated workspaces.
- Add archive path validation before production.
- Enforce upload/request size limits before production.

### Malicious Build

Risk: submitted code tries to exfiltrate secrets or affect the host.

Controls:

- Worker does not inject secrets into build containers.
- Build runs inside Docker with mounted source workspace only.
- Production must add CPU, memory, disk, network, and timeout limits.
- Production should prefer containerd/firecracker-style isolation if Docker socket risk is unacceptable.

### Untrusted Build Image

Risk: image deterministically rewrites output while still matching expected bytes.

Controls:

- Store image trust separately from rebuild status.
- Support `sdf_trusted`, `public_auditable`, `unknown`, and `revoked`.
- Block revoked images.
- Optionally require SDF-trusted images via `STELLAR_RFS_REQUIRE_TRUSTED_BUILD_IMAGE=true`.

### Verifier Disagreement

Risk: a single verifier result is treated as global truth.

Controls:

- Store per-verifier results.
- Query responses expose latest verifier/attestation signals separately.
- Consumers choose their trusted verifier set.

### API Abuse

Risk: write endpoints can be used to enqueue expensive builds.

Controls to add before production:

- Rate limits.
- Request body limits.
- Queue quotas.
- Auth for admin write endpoints.
- Abuse logs and temporary bans.

