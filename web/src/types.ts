export interface TxRecord {
  hash: string;
  ledger: number;
  railId?: number;
}

export interface AdversarialProof {
  name: string;
  expectedErrorCode: number;
  rejected: boolean;
  matched: boolean;
  rpcError: string;
  ledger: number;
}

export interface TestnetManifest {
  network: string;
  networkPassphrase: string;
  rpcUrl: string;
  deployedAt: string;
  wasmHash: string;
  vaultContractId: string;
  nativeTokenContractId: string;
  accounts: {
    deployer: string;
    ownerPubkeyHex: string;
    merchant: string;
    attacker: string;
  };
  transactions: {
    uploadWasm: TxRecord;
    deployVault: TxRecord;
    initVault: TxRecord;
    fundVault100Xlm: TxRecord;
    createSubscriptionRail: TxRecord;
    createAllowanceRail: TxRecord;
    createKillSwitchRail: TxRecord;
    subscriptionPull3Xlm: TxRecord;
    allowanceSpend8Xlm: TxRecord;
    revokeKillSwitchRail: TxRecord;
  };
  adversarialProofs: AdversarialProof[];
}

export type RailKind = 'Subscription' | 'Allowance';

export interface LocalRail {
  id: number;
  label: string;
  kind: RailKind;
  recipient: string;
  maxPerTx: number;
  periodCap: number;
  periodLedgers: number;
  spentInWindow: number;
  spendCount: number;
  revoked: boolean;
  shareUrl: string;
}
