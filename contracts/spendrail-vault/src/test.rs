#![cfg(test)]

extern crate std;

use crate::{AuthSignature, RailKind, SpendRailError, SpendRailVault, SpendRailVaultClient};
use ed25519_dalek::{Signer, SigningKey};
use soroban_sdk::{
    auth::{Context, ContractContext},
    symbol_short,
    testutils::{Address as _, Ledger},
    vec, Address, BytesN, Env, IntoVal, String, Val, Vec,
};

fn keypair_from_seed(seed: u8) -> (SigningKey, BytesN<32>) {
    let sk = SigningKey::from_bytes(&[seed; 32]);
    let pk_bytes = sk.verifying_key().to_bytes();
    (sk, BytesN::from_array(&Env::default(), &pk_bytes))
}

fn pubkey_in_env(env: &Env, sk: &SigningKey) -> BytesN<32> {
    BytesN::from_array(env, &sk.verifying_key().to_bytes())
}

fn sign_payload(env: &Env, sk: &SigningKey, payload: &[u8; 32]) -> BytesN<64> {
    let sig = sk.sign(payload);
    BytesN::from_array(env, &sig.to_bytes())
}

fn transfer_ctx(env: &Env, token: &Address, from: &Address, to: &Address, amount: i128) -> Context {
    let args: Vec<Val> = vec![
        env,
        from.into_val(env),
        to.into_val(env),
        amount.into_val(env),
    ];
    Context::Contract(ContractContext {
        contract: token.clone(),
        fn_name: symbol_short!("transfer"),
        args,
    })
}

fn setup() -> (
    Env,
    Address,
    SpendRailVaultClient<'static>,
    SigningKey,
    Address,
    Address,
    Address,
) {
    let env = Env::default();
    env.ledger().with_mut(|l| {
        l.sequence_number = 1000;
    });

    let (owner_sk, _) = keypair_from_seed(1);
    let owner_pk = pubkey_in_env(&env, &owner_sk);

    let vault_id = env.register(SpendRailVault, ());
    let client = SpendRailVaultClient::new(&env, &vault_id);
    client.init(&owner_pk);

    let usdc_token = Address::generate(&env);
    let merchant = Address::generate(&env);
    let attacker = Address::generate(&env);

    (
        env, vault_id, client, owner_sk, usdc_token, merchant, attacker,
    )
}

#[test]
fn subscription_rail_enforces_cadence_and_blocks_double_charge() {
    let (env, vault_id, client, _owner_sk, usdc, merchant, _attacker) = setup();
    let (sub_sk, _) = keypair_from_seed(2);
    let sub_pk = pubkey_in_env(&env, &sub_sk);

    env.mock_all_auths();
    let rail_id = client.create_rail(
        &String::from_str(&env, "Cloud Compute Monthly"),
        &RailKind::Subscription,
        &sub_pk,
        &usdc,
        &vec![&env, merchant.clone()],
        &10_000_000, // 10 USDC max per tx (7 decimals)
        &10_000_000, // 10 USDC period cap
        &100,        // 100 ledgers cooldown
        &5000,       // expiry ledger
    );

    let payload = [42u8; 32];
    let sig = AuthSignature::Rail(rail_id, sign_payload(&env, &sub_sk, &payload));
    let ctx = vec![&env, transfer_ctx(&env, &usdc, &vault_id, &merchant, 9_990_000)];

    // 1. First pull succeeds
    let res = env.try_invoke_contract_check_auth::<SpendRailError>(
        &vault_id,
        &BytesN::from_array(&env, &payload),
        sig.clone().into_val(&env),
        &ctx,
    );
    assert!(res.is_ok(), "first subscription pull should succeed");

    let rail = client.get_rail(&rail_id);
    assert_eq!(rail.spend_count, 1);
    assert_eq!(rail.total_spent, 9_990_000);
    assert_eq!(rail.last_spend_ledger, 1000);

    // 2. Adversarial: Merchant attempts double-charge 1 ledger before cooldown elapses (ledger 1099)
    env.ledger().with_mut(|l| l.sequence_number = 1099);
    let res_early = env.try_invoke_contract_check_auth::<SpendRailError>(
        &vault_id,
        &BytesN::from_array(&env, &payload),
        sig.clone().into_val(&env),
        &ctx,
    );
    assert_eq!(res_early, Err(Ok(SpendRailError::CooldownNotElapsed)));

    // 3. Once cooldown elapses (ledger 1100), next billing cycle pull succeeds
    env.ledger().with_mut(|l| l.sequence_number = 1100);
    let res_next = env.try_invoke_contract_check_auth::<SpendRailError>(
        &vault_id,
        &BytesN::from_array(&env, &payload),
        sig.into_val(&env),
        &ctx,
    );
    assert!(res_next.is_ok(), "pull after cooldown should succeed");
    assert_eq!(client.get_rail(&rail_id).spend_count, 2);
}

#[test]
fn subscription_blocks_bundled_multi_transfer_bypass() {
    let (env, vault_id, client, _owner_sk, usdc, merchant, _attacker) = setup();
    let (sub_sk, _) = keypair_from_seed(3);
    let sub_pk = pubkey_in_env(&env, &sub_sk);

    env.mock_all_auths();
    let rail_id = client.create_rail(
        &String::from_str(&env, "API Subscription"),
        &RailKind::Subscription,
        &sub_pk,
        &usdc,
        &vec![&env, merchant.clone()],
        &5_000_000,
        &10_000_000,
        &50,
        &5000,
    );

    let payload = [7u8; 32];
    let sig = AuthSignature::Rail(rail_id, sign_payload(&env, &sub_sk, &payload));
    // Bundling two 5 USDC transfers in one tx to bypass subscription cooldown
    let ctx = vec![
        &env,
        transfer_ctx(&env, &usdc, &vault_id, &merchant, 5_000_000),
        transfer_ctx(&env, &usdc, &vault_id, &merchant, 5_000_000),
    ];

    let res = env.try_invoke_contract_check_auth::<SpendRailError>(
        &vault_id,
        &BytesN::from_array(&env, &payload),
        sig.into_val(&env),
        &ctx,
    );
    assert_eq!(res, Err(Ok(SpendRailError::MultipleSubCallsNotAllowed)));
}

#[test]
fn allowance_rail_enforces_rolling_budget_and_resets_next_window() {
    let (env, vault_id, client, _owner_sk, usdc, merchant, _attacker) = setup();
    let (allow_sk, _) = keypair_from_seed(4);
    let allow_pk = pubkey_in_env(&env, &allow_sk);

    env.mock_all_auths();
    let rail_id = client.create_rail(
        &String::from_str(&env, "Design Contractor Weekly"),
        &RailKind::Allowance,
        &allow_pk,
        &usdc,
        &vec![&env, merchant.clone()],
        &15_000_000, // max 15 USDC per tx
        &25_000_000, // max 25 USDC per window
        &200,        // 200-ledger window
        &5000,
    );

    let payload = [9u8; 32];
    let sig = AuthSignature::Rail(rail_id, sign_payload(&env, &allow_sk, &payload));

    // Spend 15 USDC -> OK (window_spent = 15)
    let ctx1 = vec![&env, transfer_ctx(&env, &usdc, &vault_id, &merchant, 15_000_000)];
    assert!(env
        .try_invoke_contract_check_auth::<SpendRailError>(
            &vault_id,
            &BytesN::from_array(&env, &payload),
            sig.clone().into_val(&env),
            &ctx1,
        )
        .is_ok());

    // Adversarial: Spend 11 USDC -> exceeds 25 USDC period cap (15 + 11 = 26)
    let ctx2 = vec![&env, transfer_ctx(&env, &usdc, &vault_id, &merchant, 11_000_000)];
    let res_over = env.try_invoke_contract_check_auth::<SpendRailError>(
        &vault_id,
        &BytesN::from_array(&env, &payload),
        sig.clone().into_val(&env),
        &ctx2,
    );
    assert_eq!(res_over, Err(Ok(SpendRailError::ExceedsPeriodCap)));

    // Spend remaining 10 USDC -> OK (window_spent = 25)
    let ctx3 = vec![&env, transfer_ctx(&env, &usdc, &vault_id, &merchant, 10_000_000)];
    assert!(env
        .try_invoke_contract_check_auth::<SpendRailError>(
            &vault_id,
            &BytesN::from_array(&env, &payload),
            sig.clone().into_val(&env),
            &ctx3,
        )
        .is_ok());

    // Next window starts at ledger 1200 -> budget resets!
    env.ledger().with_mut(|l| l.sequence_number = 1200);
    let res_reset = env.try_invoke_contract_check_auth::<SpendRailError>(
        &vault_id,
        &BytesN::from_array(&env, &payload),
        sig.into_val(&env),
        &ctx1,
    );
    assert!(res_reset.is_ok(), "allowance should reset on new window");
    let rail = client.get_rail(&rail_id);
    assert_eq!(rail.window_spent, 15_000_000);
    assert_eq!(rail.total_spent, 40_000_000);
}

#[test]
fn adversarial_attacks_are_rejected_with_exact_error_codes() {
    let (env, vault_id, client, owner_sk, usdc, merchant, attacker) = setup();
    let (rail_sk, _) = keypair_from_seed(5);
    let rail_pk = pubkey_in_env(&env, &rail_sk);

    env.mock_all_auths();
    let rail_id = client.create_rail(
        &String::from_str(&env, "Agent API Allowance"),
        &RailKind::Allowance,
        &rail_pk,
        &usdc,
        &vec![&env, merchant.clone()],
        &5_000_000,
        &20_000_000,
        &100,
        &1500,
    );

    let payload = [11u8; 32];
    let sig = AuthSignature::Rail(rail_id, sign_payload(&env, &rail_sk, &payload));

    // Attack 1: Exceeds per-tx cap
    let over_tx = vec![&env, transfer_ctx(&env, &usdc, &vault_id, &merchant, 5_000_001)];
    assert_eq!(
        env.try_invoke_contract_check_auth::<SpendRailError>(
            &vault_id,
            &BytesN::from_array(&env, &payload),
            sig.clone().into_val(&env),
            &over_tx,
        ),
        Err(Ok(SpendRailError::ExceedsPerTxCap))
    );

    // Attack 2: Unlisted recipient (attacker wallet)
    let bad_recip = vec![&env, transfer_ctx(&env, &usdc, &vault_id, &attacker, 1_000_000)];
    assert_eq!(
        env.try_invoke_contract_check_auth::<SpendRailError>(
            &vault_id,
            &BytesN::from_array(&env, &payload),
            sig.clone().into_val(&env),
            &bad_recip,
        ),
        Err(Ok(SpendRailError::RecipientNotAllowed))
    );

    // Attack 3: Wrong token contract
    let other_token = Address::generate(&env);
    let bad_token = vec![
        &env,
        transfer_ctx(&env, &other_token, &vault_id, &merchant, 1_000_000),
    ];
    assert_eq!(
        env.try_invoke_contract_check_auth::<SpendRailError>(
            &vault_id,
            &BytesN::from_array(&env, &payload),
            sig.clone().into_val(&env),
            &bad_token,
        ),
        Err(Ok(SpendRailError::UnauthorizedToken))
    );

    // Attack 4: Session key tries to call `approve` instead of `transfer`
    let approve_ctx = vec![
        &env,
        Context::Contract(ContractContext {
            contract: usdc.clone(),
            fn_name: symbol_short!("approve"),
            args: vec![
                &env,
                vault_id.into_val(&env),
                attacker.into_val(&env),
                1_000_000i128.into_val(&env),
            ],
        }),
    ];
    assert_eq!(
        env.try_invoke_contract_check_auth::<SpendRailError>(
            &vault_id,
            &BytesN::from_array(&env, &payload),
            sig.clone().into_val(&env),
            &approve_ctx,
        ),
        Err(Ok(SpendRailError::UnauthorizedAction))
    );

    // Attack 5: Session key tries to call vault admin (`set_paused`)
    let admin_escalation = vec![
        &env,
        Context::Contract(ContractContext {
            contract: vault_id.clone(),
            fn_name: symbol_short!("set_pause"),
            args: vec![&env, false.into_val(&env)],
        }),
    ];
    assert_eq!(
        env.try_invoke_contract_check_auth::<SpendRailError>(
            &vault_id,
            &BytesN::from_array(&env, &payload),
            sig.clone().into_val(&env),
            &admin_escalation,
        ),
        Err(Ok(SpendRailError::UnauthorizedToken))
    );

    // Attack 6: Global pause blocks rail, but Owner still passes
    client.set_paused(&true);
    let valid_ctx = vec![&env, transfer_ctx(&env, &usdc, &vault_id, &merchant, 1_000_000)];
    assert_eq!(
        env.try_invoke_contract_check_auth::<SpendRailError>(
            &vault_id,
            &BytesN::from_array(&env, &payload),
            sig.clone().into_val(&env),
            &valid_ctx,
        ),
        Err(Ok(SpendRailError::VaultPaused))
    );
    let owner_sig = AuthSignature::Owner(sign_payload(&env, &owner_sk, &payload));
    assert!(env
        .try_invoke_contract_check_auth::<SpendRailError>(
            &vault_id,
            &BytesN::from_array(&env, &payload),
            owner_sig.into_val(&env),
            &valid_ctx,
        )
        .is_ok());
    client.set_paused(&false);

    // Attack 7: Expiry ledger passed
    env.ledger().with_mut(|l| l.sequence_number = 1501);
    assert_eq!(
        env.try_invoke_contract_check_auth::<SpendRailError>(
            &vault_id,
            &BytesN::from_array(&env, &payload),
            sig.clone().into_val(&env),
            &valid_ctx,
        ),
        Err(Ok(SpendRailError::RailExpired))
    );

    // Attack 8: Kill switch (revoke_rail) blocks even before expiry
    env.ledger().with_mut(|l| l.sequence_number = 1050);
    client.revoke_rail(&rail_id);
    assert_eq!(
        env.try_invoke_contract_check_auth::<SpendRailError>(
            &vault_id,
            &BytesN::from_array(&env, &payload),
            sig.into_val(&env),
            &valid_ctx,
        ),
        Err(Ok(SpendRailError::RailRevoked))
    );
}

#[test]
fn invalid_rail_configs_are_rejected() {
    let (env, _vault_id, client, _owner_sk, usdc, merchant, _attacker) = setup();
    let (sk, _) = keypair_from_seed(6);
    let pk = pubkey_in_env(&env, &sk);
    env.mock_all_auths();

    // max_per_tx > period_cap
    let res = client.try_create_rail(
        &String::from_str(&env, "Broken"),
        &RailKind::Allowance,
        &pk,
        &usdc,
        &vec![&env, merchant.clone()],
        &50_000_000,
        &10_000_000,
        &100,
        &5000,
    );
    assert_eq!(res, Err(Ok(SpendRailError::InvalidConfig)));

    // Empty allowlist
    let res_empty = client.try_create_rail(
        &String::from_str(&env, "No recipients"),
        &RailKind::Allowance,
        &pk,
        &usdc,
        &vec![&env],
        &10_000_000,
        &10_000_000,
        &100,
        &5000,
    );
    assert_eq!(res_empty, Err(Ok(SpendRailError::InvalidConfig)));
}
