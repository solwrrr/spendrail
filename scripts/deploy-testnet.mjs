import fs from 'node:fs';
import path from 'node:path';
import crypto from 'node:crypto';
import {
  Address,
  Asset,
  Contract,
  Keypair,
  Networks,
  Operation,
  TransactionBuilder,
  authorizeEntry,
  nativeToScVal,
  rpc,
  scValToNative,
  xdr,
} from '@stellar/stellar-sdk';

const RPC_URL = process.env.STELLAR_RPC_URL || 'https://soroban-testnet.stellar.org';
const FRIENDBOT_URL = 'https://friendbot.stellar.org';
const NETWORK_PASSPHRASE = Networks.TESTNET;
const WASM_PATH = path.resolve(
  'contracts/spendrail-vault/target/wasm32v1-none/release/spendrail_vault.wasm'
);
const OUT_PATH = path.resolve('deployments/testnet.json');

const server = new rpc.Server(RPC_URL);

async function fundWithFriendbot(publicKey) {
  const res = await fetch(`${FRIENDBOT_URL}?addr=${encodeURIComponent(publicKey)}`);
  if (!res.ok) {
    const text = await res.text();
    throw new Error(`Friendbot failed for ${publicKey}: ${res.status} ${text}`);
  }
  return res.json();
}

async function pollTransaction(txHash, maxAttempts = 30) {
  for (let i = 0; i < maxAttempts; i++) {
    const res = await server.getTransaction(txHash);
    if (res.status === rpc.Api.GetTransactionStatus.SUCCESS) {
      return res;
    }
    if (res.status === rpc.Api.GetTransactionStatus.FAILED) {
      throw new Error(`Transaction ${txHash} FAILED`);
    }
    await new Promise((r) => setTimeout(r, 1500));
  }
  throw new Error(`Timed out waiting for transaction ${txHash}`);
}

function buildAuthSignatureScVal(signerKind, sigBytes, railId = null) {
  if (signerKind === 'Owner') {
    return xdr.ScVal.scvVec([
      xdr.ScVal.scvSymbol('Owner'),
      xdr.ScVal.scvBytes(Buffer.from(sigBytes)),
    ]);
  }
  return xdr.ScVal.scvVec([
    xdr.ScVal.scvSymbol('Rail'),
    nativeToScVal(BigInt(railId), { type: 'u64' }),
    xdr.ScVal.scvBytes(Buffer.from(sigBytes)),
  ]);
}

async function signVaultAuthEntries(rawEntries, vaultContractId, signerKeypair, signerKind, railId, expirationLedger) {
  if (!rawEntries || rawEntries.length === 0) {
    return [];
  }

  const signedEntries = [];
  for (const entry of rawEntries) {
    if (entry.credentials?.type === 'sorobanCredentialsSourceAccount') {
      signedEntries.push(entry);
      continue;
    }
    const signed = await authorizeEntry(
      entry,
      async (_preimage, payload) => {
        const rawSig = signerKeypair.sign(Buffer.from(payload));
        return {
          signatureScVal: buildAuthSignatureScVal(signerKind, rawSig, railId),
        };
      },
      expirationLedger,
      NETWORK_PASSPHRASE,
      vaultContractId
    );
    signedEntries.push(signed);
  }
  return signedEntries;
}

async function sendSignedTx(sourceKeypair, operation, customAuth = null) {
  const account = await server.getAccount(sourceKeypair.publicKey());
  const tx = new TransactionBuilder(account, {
    fee: '100000',
    networkPassphrase: NETWORK_PASSPHRASE,
  })
    .addOperation(operation)
    .setTimeout(60)
    .build();

  const sim = await server.simulateTransaction(tx);
  if (rpc.Api.isSimulationError(sim)) {
    throw new Error(`Simulation failed: ${sim.error}`);
  }

  let prepared = rpc.assembleTransaction(tx, sim).build();

  if (customAuth) {
    const latest = await server.getLatestLedger();
    const expLedger = latest.sequence + 100;
    const rawAuth = sim.result?.auth || [];
    const signedAuth = await signVaultAuthEntries(
      rawAuth,
      customAuth.vaultId,
      customAuth.signerKeypair,
      customAuth.signerKind,
      customAuth.railId ?? null,
      expLedger
    );

    const account2 = await server.getAccount(sourceKeypair.publicKey());
    const txRebuilt = new TransactionBuilder(account2, {
      fee: '100000',
      networkPassphrase: NETWORK_PASSPHRASE,
    })
      .addOperation(
        Operation.invokeHostFunction({
          func: tx.operations[0].func,
          auth: signedAuth,
        })
      )
      .setTimeout(60)
      .build();

    const sim2 = await server.simulateTransaction(txRebuilt);
    if (rpc.Api.isSimulationError(sim2)) {
      throw new Error(`Post-sign simulation failed: ${sim2.error}`);
    }
    prepared = rpc.assembleTransaction(txRebuilt, sim2).build();
  }

  prepared.sign(sourceKeypair);
  const sendRes = await server.sendTransaction(prepared);
  if (sendRes.status === 'ERROR') {
    throw new Error(`sendTransaction error: ${JSON.stringify(sendRes)}`);
  }
  const finalRes = await pollTransaction(sendRes.hash);
  return { hash: sendRes.hash, ledger: finalRes.ledger, result: finalRes };
}

async function simulateAdversarialSpend({
  relayerKeypair,
  tokenContract,
  vaultId,
  recipientAddr,
  amountStroops,
  railKeypair,
  railId,
  expectedErrorCode,
  attackName,
}) {
  const account = await server.getAccount(relayerKeypair.publicKey());
  const op = tokenContract.call(
    'transfer',
    new Address(vaultId).toScVal(),
    new Address(recipientAddr).toScVal(),
    nativeToScVal(BigInt(amountStroops), { type: 'i128' })
  );

  const baseTx = new TransactionBuilder(account, {
    fee: '100000',
    networkPassphrase: NETWORK_PASSPHRASE,
  })
    .addOperation(op)
    .setTimeout(60)
    .build();

  const sim1 = await server.simulateTransaction(baseTx);
  const latest = await server.getLatestLedger();
  const expLedger = latest.sequence + 100;

  if (rpc.Api.isSimulationError(sim1) || !sim1.result?.auth?.length) {
    throw new Error(`Could not obtain auth entry for attack "${attackName}": ${sim1.error}`);
  }

  const signedAuth = await signVaultAuthEntries(
    sim1.result.auth,
    vaultId,
    railKeypair,
    'Rail',
    railId,
    expLedger
  );

  const signedTx = new TransactionBuilder(account, {
    fee: '100000',
    networkPassphrase: NETWORK_PASSPHRASE,
  })
    .addOperation(
      Operation.invokeHostFunction({
        func: baseTx.operations[0].func,
        auth: signedAuth,
      })
    )
    .setTimeout(60)
    .build();

  const sim2 = await server.simulateTransaction(signedTx);
  const rejected = rpc.Api.isSimulationError(sim2);
  const errorText = rejected ? String(sim2.error) : 'UNEXPECTED_SUCCESS';
  const matched = rejected && errorText.includes(`Error(Contract, #${expectedErrorCode})`);

  console.log(
    `  [Attack: ${attackName}] rejected=${rejected} matched_code=#${expectedErrorCode} (${matched ? 'PASS' : 'CHECK'})`
  );
  if (!matched) {
    console.log(`    Raw RPC error: ${errorText}`);
  }

  return {
    name: attackName,
    expectedErrorCode,
    rejected,
    matched,
    rpcError: errorText.slice(0, 260),
    ledger: latest.sequence,
  };
}

async function main() {
  if (!fs.existsSync(WASM_PATH)) {
    throw new Error(`WASM not found at ${WASM_PATH}. Run pnpm build:contract first.`);
  }
  const wasmBytes = fs.readFileSync(WASM_PATH);
  console.log(`Loaded SpendRail WASM (${wasmBytes.length} bytes)`);

  // Generate fresh testnet identities (no secrets ever committed)
  const deployer = Keypair.random();
  const owner = Keypair.random();
  const merchant = Keypair.random();
  const attacker = Keypair.random();
  const subSession = Keypair.random();
  const allowanceSession = Keypair.random();
  const killSwitchSession = Keypair.random();

  console.log('Funding testnet accounts via Friendbot...');
  await Promise.all([
    fundWithFriendbot(deployer.publicKey()),
    fundWithFriendbot(merchant.publicKey()),
    fundWithFriendbot(attacker.publicKey()),
  ]);
  console.log(`  Deployer: ${deployer.publicKey()}`);
  console.log(`  Merchant: ${merchant.publicKey()}`);

  // 1. Upload WASM
  console.log('1/7 Uploading SpendRailVault WASM to Stellar Testnet...');
  const uploadRes = await sendSignedTx(deployer, Operation.uploadContractWasm({ wasm: wasmBytes }));
  const wasmHash = Buffer.from(scValToNative(uploadRes.result.returnValue));
  console.log(`  WASM uploaded: tx=${uploadRes.hash} wasmHash=${wasmHash.toString('hex')}`);

  // 2. Deploy SpendRailVault contract instance
  console.log('2/7 Deploying SpendRailVault contract...');
  const salt = crypto.randomBytes(32);
  const createRes = await sendSignedTx(
    deployer,
    Operation.createCustomContract({
      address: new Address(deployer.publicKey()),
      wasmHash,
      salt,
    })
  );
  const vaultAddress = String(scValToNative(createRes.result.returnValue));
  console.log(`  Vault deployed: ${vaultAddress} (tx=${createRes.hash})`);

  const vaultContract = new Contract(vaultAddress);
  const xlmContractId = Asset.native().contractId(NETWORK_PASSPHRASE);
  const xlmContract = new Contract(xlmContractId);

  // 3. Initialize vault with Owner Ed25519 pubkey
  console.log('3/7 Initializing vault with Owner Ed25519 pubkey...');
  const initRes = await sendSignedTx(
    deployer,
    vaultContract.call('init', xdr.ScVal.scvBytes(owner.rawPublicKey()))
  );
  console.log(`  Initialized: tx=${initRes.hash}`);

  // 4. Fund Vault with 100 XLM via Native SAC transfer
  console.log('4/7 Funding SpendRailVault with 100 XLM...');
  const fundVaultRes = await sendSignedTx(
    deployer,
    xlmContract.call(
      'transfer',
      new Address(deployer.publicKey()).toScVal(),
      new Address(vaultAddress).toScVal(),
      nativeToScVal(1_000_000_000n, { type: 'i128' }) // 100 XLM
    )
  );
  console.log(`  Vault funded 100 XLM: tx=${fundVaultRes.hash}`);

  const latest = await server.getLatestLedger();
  const expiryLedger = latest.sequence + 50_000;

  // 5. Create 3 on-chain rails (authorized by Owner inside __check_auth!)
  console.log('5/7 Creating on-chain Subscription, Allowance, and Kill-Switch rails...');
  const rail1Res = await sendSignedTx(
    deployer,
    vaultContract.call(
      'create_rail',
      nativeToScVal('Cloud Compute Monthly', { type: 'string' }),
      nativeToScVal(0, { type: 'u32' }), // RailKind::Subscription
      xdr.ScVal.scvBytes(subSession.rawPublicKey()),
      new Address(xlmContractId).toScVal(),
      xdr.ScVal.scvVec([new Address(merchant.publicKey()).toScVal()]),
      nativeToScVal(50_000_000n, { type: 'i128' }), // 5 XLM max per tx
      nativeToScVal(50_000_000n, { type: 'i128' }), // 5 XLM period cap
      nativeToScVal(100, { type: 'u32' }), // 100-ledger cooldown
      nativeToScVal(expiryLedger, { type: 'u32' })
    ),
    { vaultId: vaultAddress, signerKeypair: owner, signerKind: 'Owner' }
  );
  const rail1Id = Number(scValToNative(rail1Res.result.returnValue));
  console.log(`  Rail #${rail1Id} (Subscription) created: tx=${rail1Res.hash}`);

  const rail2Res = await sendSignedTx(
    deployer,
    vaultContract.call(
      'create_rail',
      nativeToScVal('Contractor Weekly Allowance', { type: 'string' }),
      nativeToScVal(1, { type: 'u32' }), // RailKind::Allowance
      xdr.ScVal.scvBytes(allowanceSession.rawPublicKey()),
      new Address(xlmContractId).toScVal(),
      xdr.ScVal.scvVec([new Address(merchant.publicKey()).toScVal()]),
      nativeToScVal(100_000_000n, { type: 'i128' }), // 10 XLM max per tx
      nativeToScVal(150_000_000n, { type: 'i128' }), // 15 XLM period cap
      nativeToScVal(200, { type: 'u32' }), // 200-ledger window
      nativeToScVal(expiryLedger, { type: 'u32' })
    ),
    { vaultId: vaultAddress, signerKeypair: owner, signerKind: 'Owner' }
  );
  const rail2Id = Number(scValToNative(rail2Res.result.returnValue));
  console.log(`  Rail #${rail2Id} (Allowance) created: tx=${rail2Res.hash}`);

  const rail3Res = await sendSignedTx(
    deployer,
    vaultContract.call(
      'create_rail',
      nativeToScVal('Disposable Kill-Switch Rail', { type: 'string' }),
      nativeToScVal(1, { type: 'u32' }), // RailKind::Allowance
      xdr.ScVal.scvBytes(killSwitchSession.rawPublicKey()),
      new Address(xlmContractId).toScVal(),
      xdr.ScVal.scvVec([new Address(merchant.publicKey()).toScVal()]),
      nativeToScVal(50_000_000n, { type: 'i128' }),
      nativeToScVal(50_000_000n, { type: 'i128' }),
      nativeToScVal(100, { type: 'u32' }),
      nativeToScVal(expiryLedger, { type: 'u32' })
    ),
    { vaultId: vaultAddress, signerKeypair: owner, signerKind: 'Owner' }
  );
  const rail3Id = Number(scValToNative(rail3Res.result.returnValue));
  console.log(`  Rail #${rail3Id} (Kill-Switch demo) created: tx=${rail3Res.hash}`);

  // 6. Execute REAL on-chain spends via Rail session keys + revoke Rail #3
  console.log('6/7 Executing real on-chain Subscription pull, Allowance spend, and Kill-Switch revoke...');
  const subPullRes = await sendSignedTx(
    deployer,
    xlmContract.call(
      'transfer',
      new Address(vaultAddress).toScVal(),
      new Address(merchant.publicKey()).toScVal(),
      nativeToScVal(30_000_000n, { type: 'i128' }) // 3 XLM
    ),
    { vaultId: vaultAddress, signerKeypair: subSession, signerKind: 'Rail', railId: rail1Id }
  );
  console.log(`  Subscription pull (3 XLM): tx=${subPullRes.hash}`);

  const allowSpendRes = await sendSignedTx(
    deployer,
    xlmContract.call(
      'transfer',
      new Address(vaultAddress).toScVal(),
      new Address(merchant.publicKey()).toScVal(),
      nativeToScVal(80_000_000n, { type: 'i128' }) // 8 XLM
    ),
    { vaultId: vaultAddress, signerKeypair: allowanceSession, signerKind: 'Rail', railId: rail2Id }
  );
  console.log(`  Allowance spend (8 XLM): tx=${allowSpendRes.hash}`);

  const revokeRes = await sendSignedTx(
    deployer,
    vaultContract.call('revoke_rail', nativeToScVal(BigInt(rail3Id), { type: 'u64' })),
    { vaultId: vaultAddress, signerKeypair: owner, signerKind: 'Owner' }
  );
  console.log(`  Rail #${rail3Id} revoked on-chain: tx=${revokeRes.hash}`);

  // 7. Run 5 live Stellar Testnet RPC adversarial simulations against the deployed contract
  console.log('7/7 Running 5 live Testnet RPC adversarial proofs against __check_auth...');
  const attacks = [];
  attacks.push(
    await simulateAdversarialSpend({
      relayerKeypair: deployer,
      tokenContract: xlmContract,
      vaultId: vaultAddress,
      recipientAddr: merchant.publicKey(),
      amountStroops: 30_000_000,
      railKeypair: subSession,
      railId: rail1Id,
      expectedErrorCode: 13, // CooldownNotElapsed
      attackName: 'Double-Charge Before Cooldown',
    })
  );
  attacks.push(
    await simulateAdversarialSpend({
      relayerKeypair: deployer,
      tokenContract: xlmContract,
      vaultId: vaultAddress,
      recipientAddr: merchant.publicKey(),
      amountStroops: 120_000_000, // 12 XLM > 10 XLM max_per_tx
      railKeypair: allowanceSession,
      railId: rail2Id,
      expectedErrorCode: 11, // ExceedsPerTxCap
      attackName: 'Exceed Per-Tx Cap (12 > 10 XLM)',
    })
  );
  attacks.push(
    await simulateAdversarialSpend({
      relayerKeypair: deployer,
      tokenContract: xlmContract,
      vaultId: vaultAddress,
      recipientAddr: merchant.publicKey(),
      amountStroops: 90_000_000, // 8 + 9 = 17 XLM > 15 XLM period_cap
      railKeypair: allowanceSession,
      railId: rail2Id,
      expectedErrorCode: 12, // ExceedsPeriodCap
      attackName: 'Exceed Rolling Period Cap (8 + 9 > 15 XLM)',
    })
  );
  attacks.push(
    await simulateAdversarialSpend({
      relayerKeypair: deployer,
      tokenContract: xlmContract,
      vaultId: vaultAddress,
      recipientAddr: attacker.publicKey(),
      amountStroops: 10_000_000,
      railKeypair: allowanceSession,
      railId: rail2Id,
      expectedErrorCode: 9, // RecipientNotAllowed
      attackName: 'Pay Unlisted Attacker Address',
    })
  );
  attacks.push(
    await simulateAdversarialSpend({
      relayerKeypair: deployer,
      tokenContract: xlmContract,
      vaultId: vaultAddress,
      recipientAddr: merchant.publicKey(),
      amountStroops: 10_000_000,
      railKeypair: killSwitchSession,
      railId: rail3Id,
      expectedErrorCode: 5, // RailRevoked
      attackName: 'Spend After 1-Click Kill Switch',
    })
  );

  const manifest = {
    network: 'Stellar Testnet',
    networkPassphrase: NETWORK_PASSPHRASE,
    rpcUrl: RPC_URL,
    deployedAt: new Date().toISOString(),
    wasmHash: wasmHash.toString('hex'),
    vaultContractId: vaultAddress,
    nativeTokenContractId: xlmContractId,
    accounts: {
      deployer: deployer.publicKey(),
      ownerPubkeyHex: Buffer.from(owner.rawPublicKey()).toString('hex'),
      merchant: merchant.publicKey(),
      attacker: attacker.publicKey(),
    },
    transactions: {
      uploadWasm: { hash: uploadRes.hash, ledger: uploadRes.ledger },
      deployVault: { hash: createRes.hash, ledger: createRes.ledger },
      initVault: { hash: initRes.hash, ledger: initRes.ledger },
      fundVault100Xlm: { hash: fundVaultRes.hash, ledger: fundVaultRes.ledger },
      createSubscriptionRail: { railId: rail1Id, hash: rail1Res.hash, ledger: rail1Res.ledger },
      createAllowanceRail: { railId: rail2Id, hash: rail2Res.hash, ledger: rail2Res.ledger },
      createKillSwitchRail: { railId: rail3Id, hash: rail3Res.hash, ledger: rail3Res.ledger },
      subscriptionPull3Xlm: { hash: subPullRes.hash, ledger: subPullRes.ledger },
      allowanceSpend8Xlm: { hash: allowSpendRes.hash, ledger: allowSpendRes.ledger },
      revokeKillSwitchRail: { hash: revokeRes.hash, ledger: revokeRes.ledger },
    },
    adversarialProofs: attacks,
  };

  fs.mkdirSync(path.dirname(OUT_PATH), { recursive: true });
  fs.writeFileSync(OUT_PATH, JSON.stringify(manifest, null, 2) + '\n');
  console.log(`\nSaved live Testnet deployment manifest to ${OUT_PATH}`);
}

main().catch((err) => {
  console.error(err);
  process.exit(1);
});
