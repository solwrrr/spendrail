# Limitations & Honest Scope

SpendRail was built for **Stellar Hacks: Full Orbit (Dec 2026)**. In the spirit of the hackathon rules (*"If something is unfinished or mocked, say so"*), here is an exact accounting of what is live on-chain versus what is simulated or out of scope.

## 1. Security & Audit Status
- **Unaudited Testnet Contract:** `contracts/spendrail-vault` has **not** been independently audited. Because `__check_auth` gates fund movement on a custom account, a subtle policy bug could risk funds. **Do not deploy to Stellar Mainnet with real value.**
- **No Owner Key Rotation / Recovery:** `init(owner_pubkey)` binds a single Ed25519 owner public key. Multi-sig owner recovery or passkey (`secp256r1`) owner rotation is a clear v2 step, not implemented here.

## 2. What Is Live On-Chain vs. Interactive Preview
- **Live on Stellar Testnet:**
  - `SpendRailVault` WASM upload, contract deployment, owner initialization, 100 XLM Native SAC funding, creation of 3 rails (Subscription, Allowance, Kill-Switch), real session-key spends (3 XLM subscription pull + 8 XLM allowance spend), and real on-chain `revoke_rail` kill switch.
  - All 5 adversarial attack rejections (`#13 CooldownNotElapsed`, `#11 ExceedsPerTxCap`, `#12 ExceedsPeriodCap`, `#9 RecipientNotAllowed`, `#5 RailRevoked`) were executed via live Stellar Testnet RPC `simulateTransaction` against the deployed contract and recorded verbatim in `deployments/testnet.json`.
  - The **"Recompute from Testnet RPC"** button in the web app queries `https://soroban-testnet.stellar.org` directly from the browser.
- **Interactive Preview (Local State) in the Web UI:**
  - The **Rail Studio** form lets judges mint new rails, copy shareable allowance links, and click the Kill Switch **without connecting a wallet or funding testnet XLM**. Those UI-created rails update browser state to demonstrate the UX without requiring Freighter/Varial setup; the on-chain proof table and adversarial RPC panel reflect the real deployed Testnet state.

## 3. Operational Considerations
- **Resource Fees for `__check_auth`:** Custom account validation consumes more Soroban CPU/footprint resources than a plain Ed25519 account transfer. Any fee-sponsoring facilitator (such as x402/MPP relays) must configure a resource-fee ceiling above basic transfer defaults.
- **Testnet Transaction Retention:** Stellar Testnet RPC retains full transaction receipts for a rolling window (~24 hours to 7 days depending on RPC provider). Contract state (`get_owner`, `list_rail_ids`, `get_rail`) persists longer and can be recomputed at any time via `pnpm verify:testnet`, or you can deploy a fresh instance with `pnpm deploy:testnet`.
