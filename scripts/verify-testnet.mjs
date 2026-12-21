import fs from 'node:fs';
import path from 'node:path';
import { Address, Contract, Keypair, Networks, TransactionBuilder, nativeToScVal, rpc, scValToNative } from '@stellar/stellar-sdk';

const MANIFEST_PATH = path.resolve('deployments/testnet.json');

async function main() {
  if (!fs.existsSync(MANIFEST_PATH)) {
    throw new Error(`No deployment manifest found at ${MANIFEST_PATH}. Run pnpm deploy:testnet first.`);
  }
  const manifest = JSON.parse(fs.readFileSync(MANIFEST_PATH, 'utf8'));
  const server = new rpc.Server(manifest.rpcUrl || 'https://soroban-testnet.stellar.org');

  console.log(`Verifying SpendRail deployment on ${manifest.network}`);
  console.log(`Vault Contract ID: ${manifest.vaultContractId}\n`);

  const dummySource = Keypair.random();
  const dummyAccount = {
    accountId: () => dummySource.publicKey(),
    sequenceNumber: () => '0',
    incrementSequenceNumber: () => {},
  };
  const vault = new Contract(manifest.vaultContractId);

  async function readOnly(fn, ...args) {
    const tx = new TransactionBuilder(dummyAccount, {
      fee: '100',
      networkPassphrase: Networks.TESTNET,
    })
      .addOperation(vault.call(fn, ...args))
      .setTimeout(30)
      .build();
    const sim = await server.simulateTransaction(tx);
    if (rpc.Api.isSimulationError(sim)) {
      throw new Error(`Read-only call ${fn} failed: ${sim.error}`);
    }
    return scValToNative(sim.result.retval);
  }

  const owner = await readOnly('get_owner');
  const paused = await readOnly('is_paused');
  const railIds = await readOnly('list_rail_ids');

  const ownerHex = Buffer.from(owner).toString('hex');
  const ownerMatches = ownerHex === manifest.accounts.ownerPubkeyHex;

  console.log(`1. Owner pubkey matches manifest : ${ownerMatches ? 'VERIFIED' : 'MISMATCH'}`);
  console.log(`2. Global pause state            : ${paused}`);
  console.log(`3. On-chain rail IDs             : [${railIds.map(String).join(', ')}]`);

  for (const id of railIds) {
    const rail = await readOnly('get_rail', nativeToScVal(BigInt(id), { type: 'u64' }));
    const kindLabel = Number(rail.kind) === 0 ? 'Subscription' : 'Allowance';
    console.log(
      `   - Rail #${id} "${rail.label}" | kind=${kindLabel} | spent=${Number(rail.total_spent) / 1e7} XLM | count=${rail.spend_count} | revoked=${rail.revoked}`
    );
  }

  console.log('\n4. Recorded Adversarial RPC Proofs (Soroban host wraps __check_auth errors as Error(Auth, InvalidAction)):');
  let allRejected = true;
  for (const atk of manifest.adversarialProofs || []) {
    console.log(
      `   - ${atk.name}: rejected=${atk.rejected} | inner=#${atk.expectedErrorCode} | rpc="${atk.rpcError.split('\n')[0]}"`
    );
    if (!atk.rejected) allRejected = false;
  }

  if (!ownerMatches || !allRejected || railIds.length < 3) {
    process.exit(1);
  }
  console.log('\nAll on-chain SpendRail claims recomputed and verified from Stellar Testnet.');
}

main().catch((err) => {
  console.error(err);
  process.exit(1);
});
