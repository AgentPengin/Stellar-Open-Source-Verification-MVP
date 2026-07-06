use anyhow::{anyhow, Result};
use stellar_rfs_domain::Sep58Metadata;
use stellar_xdr::{Limits, ReadXdr, ScMetaEntry, VecM};
use wasmparser::{Parser, Payload};

const CONTRACT_META_SECTION: &str = "contractmetav0";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MetadataMerge {
    pub metadata: Sep58Metadata,
    pub source: MetadataSource,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MetadataSource {
    SubmissionOnly,
    WasmOnly,
    WasmWithSubmissionFill,
}

/// Parses SEP-58 compatible fields from `contractmetav0` Wasm custom sections.
///
/// The section payload is an XDR `SCMetaEntry`. Unknown keys are ignored so the
/// parser stays forward-compatible with future SEP fields.
pub fn parse_wasm_sep58_metadata(wasm: &[u8]) -> Result<Sep58Metadata> {
    let mut metadata = Sep58Metadata::default();

    for payload in Parser::new(0).parse_all(wasm) {
        let payload = payload?;
        let Payload::CustomSection(section) = payload else {
            continue;
        };
        if section.name() != CONTRACT_META_SECTION {
            continue;
        }

        for entry in parse_contract_meta_entries(section.data()) {
            let ScMetaEntry::ScMetaV0(entry) = entry;
            let key = entry.key.to_string();
            let value = entry.val.to_string();

            apply_meta_entry(&mut metadata, &key, value);
        }
    }

    Ok(metadata)
}

fn parse_contract_meta_entries(section_data: &[u8]) -> Vec<ScMetaEntry> {
    if let Ok(entry) = ScMetaEntry::from_xdr(section_data, Limits::none()) {
        return vec![entry];
    }

    VecM::<ScMetaEntry>::from_xdr(section_data, Limits::none())
        .map(Vec::from)
        .unwrap_or_default()
}

pub fn merge_wasm_and_submission_metadata(
    wasm: Sep58Metadata,
    submission: Sep58Metadata,
) -> Result<MetadataMerge> {
    let wasm_has_values = has_metadata_values(&wasm);
    let submission_has_values = has_metadata_values(&submission);

    let metadata = Sep58Metadata {
        bldimg: pick_field("bldimg", wasm.bldimg, submission.bldimg)?,
        bldopts: pick_vec("bldopt", wasm.bldopts, submission.bldopts)?,
        bldopt: pick_field("bldopt_command", wasm.bldopt, submission.bldopt)?,
        wasm_output: pick_field("wasm_output", wasm.wasm_output, submission.wasm_output)?,
        source_repo: pick_field("source_repo", wasm.source_repo, submission.source_repo)?,
        source_rev: pick_field("source_rev", wasm.source_rev, submission.source_rev)?,
        source_path: pick_field("source_path", wasm.source_path, submission.source_path)?,
        source_uri: pick_field("source_uri", wasm.source_uri, submission.source_uri)?,
        source_sha256: pick_field(
            "source_sha256",
            wasm.source_sha256,
            submission.source_sha256,
        )?,
        tarball_url: pick_field("tarball_url", wasm.tarball_url, submission.tarball_url)?,
        tarball_sha256: pick_field(
            "tarball_sha256",
            wasm.tarball_sha256,
            submission.tarball_sha256,
        )?,
    };

    let source = match (wasm_has_values, submission_has_values) {
        (true, true) => MetadataSource::WasmWithSubmissionFill,
        (true, false) => MetadataSource::WasmOnly,
        (false, true) | (false, false) => MetadataSource::SubmissionOnly,
    };

    Ok(MetadataMerge { metadata, source })
}

fn apply_meta_entry(metadata: &mut Sep58Metadata, key: &str, value: String) {
    match key {
        "bldimg" => set_if_empty(&mut metadata.bldimg, value),
        "bldopt" => metadata.bldopts.push(value),
        "wasm_output" => set_if_empty(&mut metadata.wasm_output, value),
        "source_repo" => set_if_empty(&mut metadata.source_repo, value),
        "source_rev" => set_if_empty(&mut metadata.source_rev, value),
        "source_path" => set_if_empty(&mut metadata.source_path, value),
        "source_uri" => set_if_empty(&mut metadata.source_uri, value),
        "source_sha256" => set_if_empty(&mut metadata.source_sha256, value),
        // Older MVP aliases. Keep them parseable for contracts produced by
        // pre-v0.5 tooling or local fixtures.
        "tarball_url" => set_if_empty(&mut metadata.tarball_url, value),
        "tarball_sha256" => set_if_empty(&mut metadata.tarball_sha256, value),
        _ => {}
    }
}

fn set_if_empty(target: &mut Option<String>, value: String) {
    if target.is_none() {
        *target = Some(value);
    }
}

fn pick_field(
    name: &str,
    wasm: Option<String>,
    submission: Option<String>,
) -> Result<Option<String>> {
    match (wasm, submission) {
        (Some(wasm), Some(submission)) if wasm != submission => Err(anyhow!(
            "SEP-58 metadata conflict for {name}: wasm={wasm:?}, submission={submission:?}"
        )),
        (Some(value), _) | (_, Some(value)) => Ok(Some(value)),
        (None, None) => Ok(None),
    }
}

fn pick_vec(name: &str, wasm: Vec<String>, submission: Vec<String>) -> Result<Vec<String>> {
    if !wasm.is_empty() && !submission.is_empty() && wasm != submission {
        return Err(anyhow!(
            "SEP-58 metadata conflict for {name}: wasm={wasm:?}, submission={submission:?}"
        ));
    }

    if !wasm.is_empty() {
        Ok(wasm)
    } else {
        Ok(submission)
    }
}

fn has_metadata_values(metadata: &Sep58Metadata) -> bool {
    metadata.bldimg.is_some()
        || !metadata.bldopts.is_empty()
        || metadata.bldopt.is_some()
        || metadata.wasm_output.is_some()
        || metadata.source_repo.is_some()
        || metadata.source_rev.is_some()
        || metadata.source_path.is_some()
        || metadata.source_uri.is_some()
        || metadata.source_sha256.is_some()
        || metadata.tarball_url.is_some()
        || metadata.tarball_sha256.is_some()
}

#[cfg(test)]
mod tests {
    use super::*;
    use stellar_xdr::{Limits, ScMetaV0, StringM, WriteXdr};

    #[test]
    fn parses_contractmetav0_sections() {
        let wasm = wasm_with_contract_meta(&[
            ("bldimg", "registry.example.com/stellar-cli@sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"),
            ("bldopt", "--locked"),
            ("bldopt", "--manifest-path=contracts/foo/Cargo.toml"),
            ("source_uri", "ipfs://bafy-source"),
            ("source_sha256", "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"),
        ]);

        let metadata = parse_wasm_sep58_metadata(&wasm).expect("parse metadata");

        assert_eq!(
            metadata.bldimg.as_deref(),
            Some("registry.example.com/stellar-cli@sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")
        );
        assert_eq!(
            metadata.bldopts,
            ["--locked", "--manifest-path=contracts/foo/Cargo.toml"]
        );
        assert_eq!(metadata.source_uri.as_deref(), Some("ipfs://bafy-source"));
        assert_eq!(
            metadata.source_sha256.as_deref(),
            Some("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb")
        );
    }

    #[test]
    fn parses_contractmetav0_section_with_entry_list() {
        let entries = vec![
            meta_entry("source_repo", "https://github.com/example/contract.git"),
            meta_entry("source_rev", "0123456789abcdef0123456789abcdef01234567"),
        ];
        let entry_list = VecM::<ScMetaEntry>::try_from(entries).expect("entry list");
        let xdr = entry_list.to_xdr(Limits::none()).expect("entry list xdr");
        let mut wasm = b"\0asm\x01\0\0\0".to_vec();
        append_custom_section(&mut wasm, CONTRACT_META_SECTION, &xdr);

        let metadata = parse_wasm_sep58_metadata(&wasm).expect("parse metadata");

        assert_eq!(
            metadata.source_repo.as_deref(),
            Some("https://github.com/example/contract.git")
        );
        assert_eq!(
            metadata.source_rev.as_deref(),
            Some("0123456789abcdef0123456789abcdef01234567")
        );
    }

    #[test]
    fn rejects_conflicting_submission_metadata() {
        let wasm = Sep58Metadata {
            source_sha256: Some("a".repeat(64)),
            ..Sep58Metadata::default()
        };
        let submission = Sep58Metadata {
            source_sha256: Some("b".repeat(64)),
            ..Sep58Metadata::default()
        };

        let error = merge_wasm_and_submission_metadata(wasm, submission)
            .expect_err("conflicting source hash must fail");

        assert!(error.to_string().contains("source_sha256"));
    }

    #[test]
    fn submission_fills_missing_wasm_metadata() {
        let wasm = Sep58Metadata {
            bldimg: Some("registry.example.com/stellar-cli@sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".to_owned()),
            ..Sep58Metadata::default()
        };
        let submission = Sep58Metadata {
            source_sha256: Some("b".repeat(64)),
            ..Sep58Metadata::default()
        };

        let merged = merge_wasm_and_submission_metadata(wasm, submission)
            .expect("missing fields should be filled");

        assert_eq!(merged.source, MetadataSource::WasmWithSubmissionFill);
        assert!(merged.metadata.bldimg.is_some());
        assert!(merged.metadata.source_sha256.is_some());
    }

    fn wasm_with_contract_meta(entries: &[(&str, &str)]) -> Vec<u8> {
        let mut wasm = b"\0asm\x01\0\0\0".to_vec();
        for (key, value) in entries {
            let entry = meta_entry(key, value);
            let xdr = entry.to_xdr(Limits::none()).expect("xdr");
            append_custom_section(&mut wasm, CONTRACT_META_SECTION, &xdr);
        }
        wasm
    }

    fn meta_entry(key: &str, value: &str) -> ScMetaEntry {
        ScMetaEntry::ScMetaV0(ScMetaV0 {
            key: StringM::try_from(key.to_owned()).expect("key"),
            val: StringM::try_from(value.to_owned()).expect("value"),
        })
    }

    fn append_custom_section(wasm: &mut Vec<u8>, name: &str, data: &[u8]) {
        let mut payload = Vec::new();
        encode_u32(name.len() as u32, &mut payload);
        payload.extend_from_slice(name.as_bytes());
        payload.extend_from_slice(data);

        wasm.push(0);
        encode_u32(payload.len() as u32, wasm);
        wasm.extend_from_slice(&payload);
    }

    fn encode_u32(mut value: u32, output: &mut Vec<u8>) {
        loop {
            let mut byte = (value & 0x7f) as u8;
            value >>= 7;
            if value != 0 {
                byte |= 0x80;
            }
            output.push(byte);
            if value == 0 {
                break;
            }
        }
    }
}
