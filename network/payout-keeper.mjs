#!/usr/bin/env node
/**
 * Automated TKS L1 `payoutStakers` keeper (run every 6 hours via cron/systemd).
 *
 * Calls `IStakingPrecompile.payoutStakers(validator, era)` at 0x...0800 for every
 * active validator so era rewards never expire past HistoryDepth (112 eras / 28 days).
 *
 * Required env:
 *   KEEPER_PRIVATE_KEY  0x-prefixed gas-only wallet (needs no stake; just tiny TKS for gas)
 * Optional env:
 *   TKS_RPC_URL         defaults to https://rpc.tokenkickstarter.com
 *   LOOKBACK_ERAS       how many completed eras to check (default: 4 = 24 hours)
 *   DRY_RUN=1           simulate only without sending transactions
 *
 * Dependency: `npm install viem`
 */
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { dirname, join } from "node:path";
import { createPublicClient, createWalletClient, defineChain, http } from "viem";
import { privateKeyToAccount } from "viem/accounts";

const STAKING_PRECOMPILE = "0x0000000000000000000000000000000000000800";
const RPC_URL = process.env.TKS_RPC_URL || "https://rpc.tokenkickstarter.com";
const LOOKBACK_ERAS = Math.max(1, Number.parseInt(process.env.LOOKBACK_ERAS || "4", 10));
const DRY_RUN = process.env.DRY_RUN === "1";

const pk = process.env.KEEPER_PRIVATE_KEY;
if (!pk || !/^0x[0-9a-fA-F]{64}$/.test(pk)) {
  console.error("Set KEEPER_PRIVATE_KEY to a valid 0x-prefixed 32-byte private key.");
  process.exit(1);
}

const __dirname = dirname(fileURLToPath(import.meta.url));
const abi = JSON.parse(readFileSync(join(__dirname, "abi/IStakingPrecompile.json"), "utf8"));

const tksChain = defineChain({
  id: 7779,
  name: "TKS Network",
  nativeCurrency: { name: "TKS", symbol: "TKS", decimals: 18 },
  rpcUrls: { default: { http: [RPC_URL] } },
});

const account = privateKeyToAccount(pk);
const publicClient = createPublicClient({ chain: tksChain, transport: http(RPC_URL) });
const walletClient = createWalletClient({ account, chain: tksChain, transport: http(RPC_URL) });

async function main() {
  const [[activeEraIndex], historyDepth, validators] = await Promise.all([
    publicClient.readContract({ address: STAKING_PRECOMPILE, abi, functionName: "activeEra" }),
    publicClient.readContract({ address: STAKING_PRECOMPILE, abi, functionName: "historyDepth" }),
    publicClient.readContract({ address: STAKING_PRECOMPILE, abi, functionName: "activeValidators" }),
  ]);

  if (activeEraIndex === 0) {
    console.log("Active era is 0; no completed eras to pay out yet.");
    return;
  }

  const endEra = activeEraIndex - 1;
  const minByDepth = activeEraIndex > historyDepth ? activeEraIndex - historyDepth : 0;
  const startEra = Math.max(minByDepth, endEra >= LOOKBACK_ERAS - 1 ? endEra - (LOOKBACK_ERAS - 1) : 0);

  console.log(
    `Keeper=${account.address} activeEra=${activeEraIndex} eras=[${startEra}..${endEra}] validators=${validators.length} dryRun=${DRY_RUN}`
  );

  let paid = 0;
  let skipped = 0;
  const MAX_PAGES_PER_VALIDATOR = 20;

  for (let era = startEra; era <= endEra; era++) {
    for (const validator of validators) {
      for (let page = 0; page < MAX_PAGES_PER_VALIDATOR; page++) {
        try {
          const { request } = await publicClient.simulateContract({
            address: STAKING_PRECOMPILE,
            abi,
            functionName: "payoutStakers",
            args: [validator, era],
            account,
            value: 0n,
          });
          if (DRY_RUN) {
            console.log(`[DRY_RUN] would pay validator=${validator} era=${era}`);
            paid++;
            break; // Cannot advance on-chain claim cursor in dry-run mode.
          }
          const hash = await walletClient.writeContract(request);
          const receipt = await publicClient.waitForTransactionReceipt({ hash });
          console.log(
            `Paid validator=${validator} era=${era} page=${page} tx=${hash} status=${receipt.status}`
          );
          paid++;
        } catch (err) {
          const msg = err?.shortMessage || err?.message || String(err);
          if (/AlreadyClaimed|InvalidEraToReward|EmptyTargets|NoCorrection|NotStash|NotExposed/i.test(msg)) {
            if (page === 0) skipped++;
            break;
          }
          console.warn(`Skipped validator=${validator} era=${era} page=${page}: ${msg}`);
          skipped++;
          break;
        }
      }
    }
  }

  console.log(`Done. paid=${paid} skipped=${skipped}`);
}

main().catch((err) => {
  console.error("Keeper failed:", err);
  process.exit(1);
});
