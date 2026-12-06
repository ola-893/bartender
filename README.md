# Bartender

Bartender turns a plain-English request into a reviewed, exact-input Gno swap and one output split. It runs on your computer, uses a local model, and hands the reviewed transaction to Adena or the official `gnokey` wallet. Gno executes the swap and split in one transaction and records the actual result.

The pack supports native test GNOT into GNS on Onyx. The local simulation calls the output **Token X** and runs a deterministic liquidity fixture. It uses the same Bartender realm, wallet message format, and limits as the Onyx configuration.

## Try the complete flow locally

You need Rust and its WASM target, `wasm-pack`, [Ollama](https://ollama.com/), and the Gno v1.8.1 `gnodev` and `gnokey` binaries from the [official release](https://github.com/gnolang/gno/releases/tag/v1.8.1).

```sh
rustup target add wasm32-unknown-unknown
cargo install wasm-pack --locked
ollama pull qwen2.5:1.5b
ollama serve
```

If the Ollama app is already running, skip `ollama serve`. Bartender defaults to `http://127.0.0.1:11434/v1` and `qwen2.5:1.5b`. Set `BARTENDER_MODEL_URL` and `BARTENDER_MODEL` for a different loopback OpenAI-compatible endpoint and installed model. For example, use `http://127.0.0.1:1234/v1` for a configured LM Studio server. The endpoint must support schema-formatted chat responses. Bartender uses no API key.

Create a **disposable local wallet** and use its public address in `-add-account`. This keeps it separate from your other wallet data.

```sh
gnokey add -home "$PWD/.local-wallet" -nobackup bartender-local
gnokey list -home "$PWD/.local-wallet"
gnodev local -chain-id bartender-local -no-examples -no-web -no-watch \
  -unsafe-api=false -node-rpc-listener 127.0.0.1:27657 \
  -add-account 'YOUR_SIGNER_ADDRESS=1000000000ugnot' \
  gno/realm gno/fixtures/wugnot gno/fixtures/gns gno/fixtures/router
```

In a separate terminal, build the Web interface and run the loopback server.

```sh
wasm-pack build --release --no-opt --target web --out-dir platforms/web/pkg
BARTENDER_CHAIN=bartender-local cargo run --locked --bin bartender
```

Open [http://127.0.0.1:8787](http://127.0.0.1:8787). Connect Adena to `bartender-local` with RPC `http://127.0.0.1:27657`, or select **Use gnokey instead** and enter your public signer address. Example recipient for a disposable local run:

> Swap 10 testnet GNOT for Token X. Send 20% of what I receive to g1jg8mtutu9khhfwc4nxmuhcpftf0pajdhfvsqf5 and keep the rest. Only proceed if the swap returns at least 24 Token X.

Choose **Get quote**. Review the exact token paths, amounts, holdback, wallet addresses, expiry, realm, and estimated fee. With Adena, use **Settle up in Adena** to open the wallet prompt. With gnokey, choose **Settle up with gnokey** to download the unsigned transaction, then sign and broadcast the downloaded file. Use the current account number and sequence from the query. Each fresh account starts with sequence zero.

```sh
gnokey query "auth/accounts/YOUR_SIGNER_ADDRESS" -remote http://127.0.0.1:27657
gnokey sign -home "$PWD/.local-wallet" -chainid bartender-local \
  -account-number ACCOUNT_NUMBER -account-sequence SEQUENCE \
  -tx-path /path/to/bartender-NONCE.json bartender-local
gnokey broadcast -remote http://127.0.0.1:27657 /path/to/bartender-NONCE.json
```

Return to Bartender and choose **Check settlement** if needed. The browser shows success after the configured chain returns a receipt matching the reviewed signer-scoped intent. For the example, the local realm confirms 30.000003 Token X total, 6 to the recipient and 24.000003 to the signer.

## The tavern

**Order** is where you ask Bartender. A suggested order fills the request for you to edit. Replace the recipient placeholder with a full Gno address and review the quote before settling up. **Kegs** shows a read-only quote for one GNOT from the configured pool.

**Chalkboard** records confirmed settlements in this browser. **Barters** shows the total output and **Payments** shows the recipient’s share. Open a receipt to see the signer, recipient, and order ID. History stays with the browser origin and is filtered to the configured chain and realm.

**Cellar** shows native GNOT, wrapped GNOT, and the pack’s output token for the selected wallet. It reads chain balances and works with a public gnokey address.

## Onyx testnet

The configured market is GnoSwap’s 0.30% pool `gno.land/r/gnoland/wugnot.wugnot:gno.land/r/gnoswap/gns.GNS:3000`. GNS has six decimals. Use **GNS** or its full token key in the prompt. A generic “Token X” on Onyx prompts clarification instead of picking an asset.

### Confirmed swap and split

On December 6, 2026, Bartender used local Ollama (`qwen2.5:1.5b`) to prepare an order for **0.1 GNOT** with a minimum of **0.4 GNS** and a **20%** split. The browser exported the reviewed batch, `gnokey` signed it, and Bartender confirmed the matching realm receipt after broadcast.

| Onyx result | Value |
| --- | --- |
| Realm | [`gno.land/r/g140slt64r9dwj8v847czzwevp6qnnsulyjscwj2/intent`](https://onyx.testnets.gno.land/r/g140slt64r9dwj8v847czzwevp6qnnsulyjscwj2/intent) |
| Transaction | [`lAQSMUSCO3seM8ZKxJCdiEopjQGjzmA+B2KdnWKAsvY=`](https://rpc.onyx.testnets.gno.land/tx?hash=0x9404123144823B7B1E33C64AC4909D884A298D01A3CE603E07629D9D6280B2F6) |
| Block | `1654283` |
| Receipt ID | `d9541a370be54b3fb1181576c4fa7e83` |
| Actual output | 0.425467 GNS |
| Sent to `g1qqarrvq4jfs6y7ml3dalmcctkqq3suzppxapre` | 0.085093 GNS |
| Kept by `g140slt64r9dwj8v847czzwevp6qnnsulyjscwj2` | 0.340374 GNS |
| Gas used and fee | 144,530,815 gas, 0.18 test GNOT |
| Net storage deposit | 0.5075 test GNOT |

Both wallets started with zero GNS, and the post-settlement balances matched their respective payouts. The signer kept the rounding remainder.

### Reproduce on Onyx

Run the following after building the Web interface and starting Ollama as described above. You can use the public realm with your own funded Onyx wallet and a distinct recipient.

```sh
BARTENDER_CHAIN=onyx-1 \
  BARTENDER_REALM=gno.land/r/g140slt64r9dwj8v847czzwevp6qnnsulyjscwj2/intent \
  BARTENDER_FEE_ESTIMATE_UGNOT=180000 \
  cargo run --locked --bin bartender
```

1. Open [Bartender](http://127.0.0.1:8787), go to **Cellar**, select **Use gnokey instead**, and enter your Onyx address. Go back to **Order**.
2. Enter: “Barter 0.1 test GNOT for GNS. Send 20% of the actual output to RECIPIENT_ADDRESS and keep the rest. Minimum output: 0.4 GNS.” Replace `RECIPIENT_ADDRESS` with the full address.
3. Select **Get quote**. Review the signer, recipient, expected output, minimum, expiry, and gas budget. Select **Settle up with gnokey** to export the exact reviewed batch.
4. Query your account number and sequence, sign the file, then dry-run and broadcast it before the quote expires. If a quote expires, request a fresh one in Bartender.

```sh
gnokey query "auth/accounts/YOUR_SIGNER_ADDRESS" -remote https://rpc.onyx.testnets.gno.land:443
gnokey sign -chainid onyx-1 -account-number ACCOUNT_NUMBER -account-sequence SEQUENCE \
  -tx-path /path/to/bartender-NONCE.json YOUR_TESTNET_KEY
gnokey broadcast -dry-run -remote https://rpc.onyx.testnets.gno.land:443 /path/to/bartender-NONCE.json
gnokey broadcast -remote https://rpc.onyx.testnets.gno.land:443 /path/to/bartender-NONCE.json
```

5. Select **Check settlement** in Bartender to read the matching receipt. You can also query the confirmed example directly, without a key.

```sh
gnokey query vm/qeval -remote https://rpc.onyx.testnets.gno.land:443 -data \
  'gno.land/r/g140slt64r9dwj8v847czzwevp6qnnsulyjscwj2/intent.Receipt("g140slt64r9dwj8v847czzwevp6qnnsulyjscwj2","d9541a370be54b3fb1181576c4fa7e83")'
```

The Onyx run used gnokey. Adena's extension approval flow remains unverified.

### Deploy your own realm

1. Fund a testnet wallet through the [Onyx faucet](https://faucet.gno.land/). Use a separate account from any mainnet wallet.
2. Copy **only** `gno/realm` to a temporary directory. Change its `gnomod.toml` module path to `gno.land/r/YOUR_SIGNER_ADDRESS/intent`. Gno requires the last path component to match `package intent`. Leave `intent.gno` byte for byte as checked in so the app can verify the deployed source. The fixtures are for the disposable local chain.
3. Run the deployment command with your funded gnokey account. Its dry run reports the gas and storage costs. After reviewing those costs, rerun with `-simulate test` to deploy.

```sh
gnokey maketx addpkg -remote https://rpc.onyx.testnets.gno.land:443 \
  -chainid onyx-1 -pkgpath gno.land/r/YOUR_SIGNER_ADDRESS/intent \
  -pkgdir /path/to/copied/realm -simulate only \
  -gas-wanted 50000000 -gas-fee 500000ugnot -max-deposit 2000000ugnot \
  YOUR_TESTNET_KEY
```

Run Bartender with the deployed path. In Adena, select Onyx with chain ID `onyx-1` and the [official RPC endpoint](https://docs.gno.land/resources/gnoland-networks/).

```sh
BARTENDER_REALM=gno.land/r/YOUR_SIGNER_ADDRESS/intent \
  cargo run --locked --bin bartender
```

`BARTENDER_CHAIN` defaults to `onyx-1`. `BARTENDER_RPC` overrides the chain RPC and `BARTENDER_PORT` overrides the loopback port. `BARTENDER_GAS_WANTED` sets the gas limit carried from review into the gnokey export. It defaults to 180,000,000 on Onyx and 50,000,000 on the local fixture chain. `BARTENDER_FEE_ESTIMATE_UGNOT` sets the displayed and exported gas fee and defaults to 500,000 ugnot. These are configurable budgets. Adena determines its final gas fee. Storage deposits are separate and visible in the dry run.

## Run the checks

```sh
cargo fmt --all --check
cargo test --locked
cargo check --locked --lib --target wasm32-unknown-unknown
cargo test --locked --test settlement signed_batch_executes_and_rolls_back_on_chain -- --ignored --nocapture
cargo test --locked --test settlement onyx_quotes_verified_route -- --ignored --nocapture
```

Set `GNODEV` and `GNOKEY` if the binaries are outside `PATH`. The signed settlement test creates its own disposable wallet and loopback node. It checks exact payouts and remainder, caller and allowance checks, minimum output, expiry, duplicate execution, and rollback after the first split payment. The live quote check uses public Onyx RPC and has no wallet side effects.

See [architecture and verification](docs/architecture.md) for the Worka trace, execution details, and public testnet qualification status.
