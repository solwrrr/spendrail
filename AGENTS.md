# AGENTS.md — How to Build, Test, Verify, and Run SpendRail

This file gives judges and automated reviewers exact one-command instructions to verify SpendRail locally and against Stellar Testnet.

## Prerequisites
- **Node.js >= 22** and **pnpm** (or **npm**)
- **Rust toolchain** with `wasm32v1-none` target (`rustup target add wasm32v1-none`) for compiling the Soroban contract

No private keys or `.env` secrets are required to run tests, verify the live Testnet deployment, or launch the web app.

## 1. Run the Rust Adversarial Contract Test Suite
Runs all positive + negative `__check_auth` tests (real Ed25519 signing via `ed25519-dalek`, asserting exact `SpendRailError` variants):
```bash
pnpm test:contract
```

## 2. Recompute & Verify Live Stellar Testnet State
Reads `deployments/testnet.json` and queries `https://soroban-testnet.stellar.org` directly to verify the deployed `SpendRailVault` owner, rails, spend totals, and recorded adversarial proofs:
```bash
pnpm install
pnpm verify:testnet
```

## 3. Launch the Web Demo (One Command)
Starts the interactive Rail Studio, Break-the-Vault Adversarial Sandbox, and On-Chain Testnet Proof viewer at `http://localhost:5173`:
```bash
npm --prefix web install
pnpm demo
```

## 4. (Optional) Compile WASM & Deploy a Fresh Instance to Stellar Testnet
Funds fresh ephemeral accounts via Friendbot, uploads the 27 KB WASM, deploys `SpendRailVault`, executes real session-key spends + 1-click revoke, and re-runs all 5 live RPC adversarial proofs:
```bash
pnpm build:contract
pnpm deploy:testnet
```

## Key Files
- `contracts/spendrail-vault/src/lib.rs` — Soroban `CustomAccountInterface` (`__check_auth`) + rail CRUD & kill switches
- `contracts/spendrail-vault/src/types.rs` — `Rail`, `RailKind`, `AuthSignature`, and 16 typed `SpendRailError` codes
- `contracts/spendrail-vault/src/test.rs` — Adversarial Rust tests (every defense paired with exact error assertions)
- `deployments/testnet.json` — Live Stellar Testnet contract ID, 10 confirmed tx hashes, and 5 verbatim RPC attack rejections
- `scripts/deploy-testnet.mjs` & `scripts/verify-testnet.mjs` — Zero-CLI `@stellar/stellar-sdk` deployment & verification
- `web/src/App.tsx` — Editorial web app with live browser Testnet RPC recomputation
