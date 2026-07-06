//! Resolves a deployed Soroban contract's Wasm hash directly from the network
//! via the Soroban RPC `getLedgerEntries` method.
//!
//! Flow (see CONTEXT.md "Luồng Verification Thật Cần Đạt"):
//! 1. Decode the `C...` contract id strkey into 32 raw bytes.
//! 2. Build a `LedgerKey::ContractData` pointing at the contract instance entry.
//! 3. Ask Soroban RPC for that ledger entry.
//! 4. Parse the returned `LedgerEntryData` or full `LedgerEntry`, read the contract instance
//!    executable, and return the `Wasm(Hash)` as a lowercase hex string.
//!
//! That hex string is "wasm hash A" that we compare against the SHA-256 of the
//! rebuilt `.wasm` ("wasm hash B").

use anyhow::{anyhow, Context, Result};
use reqwest::Client;
use serde_json::json;
use stellar_xdr::{
    ContractDataDurability, ContractExecutable, ContractId, Hash, LedgerEntry, LedgerEntryData,
    LedgerKey, LedgerKeyContractCode, LedgerKeyContractData, Limits, ReadXdr, ScAddress, ScVal,
    WriteXdr,
};

use stellar_rfs_domain::Network;

use crate::config::Config;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedContractWasm {
    pub wasm_hash: String,
    pub wasm_bytes: Vec<u8>,
}

/// Builds the base64-encoded `LedgerKey` for a contract's instance entry.
fn build_instance_ledger_key(contract_id: &str) -> Result<String> {
    let raw: [u8; 32] = stellar_strkey::Contract::from_string(contract_id)
        .map_err(|error| anyhow!("invalid contract id strkey {contract_id}: {error}"))?
        .0;

    let key = LedgerKey::ContractData(LedgerKeyContractData {
        contract: ScAddress::Contract(ContractId(Hash(raw))),
        key: ScVal::LedgerKeyContractInstance,
        durability: ContractDataDurability::Persistent,
    });

    key.to_xdr_base64(Limits::none())
        .context("failed to encode contract data ledger key as base64 xdr")
}

fn build_contract_code_ledger_key(wasm_hash: &str) -> Result<String> {
    let hash = Hash(parse_sha256_hex(wasm_hash)?);
    let key = LedgerKey::ContractCode(LedgerKeyContractCode { hash });

    key.to_xdr_base64(Limits::none())
        .context("failed to encode contract code ledger key as base64 xdr")
}

fn parse_sha256_hex(value: &str) -> Result<[u8; 32]> {
    let value = value.trim();
    if value.len() != 64 || !value.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(anyhow!("expected 64-character sha256 hex, got {value:?}"));
    }

    let mut bytes = [0u8; 32];
    for (index, chunk) in value.as_bytes().chunks_exact(2).enumerate() {
        let hex = std::str::from_utf8(chunk).expect("hex digits are utf8");
        bytes[index] = u8::from_str_radix(hex, 16)?;
    }

    Ok(bytes)
}

/// Extracts the Wasm hash (lowercase hex) from a base64 `LedgerEntryData`.
fn wasm_hash_from_entry_xdr(entry_xdr_base64: &str) -> Result<String> {
    let data = ledger_entry_data_from_xdr(entry_xdr_base64)?;

    let LedgerEntryData::ContractData(entry) = data else {
        return Err(anyhow!("ledger entry is not contract data"));
    };

    let ScVal::ContractInstance(instance) = entry.val else {
        return Err(anyhow!("contract data value is not a contract instance"));
    };

    match instance.executable {
        ContractExecutable::Wasm(hash) => Ok(hash.to_string()),
        ContractExecutable::StellarAsset => Err(anyhow!(
            "contract is a Stellar Asset Contract and has no wasm hash to verify"
        )),
    }
}

fn wasm_bytes_from_entry_xdr(entry_xdr_base64: &str, expected_hash: &str) -> Result<Vec<u8>> {
    let data = ledger_entry_data_from_xdr(entry_xdr_base64)?;

    let LedgerEntryData::ContractCode(entry) = data else {
        return Err(anyhow!("ledger entry is not contract code"));
    };

    if entry.hash.to_string() != expected_hash {
        return Err(anyhow!(
            "contract code hash mismatch: expected {expected_hash}, got {}",
            entry.hash
        ));
    }

    Ok(entry.code.to_vec())
}

fn ledger_entry_data_from_xdr(entry_xdr_base64: &str) -> Result<LedgerEntryData> {
    match LedgerEntryData::from_xdr_base64(entry_xdr_base64, Limits::none()) {
        Ok(data) => Ok(data),
        Err(data_error) => {
            let entry = LedgerEntry::from_xdr_base64(entry_xdr_base64, Limits::none())
                .with_context(|| {
                    format!("failed to decode ledger entry as LedgerEntryData or LedgerEntry; LedgerEntryData error: {data_error}")
                })?;
            Ok(entry.data)
        }
    }
}

/// Returns the configured Soroban RPC URL for the given network, if any.
fn rpc_url_for_network(config: &Config, network: Network) -> Option<&str> {
    match network {
        Network::Testnet => Some(config.soroban_rpc_url_testnet.as_str()),
        Network::Mainnet => config.soroban_rpc_url_mainnet.as_deref(),
    }
}

/// Resolves `contract_id -> wasm_hash` (lowercase hex) by querying Soroban RPC.
///
/// Returns `Ok(None)` when there is no RPC URL configured for the network, so
/// the caller can fall back to the local database. Returns `Err` when the RPC
/// is configured but the lookup fails (network error, contract not found, etc).
pub async fn resolve_wasm_hash(
    config: &Config,
    client: &Client,
    network: Network,
    contract_id: &str,
) -> Result<Option<String>> {
    let Some(rpc_url) = rpc_url_for_network(config, network) else {
        return Ok(None);
    };

    let ledger_key = build_instance_ledger_key(contract_id)?;
    let entries = get_ledger_entries(client, rpc_url, vec![ledger_key]).await?;

    let Some(first) = entries.first() else {
        // No entry means the contract instance does not exist on this network.
        return Err(anyhow!(
            "contract {contract_id} not found on network (no ledger entry returned)"
        ));
    };

    let entry_xdr = entry_xdr(first)?;
    let wasm_hash = wasm_hash_from_entry_xdr(entry_xdr)?;
    Ok(Some(wasm_hash))
}

pub async fn resolve_contract_wasm(
    config: &Config,
    client: &Client,
    network: Network,
    contract_id: &str,
) -> Result<Option<ResolvedContractWasm>> {
    let Some(rpc_url) = rpc_url_for_network(config, network) else {
        return Ok(None);
    };

    let instance_key = build_instance_ledger_key(contract_id)?;
    let instance_entries = get_ledger_entries(client, rpc_url, vec![instance_key]).await?;
    let Some(instance) = instance_entries.first() else {
        return Err(anyhow!(
            "contract {contract_id} not found on network (no ledger entry returned)"
        ));
    };

    let wasm_hash = wasm_hash_from_entry_xdr(entry_xdr(instance)?)?;
    let code_key = build_contract_code_ledger_key(&wasm_hash)?;
    let code_entries = get_ledger_entries(client, rpc_url, vec![code_key]).await?;
    let Some(code) = code_entries.first() else {
        return Err(anyhow!(
            "contract code {wasm_hash} not found on network (no ledger entry returned)"
        ));
    };

    let wasm_bytes = wasm_bytes_from_entry_xdr(entry_xdr(code)?, &wasm_hash)?;
    Ok(Some(ResolvedContractWasm {
        wasm_hash,
        wasm_bytes,
    }))
}

async fn get_ledger_entries(
    client: &Client,
    rpc_url: &str,
    keys: Vec<String>,
) -> Result<Vec<serde_json::Value>> {
    let request_body = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "getLedgerEntries",
        "params": {
            "keys": keys,
        },
    });

    let response = client
        .post(rpc_url)
        .json(&request_body)
        .send()
        .await
        .with_context(|| format!("failed to call soroban rpc at {rpc_url}"))?
        .error_for_status()
        .context("soroban rpc returned an error status")?;

    let payload: serde_json::Value = response
        .json()
        .await
        .context("failed to parse soroban rpc response as json")?;

    if let Some(error) = payload.get("error") {
        return Err(anyhow!("soroban rpc error: {error}"));
    }

    let entries = payload
        .pointer("/result/entries")
        .and_then(|value| value.as_array());

    let Some(entries) = entries else {
        return Err(anyhow!("soroban rpc response missing result.entries"));
    };

    Ok(entries.clone())
}

fn entry_xdr(entry: &serde_json::Value) -> Result<&str> {
    entry
        .get("xdr")
        .and_then(|value| value.as_str())
        .ok_or_else(|| anyhow!("soroban rpc entry missing xdr field"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{routing::post, Json, Router};
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };
    use stellar_xdr::{
        BytesM, ContractCodeEntry, ContractCodeEntryExt, ContractDataEntry, ExtensionPoint,
        LedgerEntryExt, ScContractInstance,
    };
    use tokio::net::TcpListener;

    #[test]
    fn rejects_invalid_contract_id() {
        let error = build_instance_ledger_key("not-a-real-contract-id")
            .expect_err("invalid strkey should be rejected");
        assert!(error.to_string().contains("invalid contract id strkey"));
    }

    #[test]
    fn builds_ledger_key_for_valid_contract_id() {
        // A well-formed testnet contract id strkey (32 zero bytes encoded).
        let contract_id = stellar_strkey::Contract([0u8; 32]).to_string();
        let key = build_instance_ledger_key(&contract_id).expect("should build ledger key");
        assert!(!key.is_empty());
    }

    #[tokio::test]
    async fn resolves_mainnet_wasm_hash_from_configured_rpc() {
        let contract_id = stellar_strkey::Contract([0u8; 32]).to_string();
        let expected_hash = Hash([7u8; 32]);
        let entry = LedgerEntryData::ContractData(ContractDataEntry {
            ext: ExtensionPoint::V0,
            contract: ScAddress::Contract(ContractId(Hash([0u8; 32]))),
            key: ScVal::LedgerKeyContractInstance,
            durability: ContractDataDurability::Persistent,
            val: ScVal::ContractInstance(ScContractInstance {
                executable: ContractExecutable::Wasm(expected_hash.clone()),
                storage: None,
            }),
        });
        let entry_xdr = entry.to_xdr_base64(Limits::none()).expect("entry xdr");

        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind rpc");
        let addr = listener.local_addr().expect("rpc addr");
        let app = Router::new().route(
            "/",
            post(move || {
                let entry_xdr = entry_xdr.clone();
                async move {
                    Json(serde_json::json!({
                        "jsonrpc": "2.0",
                        "id": 1,
                        "result": {
                            "entries": [
                                { "xdr": entry_xdr }
                            ]
                        }
                    }))
                }
            }),
        );
        tokio::spawn(async move {
            axum::serve(listener, app).await.expect("serve rpc");
        });

        let config = Config {
            bind_addr: "127.0.0.1:0".parse().expect("bind addr"),
            database_url: None,
            redis_url: None,
            object_store_bucket: None,
            public_base_url: None,
            local_verifier_id: "test-verifier".to_owned(),
            require_trusted_build_image: false,
            require_digest_pinned_build_image: true,
            trusted_build_images: Vec::new(),
            default_build_image: "registry.example.com/stellar-cli@sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".to_owned(),
            default_build_command: "stellar contract build --locked".to_owned(),
            build_timeout_secs: 30,
            build_cpus: "1".to_owned(),
            build_memory: "512m".to_owned(),
            build_disable_network: true,
            soroban_rpc_url_testnet: "http://127.0.0.1:0".to_owned(),
            soroban_rpc_url_mainnet: Some(format!("http://{addr}")),
            private_source_dir: None,
            source_artifact_dir: ".local-test/source-artifacts".to_owned(),
            max_source_upload_bytes: 50 * 1024 * 1024,
            max_tarball_entries: 20_000,
            max_tarball_unpacked_bytes: 250 * 1024 * 1024,
            ipfs_gateway_url: "https://ipfs.io/ipfs/".to_owned(),
            allow_unsigned_verifier_results: true,
            write_api_key: None,
            write_rate_limit_per_minute: 120,
        };

        let resolved = resolve_wasm_hash(&config, &Client::new(), Network::Mainnet, &contract_id)
            .await
            .expect("resolve")
            .expect("hash");

        assert_eq!(resolved, expected_hash.to_string());
    }

    #[tokio::test]
    async fn resolves_contract_wasm_bytes_from_configured_rpc() {
        let contract_id = stellar_strkey::Contract([1u8; 32]).to_string();
        let expected_hash = Hash([8u8; 32]);
        let wasm_bytes = b"\0asm\x01\0\0\0".to_vec();
        let instance_entry = LedgerEntryData::ContractData(ContractDataEntry {
            ext: ExtensionPoint::V0,
            contract: ScAddress::Contract(ContractId(Hash([1u8; 32]))),
            key: ScVal::LedgerKeyContractInstance,
            durability: ContractDataDurability::Persistent,
            val: ScVal::ContractInstance(ScContractInstance {
                executable: ContractExecutable::Wasm(expected_hash.clone()),
                storage: None,
            }),
        });
        let code_entry = LedgerEntryData::ContractCode(ContractCodeEntry {
            ext: ContractCodeEntryExt::V0,
            hash: expected_hash.clone(),
            code: BytesM::try_from(wasm_bytes.clone()).expect("wasm bytes"),
        });
        let instance_xdr = instance_entry
            .to_xdr_base64(Limits::none())
            .expect("entry xdr");
        let code_xdr = code_entry.to_xdr_base64(Limits::none()).expect("code xdr");
        let call_count = Arc::new(AtomicUsize::new(0));

        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind rpc");
        let addr = listener.local_addr().expect("rpc addr");
        let app = Router::new().route(
            "/",
            post(move || {
                let instance_xdr = instance_xdr.clone();
                let code_xdr = code_xdr.clone();
                let call_count = call_count.clone();
                async move {
                    let xdr = if call_count.fetch_add(1, Ordering::SeqCst) == 0 {
                        instance_xdr
                    } else {
                        code_xdr
                    };
                    Json(serde_json::json!({
                        "jsonrpc": "2.0",
                        "id": 1,
                        "result": {
                            "entries": [
                                { "xdr": xdr }
                            ]
                        }
                    }))
                }
            }),
        );
        tokio::spawn(async move {
            axum::serve(listener, app).await.expect("serve rpc");
        });

        let config = Config {
            bind_addr: "127.0.0.1:0".parse().expect("bind addr"),
            database_url: None,
            redis_url: None,
            object_store_bucket: None,
            public_base_url: None,
            local_verifier_id: "test-verifier".to_owned(),
            require_trusted_build_image: false,
            require_digest_pinned_build_image: true,
            trusted_build_images: Vec::new(),
            default_build_image: "registry.example.com/stellar-cli@sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".to_owned(),
            default_build_command: "stellar contract build --locked".to_owned(),
            build_timeout_secs: 30,
            build_cpus: "1".to_owned(),
            build_memory: "512m".to_owned(),
            build_disable_network: true,
            soroban_rpc_url_testnet: format!("http://{addr}"),
            soroban_rpc_url_mainnet: None,
            private_source_dir: None,
            source_artifact_dir: ".local-test/source-artifacts".to_owned(),
            max_source_upload_bytes: 50 * 1024 * 1024,
            max_tarball_entries: 20_000,
            max_tarball_unpacked_bytes: 250 * 1024 * 1024,
            ipfs_gateway_url: "https://ipfs.io/ipfs/".to_owned(),
            allow_unsigned_verifier_results: true,
            write_api_key: None,
            write_rate_limit_per_minute: 120,
        };

        let resolved =
            resolve_contract_wasm(&config, &Client::new(), Network::Testnet, &contract_id)
                .await
                .expect("resolve")
                .expect("resolved wasm");

        assert_eq!(resolved.wasm_hash, expected_hash.to_string());
        assert_eq!(resolved.wasm_bytes, wasm_bytes);
    }

    #[tokio::test]
    #[ignore = "diagnostic test for live SDF testnet RPC"]
    async fn resolves_starshop_sample_from_live_testnet_rpc() {
        let config = Config {
            bind_addr: "127.0.0.1:0".parse().expect("bind addr"),
            database_url: None,
            redis_url: None,
            object_store_bucket: None,
            public_base_url: None,
            local_verifier_id: "test-verifier".to_owned(),
            require_trusted_build_image: false,
            require_digest_pinned_build_image: true,
            trusted_build_images: Vec::new(),
            default_build_image: "registry.example.com/stellar-cli@sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".to_owned(),
            default_build_command: "stellar contract build --locked".to_owned(),
            build_timeout_secs: 30,
            build_cpus: "1".to_owned(),
            build_memory: "512m".to_owned(),
            build_disable_network: true,
            soroban_rpc_url_testnet: "https://soroban-testnet.stellar.org".to_owned(),
            soroban_rpc_url_mainnet: None,
            private_source_dir: None,
            source_artifact_dir: ".local-test/source-artifacts".to_owned(),
            max_source_upload_bytes: 50 * 1024 * 1024,
            max_tarball_entries: 20_000,
            max_tarball_unpacked_bytes: 250 * 1024 * 1024,
            ipfs_gateway_url: "https://ipfs.io/ipfs/".to_owned(),
            allow_unsigned_verifier_results: true,
            write_api_key: None,
            write_rate_limit_per_minute: 120,
        };

        let resolved = resolve_contract_wasm(
            &config,
            &Client::new(),
            Network::Testnet,
            "CDHOEMY3JVFYWMJIWKSQMJNRNIJMBCG3BH6O7ZI2TWBDYZC7MNOHNY4D",
        )
        .await
        .expect("live sample should resolve")
        .expect("rpc configured");

        assert_eq!(resolved.wasm_hash.len(), 64);
        assert!(resolved.wasm_bytes.starts_with(b"\0asm"));
    }

    #[test]
    fn decodes_full_ledger_entry_xdr_from_rpc() {
        let expected_hash = Hash([9u8; 32]);
        let entry_data = LedgerEntryData::ContractData(ContractDataEntry {
            ext: ExtensionPoint::V0,
            contract: ScAddress::Contract(ContractId(Hash([2u8; 32]))),
            key: ScVal::LedgerKeyContractInstance,
            durability: ContractDataDurability::Persistent,
            val: ScVal::ContractInstance(ScContractInstance {
                executable: ContractExecutable::Wasm(expected_hash.clone()),
                storage: None,
            }),
        });
        let full_entry = LedgerEntry {
            last_modified_ledger_seq: 123,
            data: entry_data,
            ext: LedgerEntryExt::V0,
        };
        let entry_xdr = full_entry
            .to_xdr_base64(Limits::none())
            .expect("full ledger entry xdr");

        let resolved = wasm_hash_from_entry_xdr(&entry_xdr).expect("decode full ledger entry");

        assert_eq!(resolved, expected_hash.to_string());
    }
}
