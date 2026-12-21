# DoraHacks Submission Kit — Stellar Hacks: Full Orbit

Copy and paste the fields below directly into your logged-in DoraHacks Build form at:
https://dorahacks.io/hackathon/stellar-hacks-full-orbit/detail

---

## Project Name
`SpendRail`

## Tagline (Short Description)
`Pull-based subscriptions & one-link allowances enforced inside Soroban __check_auth — give an app or agent a budget, never your keys.`

## GitHub Repo URL
`https://github.com/solwrrr/spendrail`

## Live Demo URL (Optional)
*(Optional: paste deployed Vercel / Cloudflare Pages / Cloud Run URL if you host `web/dist`)*

## Detailed Description (Markdown)

### The Problem
Giving a SaaS merchant, contractor, family member, or AI agent access to a Stellar wallet today is all-or-nothing. Users either sign every single recurring payment manually, or hand out broad allowances/keys that can be drained if a counterparty or session is compromised.

### What SpendRail Does
**SpendRail** is a Soroban custom account (`CustomAccountInterface` / `__check_auth`) that turns one Stellar vault into unlimited **programmable spend rails**—each backed by a scoped Ed25519 session key enforced directly at the Stellar consensus layer:

- **Pull-Based Recurring Subscriptions (`RailKind::Subscription`):** Merchants pull up to `max_per_tx` at most once per `period_ledgers`. Trying to double-charge 1 ledger early reverts with `CooldownNotElapsed (#13)`, and bundling two transfers in a single transaction reverts with `MultipleSubCallsNotAllowed (#14)`.
- **One-Link Allowances (`RailKind::Allowance`):** Owners mint a rolling-window budget (`period_cap` resetting every `period_ledgers`) restricted to an explicit recipient allowlist and share a claim link.
- **1-Click Kill Switch & Global Pause:** `revoke_rail(id)` permanently kills a single rail; `set_paused(true)` freezes every rail immediately while keeping Owner control intact.
- **Strict Deny-by-Default `__check_auth`:** Rail session keys can *only* authorize `transfer(vault, allowlisted_recipient, amount)` on the pinned token contract. Calling `approve`, another token, contract creation, or vault admin methods is rejected by Soroban before funds move.

### Live Stellar Testnet Verification
- **Vault Contract ID:** `CA2KNRS4KFCTNA3LUGHOFHVFV4ZZ3LEWCZIVS4MCXYB5KDKSW7XEW425`
- **Explorer:** https://stellar.expert/explorer/testnet/contract/CA2KNRS4KFCTNA3LUGHOFHVFV4ZZ3LEWCZIVS4MCXYB5KDKSW7XEW425
- **WASM Hash:** `51983744ea2c4b2ffc0533bf3f0056325a881bf074859a4da74c0261394d06dd` (27 KB, `soroban-sdk 30.1.0`)
- **Live Subscription Pull (3 XLM via Rail #1):** `607dbfb9843db399810fd7598542e40d218b7d6865ad9ed099ae6fa87b155af4`
- **Live Allowance Spend (8 XLM via Rail #2):** `0c346743f8df992095add919c25b26ba04acb9902dde5153ca687da20c8fe4c6`
- **Live 1-Click Kill Switch (`revoke_rail` #3):** `e8011e332849b508ab25e30a047bf0903cd35200485b633dd17d6bf340e0cefc`

### Adversarial Testing & Honest Scope
- **5/5 Rust adversarial test suites pass** (`pnpm test:contract`) using real Ed25519 signatures via `ed25519-dalek` and asserting exact `SpendRailError` variants.
- **5/5 live Testnet RPC adversarial simulations** (*Double-Charge Before Cooldown*, *Exceed Per-Tx Cap*, *Exceed Rolling Period Cap*, *Pay Unlisted Attacker*, *Spend After Kill Switch*) were executed against the deployed contract and rejected by Soroban's host auth boundary (`HostError: Error(Auth, InvalidAction)`).
- Full honesty & scope notes are documented in `LIMITATIONS.md` (unaudited testnet contract; Rail Studio form in the web UI uses local browser state for zero-wallet judge exploration while the proof ledger and RPC verifier hit live Stellar Testnet).

### How Judges Can Clone & Run (Zero Secrets Needed)
Full commands are in `README.md` and `AGENTS.md`:
```bash
pnpm test:contract        # Run Rust adversarial __check_auth suite
pnpm install && pnpm verify:testnet   # Recompute live Testnet vault state
npm --prefix web install && pnpm demo # Launch interactive web UI at http://localhost:5173
```
