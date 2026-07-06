# Image Allowlist Policy

The service records image trust in `image_trust_records`.

## Trust Levels

- `unknown`: no known trust signal.
- `public_auditable`: image source/provenance is public and can be reviewed.
- `sdf_trusted`: image is published or allowlisted according to SDF criteria.
- `revoked`: image must not be used for new rebuilds.

## Enforcement

By default, the worker records image trust but does not block unknown images. Set:

```text
STELLAR_RFS_REQUIRE_TRUSTED_BUILD_IMAGE=true
```

to require `sdf_trusted` images for rebuild verification.

Revoked images are always blocked by the worker.

Build images are expected to be digest-pinned. The local MVP default is:

```text
docker.io/stellar/stellar-cli:26.1.0@sha256:84e888c26f6370e1b72d48ab0859fe76e3a6e6e1260d7c7d0205e8bc48dad64f
```

Set:

```text
STELLAR_RFS_REQUIRE_DIGEST_PINNED_BUILD_IMAGE=true
```

to reject mutable tag-only image references.

For local deployment, `STELLAR_RFS_TRUSTED_BUILD_IMAGES` accepts a comma-separated
allowlist of exact image references or digests. Database records created through
`POST /v1/image-trust-records` are considered trusted only when `allowlisted=true`
and `revoked=false`.

## Operations

Add or update an image trust record through:

```text
POST /v1/image-trust-records
```

Before production, this write endpoint must be protected by admin authentication and audit logging. Query API consumers should treat `image_trust_level` as a separate signal from rebuild success.
