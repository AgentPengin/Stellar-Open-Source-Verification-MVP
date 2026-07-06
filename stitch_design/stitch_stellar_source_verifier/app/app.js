const FINAL_STATUSES = new Set([
  "verified",
  "mismatch",
  "failed",
  "unsupported_source",
  "private_source_pending_auditor",
]);

const SAMPLE = {
  contractId: "CDHOEMY3JVFYWMJIWKSQMJNRNIJMBCG3BH6O7ZI2TWBDYZC7MNOHNY4D",
  repo: "https://github.com/ikemHood/StarShop-Contracts",
  mismatchPath: "StarShopContracts/implement-payment-contract",
};

const elements = {
  views: document.querySelectorAll(".view"),
  form: document.querySelector("#verification-form"),
  formError: document.querySelector("#form-error"),
  submitButton: document.querySelector("#submit-button"),
  mode: document.querySelector("#verification-mode"),
  network: document.querySelector("#network"),
  contractId: document.querySelector("#contract-id"),
  sourceRepo: document.querySelector("#source-repo"),
  sourceRev: document.querySelector("#source-rev"),
  sourceUri: document.querySelector("#source-uri"),
  sourceSha: document.querySelector("#source-sha256"),
  sourceFile: document.querySelector("#source-file"),
  sourcePath: document.querySelector("#source-path"),
  wasmOutput: document.querySelector("#wasm-output"),
  buildImage: document.querySelector("#build-image"),
  buildCommand: document.querySelector("#build-command"),
  apiBase: document.querySelector("#api-base"),
  apiKey: document.querySelector("#api-key"),
  advanced: document.querySelector("#advanced-options"),
  metadataExplainer: document.querySelector("#metadata-explainer"),
  progressId: document.querySelector("#progress-id"),
  elapsedTime: document.querySelector("#elapsed-time"),
  progressStatus: document.querySelector("#progress-status"),
  progressMessage: document.querySelector("#progress-message"),
  progressSteps: [...document.querySelectorAll("#progress-steps li")],
  resultCard: document.querySelector("#result-card"),
  resultIcon: document.querySelector("#result-icon"),
  resultBadge: document.querySelector("#result-badge"),
  resultTitle: document.querySelector("#result-title"),
  resultDescription: document.querySelector("#result-description"),
  resultError: document.querySelector("#result-error"),
  resultContract: document.querySelector("#result-contract"),
  resultMode: document.querySelector("#result-mode"),
  resultCommit: document.querySelector("#result-commit"),
  onchainHash: document.querySelector("#onchain-hash"),
  rebuiltHash: document.querySelector("#rebuilt-hash"),
  resultSource: document.querySelector("#result-source"),
  resultImage: document.querySelector("#result-image"),
  resultVerifiers: document.querySelector("#result-verifiers"),
  resultTrust: document.querySelector("#result-trust"),
  resultTime: document.querySelector("#result-time"),
  resultLog: document.querySelector("#result-log"),
  stellarLink: document.querySelector("#stellar-expert-link"),
  sourceLink: document.querySelector("#source-link"),
  apiDialog: document.querySelector("#api-dialog"),
};

const state = {
  verificationId: null,
  apiBase: "",
  contractId: "",
  network: "testnet",
  sourceUri: "",
  sourceRev: "",
  startedAt: 0,
  pollTimer: null,
  elapsedTimer: null,
};

function showView(name) {
  elements.views.forEach((view) => {
    view.classList.toggle("hidden", view.id !== `${name}-view`);
  });
  window.scrollTo({ top: 0, behavior: "smooth" });
}

function resetHome() {
  stopPolling();
  elements.submitButton.disabled = false;
  elements.submitButton.querySelector("span:first-child").textContent = "Verify contract";
  hideFormError();
  showView("home");
}

function normalizeApiBase(value) {
  return value.trim().replace(/\/+$/, "");
}

function showFormError(message) {
  elements.formError.textContent = message;
  elements.formError.classList.remove("hidden");
}

function hideFormError() {
  elements.formError.textContent = "";
  elements.formError.classList.add("hidden");
}

function currentMode() {
  return elements.mode.value;
}

function setModeVisibility() {
  const mode = currentMode();
  document.querySelectorAll("[data-mode-field]").forEach((node) => {
    const modes = node.dataset.modeField.split(" ");
    node.classList.toggle("hidden", !modes.includes(mode));
  });
  elements.metadataExplainer.classList.toggle("highlight", mode === "auto");
}

function validateContractId(contractId) {
  if (!/^C[A-Z2-7]{55}$/.test(contractId)) {
    throw new Error(
      "Contract ID khong hop le. Soroban Contract ID phai bat dau bang C va co 56 ky tu.",
    );
  }
}

function validateSha256(value, field) {
  if (!/^[a-fA-F0-9]{64}$/.test(value)) {
    throw new Error(`${field} phai la sha256 hex dung 64 ky tu.`);
  }
}

function validateUrl(value, field) {
  try {
    return new URL(value);
  } catch {
    throw new Error(`${field} phai la URL day du, vi du https://example.com/source.tar.gz.`);
  }
}

function baseMetadata() {
  const metadata = {};
  const optionalFields = {
    source_path: elements.sourcePath.value.trim(),
    wasm_output: elements.wasmOutput.value.trim(),
    bldimg: elements.buildImage.value.trim(),
    bldopt: elements.buildCommand.value.trim(),
  };
  Object.entries(optionalFields).forEach(([key, value]) => {
    if (value) metadata[key] = value;
  });
  return metadata;
}

function validateForm() {
  const mode = currentMode();
  const contractId = elements.contractId.value.trim();
  const network = elements.network.value;
  const apiBase = normalizeApiBase(elements.apiBase.value);
  const apiKey = elements.apiKey.value.trim();
  const metadata = baseMetadata();

  validateContractId(contractId);
  validateUrl(apiBase, "Backend API URL");

  if (mode === "github") {
    const repo = elements.sourceRepo.value.trim();
    const repoUrl = validateUrl(repo, "GitHub repository");
    if (repoUrl.protocol !== "https:" || repoUrl.hostname.toLowerCase() !== "github.com") {
      throw new Error("GitHub shortcut chi nhan public repo dang https://github.com/owner/repo.");
    }
  }

  if (mode === "git") {
    const repo = elements.sourceRepo.value.trim();
    validateUrl(repo, "Public Git repository");
    const rev = elements.sourceRev.value.trim();
    if (!/^[a-fA-F0-9]{40}$/.test(rev)) {
      throw new Error("Generic Git flow can full commit SHA 40 ky tu de build reproducible.");
    }
  }

  if (mode === "tarball") {
    validateUrl(elements.sourceUri.value.trim(), "Tarball URL");
    validateSha256(elements.sourceSha.value.trim(), "source_sha256");
  }

  if (mode === "ipfs") {
    const cid = elements.sourceUri.value.trim();
    if (!cid && !cid.startsWith("ipfs://")) {
      throw new Error("IPFS source can CID hoac URI dang ipfs://CID.");
    }
    validateSha256(elements.sourceSha.value.trim(), "source_sha256");
  }

  if (mode === "upload" && !elements.sourceFile.files?.[0]) {
    throw new Error("Hay chon file .tar.gz source de upload.");
  }

  return { mode, contractId, network, apiBase, apiKey, metadata };
}

async function uploadSourceArtifact(apiBase) {
  const file = elements.sourceFile.files?.[0];
  if (!file) throw new Error("Missing source tarball file.");

  const form = new FormData();
  form.append("file", file);
  const response = await fetch(`${apiBase}/v1/source-artifacts`, {
    method: "POST",
    headers: writeHeaders({ apiKey: elements.apiKey.value.trim() }, false),
    body: form,
  });
  const data = await readJson(response);
  if (!response.ok) {
    throw new Error(responseError(data, `Upload failed with HTTP ${response.status}.`));
  }
  return data;
}

function buildVerificationRequest(values, uploadedArtifact = null) {
  const { mode, contractId, network, metadata } = values;

  if (mode === "auto") {
    return {
      endpoint: "/v1/verifications/auto",
      body: {
        network,
        contract_id: contractId,
        sep58_metadata: metadata,
      },
    };
  }

  if (mode === "github") {
    return {
      endpoint: "/v1/verifications/github",
      body: {
        network,
        contract_id: contractId,
        source_repo: elements.sourceRepo.value.trim(),
        source_rev: elements.sourceRev.value.trim() || undefined,
        source_path: metadata.source_path,
        wasm_output: metadata.wasm_output,
        build_image: metadata.bldimg,
        build_command: metadata.bldopt,
      },
    };
  }

  if (mode === "git") {
    return {
      endpoint: "/v1/verifications",
      body: {
        network,
        contract_id: contractId,
        source_mode: "public_git",
        sep58_metadata: {
          ...metadata,
          source_repo: elements.sourceRepo.value.trim(),
          source_rev: elements.sourceRev.value.trim().toLowerCase(),
        },
      },
    };
  }

  if (mode === "tarball") {
    return {
      endpoint: "/v1/verifications",
      body: {
        network,
        contract_id: contractId,
        source_mode: "hosted_tarball",
        sep58_metadata: {
          ...metadata,
          source_uri: elements.sourceUri.value.trim(),
          source_sha256: elements.sourceSha.value.trim().toLowerCase(),
        },
      },
    };
  }

  if (mode === "ipfs") {
    const raw = elements.sourceUri.value.trim();
    const sourceUri = raw.startsWith("ipfs://") ? raw : `ipfs://${raw}`;
    return {
      endpoint: "/v1/verifications",
      body: {
        network,
        contract_id: contractId,
        source_mode: "ipfs",
        sep58_metadata: {
          ...metadata,
          source_uri: sourceUri,
          source_sha256: elements.sourceSha.value.trim().toLowerCase(),
        },
      },
    };
  }

  return {
    endpoint: "/v1/verifications",
    body: {
      network,
      contract_id: contractId,
      source_mode: "hosted_tarball",
      sep58_metadata: {
        ...metadata,
        source_uri: uploadedArtifact.source_uri,
        source_sha256: uploadedArtifact.source_sha256,
      },
    },
  };
}

async function readJson(response) {
  const text = await response.text();
  if (!text) return {};
  try {
    return JSON.parse(text);
  } catch {
    return { message: text };
  }
}

function responseError(data, fallback) {
  return data.error_summary || data.message || data.error || data.detail || fallback;
}

async function submitVerification(event) {
  event.preventDefault();
  hideFormError();

  let values;
  try {
    values = validateForm();
  } catch (error) {
    showFormError(error.message);
    return;
  }

  elements.submitButton.disabled = true;
  elements.submitButton.querySelector("span:first-child").textContent =
    values.mode === "upload" ? "Uploading..." : "Submitting...";
  localStorage.setItem("stellar-rfs-api-base", values.apiBase);

  try {
    const uploadedArtifact =
      values.mode === "upload" ? await uploadSourceArtifact(values.apiBase) : null;
    const request = buildVerificationRequest(values, uploadedArtifact);
    elements.submitButton.querySelector("span:first-child").textContent = "Submitting...";

    const response = await fetch(`${values.apiBase}${request.endpoint}`, {
      method: "POST",
      headers: writeHeaders(values, true),
      body: JSON.stringify(cleanUndefined(request.body)),
    });
    const data = await readJson(response);

    if (!response.ok) {
      throw new Error(responseError(data, `Backend returned HTTP ${response.status}.`));
    }

    const verificationId = data.verification_id || data.id;
    if (!verificationId) {
      throw new Error("Backend accepted the request but did not return a verification ID.");
    }

    state.verificationId = verificationId;
    state.apiBase = values.apiBase;
    state.contractId = values.contractId;
    state.network = values.network;
    state.sourceUri =
      data.source_repo ||
      data.sep58_metadata?.source_repo ||
      data.sep58_metadata?.source_uri ||
      uploadedArtifact?.source_uri ||
      elements.sourceRepo.value.trim() ||
      elements.sourceUri.value.trim();
    state.sourceRev =
      data.resolved_source_rev || data.sep58_metadata?.source_rev || elements.sourceRev.value.trim();
    state.startedAt = Date.now();

    startProgress(data);
  } catch (error) {
    const connectionHint =
      error instanceof TypeError
        ? "\n\nKhong ket noi duoc backend. Kiem tra service dang chay tai Backend API URL."
        : "";
    const autoHint =
      values.mode === "auto" && /metadata missing|submit source manually/i.test(error.message)
        ? "\n\nGiai thich don gian: contract nay chua nho san 'to huong dan build' SEP-58 trong Wasm. Hay chon fallback GitHub, Public Git, Tarball, Upload tarball hoac IPFS."
        : "";
    showFormError(`${error.message}${autoHint}${connectionHint}`);
    elements.submitButton.disabled = false;
    elements.submitButton.querySelector("span:first-child").textContent = "Verify contract";
  }
}

function cleanUndefined(value) {
  return JSON.parse(JSON.stringify(value));
}

function writeHeaders(values, includeJsonContentType) {
  const headers = {};
  if (includeJsonContentType) headers["Content-Type"] = "application/json";
  if (values.apiKey) headers["x-api-key"] = values.apiKey;
  return headers;
}

function startProgress(initialData) {
  elements.progressId.textContent = state.verificationId;
  elements.progressStatus.textContent = (initialData.status || "queued").toUpperCase();
  updateSteps(initialData);
  updateElapsed();
  showView("progress");

  stopPolling();
  state.elapsedTimer = window.setInterval(updateElapsed, 1000);
  state.pollTimer = window.setInterval(pollVerification, 3500);
  window.setTimeout(pollVerification, 600);
}

function updateElapsed() {
  if (!state.startedAt) return;
  const total = Math.max(0, Math.floor((Date.now() - state.startedAt) / 1000));
  const minutes = String(Math.floor(total / 60)).padStart(2, "0");
  const seconds = String(total % 60).padStart(2, "0");
  elements.elapsedTime.textContent = `${minutes}:${seconds}`;
}

function markSteps(activeIndex, completedThrough) {
  elements.progressSteps.forEach((step, index) => {
    step.classList.toggle("complete", index <= completedThrough);
    step.classList.toggle("active", index === activeIndex);
  });
}

function updateSteps(data) {
  const status = String(data.status || "queued").toLowerCase();
  elements.progressStatus.textContent = status.toUpperCase();

  if (status === "queued") {
    elements.progressMessage.textContent = "Request accepted. Waiting for an available worker.";
    markSteps(0, -1);
    return;
  }

  if (status === "private_source_pending_auditor") {
    elements.progressMessage.textContent =
      "Contract only exposes a source hash. An auditor must provide matching private source.";
    markSteps(-1, 1);
    return;
  }

  if (status === "running") {
    const elapsed = Math.floor((Date.now() - state.startedAt) / 1000);
    const activeIndex = data.wasm_hash ? (elapsed > 12 ? 4 : 3) : 1;
    elements.progressMessage.textContent =
      activeIndex >= 4
        ? "The worker is rebuilding the contract. First build can take several minutes."
        : "The worker is reading Stellar data and preparing the source.";
    markSteps(activeIndex, Math.max(0, activeIndex - 1));
    return;
  }

  if (FINAL_STATUSES.has(status)) {
    markSteps(-1, 5);
  }
}

async function pollVerification() {
  if (!state.verificationId) return;

  try {
    const response = await fetch(
      `${state.apiBase}/v1/verifications/${encodeURIComponent(state.verificationId)}`,
      { cache: "no-store" },
    );
    const data = await readJson(response);

    if (!response.ok) {
      throw new Error(responseError(data, `Polling failed with HTTP ${response.status}.`));
    }

    updateSteps(data);
    const status = String(data.status || "").toLowerCase();
    if (FINAL_STATUSES.has(status)) {
      stopPolling();
      renderResult(data);
    }
  } catch (error) {
    elements.progressMessage.textContent = `Tam thoi khong doc duoc trang thai: ${error.message}. UI se thu lai tu dong.`;
  }
}

function stopPolling() {
  if (state.pollTimer) window.clearInterval(state.pollTimer);
  if (state.elapsedTimer) window.clearInterval(state.elapsedTimer);
  state.pollTimer = null;
  state.elapsedTimer = null;
}

function buildRunFrom(data) {
  return data.build_metadata || data.latest_build_run || data.build_run || {};
}

function textOrDash(value) {
  return value === undefined || value === null || value === "" ? "-" : String(value);
}

function renderResult(data) {
  const status = String(data.status || "failed").toLowerCase();
  const run = buildRunFrom(data) || {};
  const metadata = data.sep58_metadata || {};
  const sourceArtifact = data.source_artifact || {};
  const sourceUri =
    sourceArtifact.uri || metadata.source_repo || metadata.source_uri || metadata.tarball_url || state.sourceUri;
  const sourceRev =
    data.resolved_source_rev ||
    data.source_rev ||
    metadata.resolved_source_rev ||
    metadata.source_rev ||
    state.sourceRev ||
    "-";
  const rebuiltHash = run.output_wasm_hash || data.rebuilt_wasm_hash || "-";
  const onchainHash = data.wasm_hash || data.onchain_wasm_hash || "-";
  const errorSummary = data.error_summary || run.error_summary || run.error || "";
  const log = run.log_summary || run.build_log || run.log || data.build_log || "No build log returned.";
  const buildImage = run.build_image || metadata.bldimg || "-";
  const sourceMode = data.source_mode || detectSourceMode(metadata);
  const verifierResults = Array.isArray(data.verifier_results)
    ? data.verifier_results
        .map((result) => `${result.verifier_id || "verifier"}: ${result.status}`)
        .join(" | ")
    : "";

  const content = {
    verified: {
      icon: "OK",
      badge: "VERIFIED",
      title: "Contract source verified",
      description: "The rebuilt Wasm hash is identical to the hash deployed on Stellar.",
    },
    mismatch: {
      icon: "!=",
      badge: "MISMATCH",
      title: "Source does not match",
      description: "The source built successfully, but its Wasm hash differs from the deployed contract.",
    },
    failed: {
      icon: "!",
      badge: "FAILED",
      title: "Verification failed",
      description: "The verifier could not finish the rebuild or comparison. Review the error and build log.",
    },
    unsupported_source: {
      icon: "!",
      badge: "UNSUPPORTED",
      title: "Source is not supported",
      description: "The submitted source or build image is not supported by current policy.",
    },
    private_source_pending_auditor: {
      icon: "?",
      badge: "PENDING",
      title: "Private source pending auditor",
      description: "The Wasm metadata only gives a source hash. A matching private source artifact is needed.",
    },
  }[status] || {
    icon: "!",
    badge: status.toUpperCase(),
    title: "Verification finished",
    description: "The backend returned an unexpected final status.",
  };

  elements.resultCard.className = `result-card ${
    status === "verified" ? "" : status === "mismatch" ? "mismatch" : "failed"
  }`;
  elements.resultIcon.textContent = content.icon;
  elements.resultBadge.textContent = content.badge;
  elements.resultTitle.textContent = content.title;
  elements.resultDescription.textContent = content.description;
  elements.resultContract.textContent = textOrDash(data.contract_id || state.contractId);
  elements.resultMode.textContent = textOrDash(sourceMode);
  elements.resultCommit.textContent = textOrDash(sourceRev);
  elements.onchainHash.textContent = textOrDash(onchainHash);
  elements.rebuiltHash.textContent = textOrDash(rebuiltHash);
  elements.resultSource.textContent = textOrDash(sourceUri);
  elements.resultImage.textContent = textOrDash(buildImage);
  elements.resultVerifiers.textContent = textOrDash(verifierResults);
  elements.resultTrust.textContent = textOrDash(data.image_trust_level);
  elements.resultTime.textContent = textOrDash(run.recorded_at || data.updated_at || data.created_at);
  elements.resultLog.textContent = textOrDash(log);

  if (errorSummary) {
    elements.resultError.textContent = errorSummary;
    elements.resultError.className = status === "mismatch" ? "alert alert-error" : "alert";
  } else {
    elements.resultError.className = "alert hidden";
    elements.resultError.textContent = "";
  }

  const contractId = data.contract_id || state.contractId;
  elements.stellarLink.href = `https://stellar.expert/explorer/${state.network}/contract/${encodeURIComponent(contractId)}`;
  elements.sourceLink.href = sourceUri && sourceUri.startsWith("http") ? sourceUri : "#";
  elements.sourceLink.classList.toggle("disabled", !sourceUri || !sourceUri.startsWith("http"));
  showView("result");
}

function detectSourceMode(metadata) {
  if (metadata.source_repo) return "public_git";
  const uri = metadata.source_uri || metadata.tarball_url || "";
  if (uri.startsWith("ipfs://")) return "ipfs";
  if (uri) return "hosted_tarball";
  if (metadata.source_sha256 || metadata.tarball_sha256) return "content_addressed_private";
  return "-";
}

function fillSample(kind) {
  elements.mode.value = "github";
  setModeVisibility();
  elements.contractId.value = SAMPLE.contractId;
  elements.sourceRepo.value = SAMPLE.repo;
  elements.sourceRev.value = "";
  elements.wasmOutput.value = "";
  elements.sourcePath.value =
    kind === "mismatch"
      ? SAMPLE.mismatchPath
      : kind === "failed"
        ? "missing-contract-folder"
        : "";
  elements.advanced.open = kind === "mismatch" || kind === "failed";
  hideFormError();
  elements.contractId.focus();
}

async function copyElement(id, button) {
  const value = document.getElementById(id)?.textContent;
  if (!value || value === "-") return;
  await navigator.clipboard.writeText(value);
  const original = button.textContent;
  button.textContent = "Copied";
  window.setTimeout(() => {
    button.textContent = original;
  }, 1200);
}

elements.form.addEventListener("submit", submitVerification);
elements.mode.addEventListener("change", setModeVisibility);

document.addEventListener("click", (event) => {
  const actionTarget = event.target.closest("[data-action]");
  if (actionTarget) {
    const action = actionTarget.dataset.action;
    if (action === "home") {
      event.preventDefault();
      resetHome();
    } else if (action === "cancel") {
      resetHome();
    } else if (action === "show-api") {
      elements.apiDialog.showModal();
    }
  }

  const sampleTarget = event.target.closest("[data-sample]");
  if (sampleTarget) fillSample(sampleTarget.dataset.sample);

  const copyTarget = event.target.closest("[data-copy]");
  if (copyTarget) copyElement(copyTarget.dataset.copy, copyTarget);
});

const savedApiBase = localStorage.getItem("stellar-rfs-api-base");
if (savedApiBase) elements.apiBase.value = savedApiBase;
setModeVisibility();
