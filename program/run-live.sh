#!/bin/bash
# Deploys to devnet (default) or a local network, then runs the story once.
# Usage: ./run-live.sh [devnet|local]
set -euo pipefail
cd "$(dirname "$0")"
export PATH="$HOME/.cargo/bin:$HOME/.local/share/solana/4.4.2/bin:$PATH"
case "${1:-devnet}" in devnet) URL=https://api.devnet.solana.com; K=keys;; local) URL=http://127.0.0.1:8899; K=target/local-keys;; *) echo "devnet or local"; exit 1;; esac
mkdir -p $K; chmod 700 $K
for n in deployer rosa maya shop scam; do [ -f $K/$n.json ] || solana-keygen new --no-bip39-passphrase --silent -o $K/$n.json >/dev/null; done
pub() { solana-keygen pubkey $K/$1.json; }
sol() { solana --url $URL --keypair $K/deployer.json --commitment confirmed "$@"; }
spl() { spl-token --url $URL --fee-payer $K/deployer.json "$@"; }
[ "$URL" = http://127.0.0.1:8899 ] && sol airdrop 5 >/dev/null
echo "Deployer balance: $(sol balance)"
ID=$(solana-keygen pubkey target/deploy/second_look-keypair.json)
sol program show $ID >/dev/null 2>&1 || sol program deploy target/deploy/second_look.so --program-id target/deploy/second_look-keypair.json
for n in rosa maya; do sol transfer --allow-unfunded-recipient $(pub $n) 0.03 >/dev/null; done
MINT=$(spl create-token --decimals 6 --mint-authority $(pub deployer) --output json | python3 -Ic 'import json,sys;print(json.load(sys.stdin)["commandOutput"]["address"])')
echo "Test USDC mint: $MINT"
for n in shop scam; do spl create-account $MINT --owner $(pub $n) >/dev/null; done
live() { CARGO_TARGET_DIR=target/check cargo run -q -p second_look --example live -- $URL $MINT $K "$@"; }
VAULT=$(live | tee /dev/stderr | awk '/^Vault/{print $2}')
spl mint $MINT 4280 --mint-authority $K/deployer.json --recipient-owner $VAULT >/dev/null
live story
echo "Deployer balance left: $(sol balance)"
