# SpendRail

**Programmable spend rails for Stellar — pull-based recurring subscriptions and one-link allowances enforced at the Soroban `__check_auth` consensus layer.**

Built for **Stellar Hacks: Full Orbit (Dec 2026)**.

**Live Demo:** https://solwrrr.github.io/spendrail/

> **Give an app, contractor, or AI agent a budget — never your keys.**
> Even if a merchant, session link, or agent runtime is completely compromised, Stellar rejects every overspend, double-charge, unauthorized token, or unlisted recipient inside `__check_auth` before funds ever move.

---

## Live Stellar Testnet Deployment

Every contract ID and transaction hash below is live on **Stellar Testnet** and can be independently recomputed with `pnpm verify:testnet` or in-browser via the **Recompute from Testnet RPC** button.

| Artifact | Value |
|---|---|
| **Network** | Stellar Testnet (`Test SDF Network ; September 2015`) |
| **SpendRailVault Contract ID** | [`CA2KNRS4KFCTNA3LUGHOFHVFV4ZZ3LEWCZIVS4MCXYB5KDKSW7XEW425`](https://stellar.expert/explorer/testnet/contract/CA2KNRS4KFCTNA3LUGHOFHVFV4ZZ3LEWCZIVS4MCXYB5KDKSW7XEW425) |
| **WASM Hash** | `51983744ea2c4b2ffc0533bf3f0056325a881bf074859a4da74c0261394d06dd` (27 KB) |
| **Deploy Vault Tx** | [`5a0ea88787bb...8d426aaa`](https://stellar.expert/explorer/testnet/tx/5a0ea88787bbf25cb155b24667b3314d193063ae2b0ba3afb5a696188d426aaa) |
| **Fund Vault (100 XLM) Tx** | [`dd661848fcc8...9c0734b98`](https://stellar.expert/explorer/testnet/tx/dd661848fcc8c59a432ced2ccae9bae0e8a76f02f1e6411f1b3a7af9c0734b98) |
| **Live Subscription Pull (3 XLM)** | [`607dbfb9843d...87b155af4`](https://stellar.expert/explorer/testnet/tx/607dbfb9843db399810fd7598542e40d218b7d6865ad9ed099ae6fa87b155af4) |
| **Live Allowance Spend (8 XLM)** | [`0c346743f8df...20c8fe4c6`](https://stellar.expert/explorer/testnet/tx/0c346743f8df992095add919c25b26ba04acb9902dde5153ca687da20c8fe4c6) |
| **1-Click Kill Switch (`revoke_rail`)** | [`e8011e332849...340e0cefc`](https://stellar.expert/explorer/testnet/tx/e8011e332849b508ab25e30a047bf0903cd35200485b633dd17d6bf340e0cefc) |

Full manifest (all 10 confirmed transactions + 5 live Testnet RPC adversarial proofs): [`deployments/testnet.json`](./deployments/testnet.json).

---

## Why SpendRail?

1. **Pull-Based Subscriptions Without Unlimited Approvals:** A merchant receives a scoped Ed25519 session rail with an exact per-pull ceiling (`max_per_tx`) and a strict ledger cooldown (`period_ledgers`). Double-charging 1 ledger early reverts with `CooldownNotElapsed (#13)`, and bundling two transfers in one tx reverts with `MultipleSubCallsNotAllowed (#14)`.
2. **One-Link Allowances:** A parent, team lead, or DAO mints a rolling-window allowance rail (`period_cap` resetting every `period_ledgers`) and shares a scoped session link. The recipient spends only at allowlisted destinations and can be cut off instantly with `revoke_rail` or global `set_paused(true)`.
3. **Strict Deny-by-Default `__check_auth`:** Rail session keys can *only* authorize `transfer(vault, allowlisted_recipient, amount)` on the pinned token contract. Calling `approve`, `burn`, another token, contract deployment, or vault admin methods (`create_rail`, `revoke_rail`, `set_paused`) is rejected at the Soroban host boundary.

---

## Architecture

```
Owner Key (Ed25519)                     Scoped Rail Session Key (Ed25519)
  │  create_rail / revoke_rail /          │  transfer(vault, merchant, amount)
  │  set_paused / withdraw                │
  ▼                                       ▼
┌─────────────────────────────────────────────────────────────────────────┐
│             SpendRailVault (Soroban CustomAccountInterface)             │
│  __check_auth(signature_payload, AuthSignature, auth_contexts):         │
│    1. Global Kill Switch (is_paused == false)                           │
│    2. Rail Lifecycle (exists, !revoked, ledger <= expiry_ledger)        │
│    3. Cryptographic Ed25519 Verification (rail.session_pubkey)          │
│    4. Context Inspection (transfer only, pinned token, allowlist, cap)  │
│    5. Cadence Lock (Subscription) OR Rolling Window (Allowance)         │
└─────────────────────────────────────────────────────────────────────────┘
```

---

## How to Run

See [`AGENTS.md`](./AGENTS.md) for concise judge / automated-review commands.

### 1. Run the Adversarial Rust Contract Tests
```bash
pnpm test:contract
```
Exercises real Ed25519 signing (`ed25519-dalek`) through Soroban's host `__check_auth` and asserts exact typed error codes (`#3`–`#15`) for every attack vector.

### 2. Recompute & Verify Live Testnet State
```bash
pnpm install
pnpm verify:testnet
```
Queries `https://soroban-testnet.stellar.org` directly to verify the deployed owner pubkey, all 3 rails, real spend totals (`3 XLM` and `8 XLM`), revocation state, and recorded adversarial RPC rejections.

### 3. Launch the Interactive Web App (No Wallet Required)
```bash
npm --prefix web install
pnpm demo
```
Open `http://localhost:5173` to explore:
- **Rail Studio:** Configure Pull Subscriptions and One-Link Allowances, copy shareable links, and toggle Kill Switches.
- **Break the Vault Sandbox:** Inspect the 5-gate `__check_auth` trace and verbatim Stellar Testnet RPC rejection logs for 5 real attacks.
- **On-Chain Proof Ledger:** Click any of the 10 live Testnet transactions on Stellar Expert or run a live in-browser RPC check.

---

## Honest Limitations

Read [`LIMITATIONS.md`](./LIMITATIONS.md) before using any contract code. Key points:
- **Unaudited Testnet Contract:** Do not deploy to Mainnet with real funds without an independent audit.
- **Live On-Chain vs. UI Preview:** All 10 transactions and 5 adversarial RPC rejections in `deployments/testnet.json` are real Stellar Testnet executions; the Rail Studio form in the web UI updates local browser state so judges can test the UX without connecting a wallet.
- **Soroban Host Error Wrapping:** In `cargo test`, each attack asserts the exact inner `SpendRailError` enum variant (`#5`, `#9`, `#11`, `#12`, `#13`); on live Stellar Testnet RPC simulation, the Soroban host wraps custom `__check_auth` rejections as `HostError: Error(Auth, InvalidAction)`.
