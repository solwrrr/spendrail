use soroban_sdk::{contracterror, contracttype, Address, BytesN, String, Vec};

/// Typed, deterministic error codes returned by `__check_auth` and admin methods.
/// Every negative test in `src/test.rs` asserts the exact error variant.
#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq, PartialOrd, Ord)]
#[repr(u32)]
pub enum SpendRailError {
    AlreadyInitialized = 1,
    NotInitialized = 2,
    VaultPaused = 3,
    RailNotFound = 4,
    RailRevoked = 5,
    RailExpired = 6,
    UnauthorizedAction = 7,
    UnauthorizedToken = 8,
    RecipientNotAllowed = 9,
    InvalidAmount = 10,
    ExceedsPerTxCap = 11,
    ExceedsPeriodCap = 12,
    CooldownNotElapsed = 13,
    MultipleSubCallsNotAllowed = 14,
    InvalidConfig = 15,
    InvalidSignature = 16,
}

/// Distinguishes between a pull-based recurring subscription (strict cooldown between pulls)
/// and a one-link allowance (budget that resets every period window).
#[contracttype]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RailKind {
    /// Merchant or service may pull at most once per `period_ledgers`, up to `max_per_tx`.
    Subscription = 0,
    /// Holder of the scoped session key may spend up to `period_cap` per `period_ledgers` window.
    Allowance = 1,
}

/// On-chain policy state for a single SpendRail grant.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Rail {
    pub id: u64,
    pub label: String,
    pub kind: RailKind,
    pub session_pubkey: BytesN<32>,
    pub token: Address,
    pub allowed_recipients: Vec<Address>,
    pub max_per_tx: i128,
    pub period_cap: i128,
    pub period_ledgers: u32,
    pub window_start_ledger: u32,
    pub window_spent: i128,
    pub last_spend_ledger: u32,
    pub total_spent: i128,
    pub spend_count: u32,
    pub expiry_ledger: u32,
    pub revoked: bool,
}

/// Signature payload passed to `__check_auth`.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum AuthSignature {
    /// Vault owner Ed25519 signature — full administrative & transfer control.
    Owner(BytesN<64>),
    /// Scoped rail session-key signature — strictly bounded by the rail's on-chain policy.
    Rail(u64, BytesN<64>),
}

/// Storage keys for the SpendRail vault contract.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum DataKey {
    Owner,
    Paused,
    NextRailId,
    Rail(u64),
    RailIds,
}
