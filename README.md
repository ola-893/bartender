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

Choose **Interpret and quote**. Review the exact token paths, amounts, holdback, wallet addresses, expiry, realm, and estimated fee. With Adena, use **Review in Adena** to open the wallet prompt. With gnokey, choose **Download unsigned transaction**, then sign and broadcast the downloaded file. Use the current account number and sequence from the query. Each fresh account starts with sequence zero.

```sh
gnokey query "auth/accounts/YOUR_SIGNER_ADDRESS" -remote http://127.0.0.1:27657
gnokey sign -home "$PWD/.local-wallet" -chainid bartender-local \
  -account-number ACCOUNT_NUMBER -account-sequence SEQUENCE \
  -tx-path /path/to/bartender-NONCE.json bartender-local
gnokey broadcast -remote http://127.0.0.1:27657 /path/to/bartender-NONCE.json
```

Return to Bartender and choose **Check confirmation** if needed. The browser shows success after the configured chain returns a receipt matching the reviewed signer-scoped intent. For the example, the local realm confirms 30.000003 Token X total, 6 to the recipient and 24.000003 to the signer.

## Onyx testnet

The configured market is GnoSwap’s 0.30% pool `gno.land/r/gnoland/wugnot.wugnot:gno.land/r/gnoswap/gns.GNS:3000`. GNS has six decimals. Use **GNS** or its full token key in the prompt. A generic “Token X” on Onyx prompts clarification instead of picking an asset.

1. Fund a testnet wallet through the [Onyx faucet](https://faucet.gno.land/). Use a separate account from any mainnet wallet.
2. Copy **only** `gno/realm` to a temporary directory. Change its `gnomod.toml` module path to `gno.land/r/YOUR_SIGNER_ADDRESS/bartender`. Leave `intent.gno` byte for byte as checked in. The app checks the deployed source before offering the transaction. The fixtures are for the disposable local chain.
3. Deploy with your funded gnokey account. Before broadcasting, use `-simulate only` to check the gas and storage costs for the deployment. The account must have enough test GNOT for the deploy and the swap.

```sh
gnokey maketx addpkg -remote https://rpc.onyx.testnets.gno.land:443 \
  -chainid onyx-1 -pkgpath gno.land/r/YOUR_SIGNER_ADDRESS/bartender \
  -pkgdir /path/to/copied/realm -gas-wanted 50000000 -gas-fee 500000ugnot \
  YOUR_TESTNET_KEY
```

Run Bartender with the deployed path. In Adena, select Onyx with chain ID `onyx-1` and the [official RPC endpoint](https://docs.gno.land/resources/gnoland-networks/).

```sh
BARTENDER_REALM=gno.land/r/YOUR_SIGNER_ADDRESS/bartender \
  cargo run --locked --bin bartender
```

`BARTENDER_CHAIN` defaults to `onyx-1`. `BARTENDER_RPC` overrides the chain RPC and `BARTENDER_PORT` overrides the loopback port. `BARTENDER_FEE_ESTIMATE_UGNOT` sets the displayed gas fee estimate and the gas fee in the gnokey export. It defaults to 500,000 ugnot, a configurable budget rather than a gas simulation. Adena determines the final gas fee. Chain storage deposits are separate and vary with the transaction.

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
