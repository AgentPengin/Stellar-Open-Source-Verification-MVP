# Project Submission Info

## Project Name

Stellar Open Source Verification MVP

## Problem Statement

Soroban smart contracts are deployed to Stellar as Wasm artifacts, but users,
explorers, wallets, and auditors need a reliable way to know whether a public
source repository actually rebuilds to the same Wasm that is deployed on-chain.
Without source verification, developers can claim that a contract comes from a
specific GitHub repository, but downstream users still have to trust that claim
manually.

## Proposed Solution

Stellar Open Source Verification MVP is a source verification service for
Soroban contracts. Given a Contract ID and source information, the service
resolves the on-chain Wasm hash through Stellar RPC, fetches the source code,
rebuilds it in a digest-pinned Docker build image, computes the rebuilt Wasm
hash, and compares it with the on-chain hash.

The MVP supports Contract-ID-only verification when the deployed Wasm includes
SEP-58 metadata, plus manual fallback flows for public Git repositories, hosted
tarballs, uploaded tarballs, and IPFS sources. It exposes public APIs that
explorers, wallets, labs, and other tools can query by Contract ID or Wasm hash.

## Target Users / Audience

- Soroban smart contract developers who want to prove that their deployed
  contract matches their public source code.
- Stellar explorers and wallets that need a verification status for deployed
  contracts.
- Auditors and ecosystem reviewers who need reproducible build evidence.
- Hackathon judges and ecosystem tools evaluating contract transparency.
- End users who want a clearer trust signal before interacting with a contract.

## Team Member Names & Roles

- Bui Quang Phuc: Project Owner and Developer
- Nguyen Cong Hieu: Developer

## Expected Stellar Integration

The project integrates with Stellar by using Soroban RPC to resolve a deployed
Contract ID into its on-chain Wasm hash and, when supported, the Wasm bytes used
to parse SEP-58 metadata. The verifier then rebuilds the declared source and
compares the rebuilt Wasm hash against the on-chain Wasm hash.

The MVP is designed around Stellar ecosystem standards:

- SEP-58 rebuild metadata as the primary source verification path.
- SEP-55/GitHub Attestation as a separate trust signal.
- Testnet-first demo flow, with configurable Mainnet RPC support.
- Public API responses that can be consumed by Stellar explorers, wallets, and
  developer tools.
