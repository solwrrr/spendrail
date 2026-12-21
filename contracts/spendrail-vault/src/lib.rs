#![no_std]

mod types;

use soroban_sdk::{
    auth::{Context, CustomAccountInterface},
    contract, contractimpl,
    crypto::Hash,
    symbol_short, Address, BytesN, Env, String, TryFromVal, Vec,
};

pub use types::{AuthSignature, DataKey, Rail, RailKind, SpendRailError};

#[contract]
pub struct SpendRailVault;

#[contractimpl]
impl SpendRailVault {
    /// Initialize the SpendRail smart account with an Ed25519 owner public key.
    pub fn init(env: Env, owner_pubkey: BytesN<32>) -> Result<(), SpendRailError> {
        if env.storage().instance().has(&DataKey::Owner) {
            return Err(SpendRailError::AlreadyInitialized);
        }
        env.storage().instance().set(&DataKey::Owner, &owner_pubkey);
        env.storage().instance().set(&DataKey::Paused, &false);
        env.storage().instance().set(&DataKey::NextRailId, &1u64);
        env.storage()
            .instance()
            .set(&DataKey::RailIds, &Vec::<u64>::new(&env));
        Ok(())
    }

    /// Create a scoped Subscription or Allowance rail. Only callable by the vault itself
    /// (authorized via Owner signature in `__check_auth`).
    #[allow(clippy::too_many_arguments)]
    pub fn create_rail(
        env: Env,
        label: String,
        kind: RailKind,
        session_pubkey: BytesN<32>,
        token: Address,
        allowed_recipients: Vec<Address>,
        max_per_tx: i128,
        period_cap: i128,
        period_ledgers: u32,
        expiry_ledger: u32,
    ) -> Result<u64, SpendRailError> {
        env.current_contract_address().require_auth();

        if allowed_recipients.is_empty()
            || max_per_tx <= 0
            || period_cap <= 0
            || max_per_tx > period_cap
            || period_ledgers == 0
            || expiry_ledger <= env.ledger().sequence()
        {
            return Err(SpendRailError::InvalidConfig);
        }

        let rail_id: u64 = env
            .storage()
            .instance()
            .get(&DataKey::NextRailId)
            .ok_or(SpendRailError::NotInitialized)?;

        let rail = Rail {
            id: rail_id,
            label,
            kind,
            session_pubkey,
            token,
            allowed_recipients,
            max_per_tx,
            period_cap,
            period_ledgers,
            window_start_ledger: env.ledger().sequence(),
            window_spent: 0,
            last_spend_ledger: 0,
            total_spent: 0,
            spend_count: 0,
            expiry_ledger,
            revoked: false,
        };

        env.storage()
            .persistent()
            .set(&DataKey::Rail(rail_id), &rail);
        env.storage()
            .instance()
            .set(&DataKey::NextRailId, &(rail_id + 1));

        let mut ids: Vec<u64> = env
            .storage()
            .instance()
            .get(&DataKey::RailIds)
            .unwrap_or_else(|| Vec::new(&env));
        ids.push_back(rail_id);
        env.storage().instance().set(&DataKey::RailIds, &ids);

        Ok(rail_id)
    }

    /// Permanently revoke a single rail (1-click kill switch for a subscription or allowance link).
    pub fn revoke_rail(env: Env, rail_id: u64) -> Result<(), SpendRailError> {
        env.current_contract_address().require_auth();

        let mut rail: Rail = env
            .storage()
            .persistent()
            .get(&DataKey::Rail(rail_id))
            .ok_or(SpendRailError::RailNotFound)?;

        rail.revoked = true;
        env.storage()
            .persistent()
            .set(&DataKey::Rail(rail_id), &rail);
        Ok(())
    }

    /// Global emergency pause: blocks all rail session keys while keeping Owner control intact.
    pub fn set_paused(env: Env, paused: bool) -> Result<(), SpendRailError> {
        env.current_contract_address().require_auth();
        if !env.storage().instance().has(&DataKey::Owner) {
            return Err(SpendRailError::NotInitialized);
        }
        env.storage().instance().set(&DataKey::Paused, &paused);
        Ok(())
    }

    /// Read-only getters for UI, indexers, and on-chain proof verification.
    pub fn get_owner(env: Env) -> Result<BytesN<32>, SpendRailError> {
        env.storage()
            .instance()
            .get(&DataKey::Owner)
            .ok_or(SpendRailError::NotInitialized)
    }

    pub fn is_paused(env: Env) -> bool {
        env.storage()
            .instance()
            .get(&DataKey::Paused)
            .unwrap_or(false)
    }

    pub fn get_rail(env: Env, rail_id: u64) -> Result<Rail, SpendRailError> {
        env.storage()
            .persistent()
            .get(&DataKey::Rail(rail_id))
            .ok_or(SpendRailError::RailNotFound)
    }

    pub fn list_rail_ids(env: Env) -> Vec<u64> {
        env.storage()
            .instance()
            .get(&DataKey::RailIds)
            .unwrap_or_else(|| Vec::new(&env))
    }
}

#[contractimpl]
impl CustomAccountInterface for SpendRailVault {
    type Signature = AuthSignature;
    type Error = SpendRailError;

    #[allow(non_snake_case)]
    fn __check_auth(
        env: Env,
        signature_payload: Hash<32>,
        signature: AuthSignature,
        auth_contexts: Vec<Context>,
    ) -> Result<(), SpendRailError> {
        let owner_pubkey: BytesN<32> = env
            .storage()
            .instance()
            .get(&DataKey::Owner)
            .ok_or(SpendRailError::NotInitialized)?;

        match signature {
            AuthSignature::Owner(sig) => {
                // Owner has unrestricted authority over this smart account, including
                // creating/revoking rails, pausing/unpausing, and withdrawing funds.
                env.crypto()
                    .ed25519_verify(&owner_pubkey, &signature_payload.into(), &sig);
                Ok(())
            }
            AuthSignature::Rail(rail_id, sig) => {
                // 1. Global kill-switch check
                if env
                    .storage()
                    .instance()
                    .get(&DataKey::Paused)
                    .unwrap_or(false)
                {
                    return Err(SpendRailError::VaultPaused);
                }

                // 2. Load rail and verify lifecycle state
                let mut rail: Rail = env
                    .storage()
                    .persistent()
                    .get(&DataKey::Rail(rail_id))
                    .ok_or(SpendRailError::RailNotFound)?;

                if rail.revoked {
                    return Err(SpendRailError::RailRevoked);
                }

                let current_ledger = env.ledger().sequence();
                if current_ledger > rail.expiry_ledger {
                    return Err(SpendRailError::RailExpired);
                }

                // 3. Verify cryptographic Ed25519 signature from the rail's scoped session key
                env.crypto()
                    .ed25519_verify(&rail.session_pubkey, &signature_payload.into(), &sig);

                // 4. Reject empty auth contexts; enforce single-transfer rule for Subscriptions
                if auth_contexts.is_empty() {
                    return Err(SpendRailError::UnauthorizedAction);
                }
                if rail.kind == RailKind::Subscription && auth_contexts.len() > 1 {
                    return Err(SpendRailError::MultipleSubCallsNotAllowed);
                }

                // 5. Strict deny-by-default inspection of EVERY authorization context
                let vault_addr = env.current_contract_address();
                let mut batch_amount: i128 = 0;

                for ctx in auth_contexts.iter() {
                    let contract_ctx = match ctx {
                        Context::Contract(c) => c,
                        _ => return Err(SpendRailError::UnauthorizedAction),
                    };

                    // Must target the exact pinned token contract (e.g. USDC SAC)
                    if contract_ctx.contract != rail.token {
                        return Err(SpendRailError::UnauthorizedToken);
                    }

                    // Only `transfer(from, to, amount)` is permitted — never `approve`, `burn`,
                    // or vault admin methods (`create_rail`, `revoke_rail`, `set_paused`).
                    if contract_ctx.fn_name != symbol_short!("transfer") {
                        return Err(SpendRailError::UnauthorizedAction);
                    }

                    if contract_ctx.args.len() != 3 {
                        return Err(SpendRailError::UnauthorizedAction);
                    }

                    let from = Address::try_from_val(&env, &contract_ctx.args.get_unchecked(0))
                        .map_err(|_| SpendRailError::UnauthorizedAction)?;
                    let to = Address::try_from_val(&env, &contract_ctx.args.get_unchecked(1))
                        .map_err(|_| SpendRailError::UnauthorizedAction)?;
                    let amount = i128::try_from_val(&env, &contract_ctx.args.get_unchecked(2))
                        .map_err(|_| SpendRailError::InvalidAmount)?;

                    if from != vault_addr {
                        return Err(SpendRailError::UnauthorizedAction);
                    }

                    if amount <= 0 {
                        return Err(SpendRailError::InvalidAmount);
                    }

                    if amount > rail.max_per_tx {
                        return Err(SpendRailError::ExceedsPerTxCap);
                    }

                    // Recipient must be explicitly allowlisted
                    let mut recipient_ok = false;
                    for allowed in rail.allowed_recipients.iter() {
                        if allowed == to {
                            recipient_ok = true;
                            break;
                        }
                    }
                    if !recipient_ok {
                        return Err(SpendRailError::RecipientNotAllowed);
                    }

                    batch_amount = batch_amount
                        .checked_add(amount)
                        .ok_or(SpendRailError::ExceedsPeriodCap)?;
                }

                // 6. Enforce cadence / rolling period budget
                match rail.kind {
                    RailKind::Subscription => {
                        if rail.last_spend_ledger > 0 {
                            let next_allowed =
                                rail.last_spend_ledger.saturating_add(rail.period_ledgers);
                            if current_ledger < next_allowed {
                                return Err(SpendRailError::CooldownNotElapsed);
                            }
                        }
                        if batch_amount > rail.period_cap {
                            return Err(SpendRailError::ExceedsPeriodCap);
                        }
                        rail.last_spend_ledger = current_ledger;
                    }
                    RailKind::Allowance => {
                        let window_end =
                            rail.window_start_ledger.saturating_add(rail.period_ledgers);
                        if current_ledger >= window_end {
                            rail.window_start_ledger = current_ledger;
                            rail.window_spent = 0;
                        }
                        let new_window_spent = rail
                            .window_spent
                            .checked_add(batch_amount)
                            .ok_or(SpendRailError::ExceedsPeriodCap)?;
                        if new_window_spent > rail.period_cap {
                            return Err(SpendRailError::ExceedsPeriodCap);
                        }
                        rail.window_spent = new_window_spent;
                        rail.last_spend_ledger = current_ledger;
                    }
                }

                rail.total_spent = rail
                    .total_spent
                    .checked_add(batch_amount)
                    .ok_or(SpendRailError::ExceedsPeriodCap)?;
                rail.spend_count = rail.spend_count.saturating_add(1);

                env.storage()
                    .persistent()
                    .set(&DataKey::Rail(rail_id), &rail);

                Ok(())
            }
        }
    }
}

#[cfg(test)]
mod test;
