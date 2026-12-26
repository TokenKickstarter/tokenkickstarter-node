#!/bin/bash
# ============================================================
#  TKS Validator Node — Produce Blocks & Earn Rewards
#  Connects via direct TCP 30333 and WSS seeds (Cloudflare 443)
# ============================================================

set -e

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
BINARY="${SCRIPT_DIR}/../target/release/tks-chain-node"
CHAINSPEC="${SCRIPT_DIR}/tks-network-spec-raw.json"
DATA_DIR="${HOME}/.tks/validator-data"
NODE_NAME="${TKS_NODE_NAME:-TKS-Validator-$(hostname)}"

if [ ! -f "$BINARY" ]; then BINARY="tks-chain-node"; fi

BOOTNODES=(
  "/ip4/144.91.122.247/tcp/30333/p2p/12D3KooWJdK1KAe1BBjsGjgdc9vSWhibk63B8qXwpPFe5p5Saa88"
  "/dns/seed.tokenkickstarter.com/tcp/443/wss/p2p/12D3KooWJdK1KAe1BBjsGjgdc9vSWhibk63B8qXwpPFe5p5Saa88"
  "/dns/seed.tkstoken.com/tcp/443/wss/p2p/12D3KooWJdK1KAe1BBjsGjgdc9vSWhibk63B8qXwpPFe5p5Saa88"
  "/dns/seed.tksscan.com/tcp/443/wss/p2p/12D3KooWJdK1KAe1BBjsGjgdc9vSWhibk63B8qXwpPFe5p5Saa88"
  "/dns/seed.tokenkickstarter.ink/tcp/443/wss/p2p/12D3KooWJdK1KAe1BBjsGjgdc9vSWhibk63B8qXwpPFe5p5Saa88"
  "/dns/seed.tokenkickstarter.xyz/tcp/443/wss/p2p/12D3KooWJdK1KAe1BBjsGjgdc9vSWhibk63B8qXwpPFe5p5Saa88"
  "/dns/seed.tokenkickstarter.pw/tcp/443/wss/p2p/12D3KooWJdK1KAe1BBjsGjgdc9vSWhibk63B8qXwpPFe5p5Saa88"
)

echo "============================================"
echo "  TKS Validator Node"
echo "  Name:  $NODE_NAME"
echo "  Data:  $DATA_DIR"
echo ""
echo "  ⚠️  Run inject-validator-keys.sh first!"
echo "============================================"

mkdir -p "$DATA_DIR"

BOOTNODE_ARGS=""
for bn in "${BOOTNODES[@]}"; do
  BOOTNODE_ARGS="$BOOTNODE_ARGS --bootnodes $bn"
done

exec "$BINARY" \
  --chain "$CHAINSPEC" \
  --base-path "$DATA_DIR" \
  $BOOTNODE_ARGS \
  --port 30334 \
  --rpc-port 9945 \
  --rpc-external \
  --rpc-cors all \
  --name "$NODE_NAME" \
  --validator \
  --pool-limit 24576 \
  --pool-kbytes 20480 \
  --out-peers 25 \
  --in-peers 25 \
  --log info
