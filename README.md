# Bartender

Bartender turns a plain-English request into a reviewed testnet transaction. On Gno Onyx it supports exact-input swaps, payments, and staking with Adena. On Solana Devnet it sends native SOL with the Phantom browser extension. Ollama is the default for both networks and needs no hosted API key.

The pack supports native test GNOT into GNS on Onyx. The local simulation calls the output **Token X** and runs a deterministic liquidity fixture. It uses the same Bartender realm, wallet message format, and limits as the Onyx configuration.

## Explore before ordering

In **Order**, ask what you can do if Bitcoin is falling, whether Bartender can short BTC, or what assets and actions are available. Market references use Kraken’s public [Ticker](https://docs.kraken.com/api-reference/market-data/get-ticker-information) and [OHLC](https://docs.kraken.com/api-reference/market-data/get-ohlc-data) endpoints for BTC/USD, ETH/USD, and SOL/USD. No Kraken or hosted model key is required.

Bartender compares Kraken’s last traded price with the latest completed candle close at or before the requested cutoff. It uses a rolling 24-hour window by default and supports explicit rolling windows from 1 minute to 365 days. “Today” uses Kraken’s UTC midnight open. “What about SOL?” after a market answer carries forward that window. The answer shows the window and UTC observation time. If Kraken reports no trade in the most recent three minutes, or the lookup fails, Bartender reports that it cannot verify the move. The selected model gets structured reference data and testnet capabilities. GnoSwap supplies Onyx execution quotes separately.

Try “What would 0.1 GNOT get me on Onyx?” Bartender reads the GnoSwap pool without a wallet. Reply “Use that quote, but make it half” for a fresh quote at 0.05 test GNOT. Ask “What’s the fee?” to see the network estimate, then “Show me the review” to continue. Bartender asks for any missing split, recipient, and minimum before preparing a new review. You can also ask it to compare two GNOT amounts and then choose the smaller or larger quote. Fee, token, and market questions keep the order available. Changes to transaction terms require a fresh review before signing.

## Send SOL on Devnet

1. Start Ollama, pull `qwen2.5:1.5b`, and build and run Bartender using the commands below. The default Solana endpoint is the official Devnet RPC. Set `BARTENDER_SOLANA_RPC` to a different HTTPS Devnet RPC if needed. Bartender checks the cluster genesis hash before review, signing, submission, and confirmation. [Solana public RPC endpoints](https://solana.com/developers/docs/references/clusters)
2. Install and unlock **Phantom** in Chrome. In Phantom, open **Settings → Developer Settings**, enable **Testnet Mode**, and select **Solana Devnet**. Keep **Auto-Confirm on localhost** off when testing the review and approval flow. [Phantom testnet settings](https://help.phantom.com/articles/5997313271699) · [Phantom developer settings](https://help.phantom.com/articles/28951369255699)
3. Copy the Phantom Devnet address and request test SOL at the [official faucet](https://faucet.solana.com/). For the example, fund at least **0.010005 Devnet SOL** for the transfer and its observed 5,000-lamport fee. Request **0.02 SOL** or the minimum the faucet offers, then check the actual fee in the review. The Devnet RPC returned code `410` when asked for a direct airdrop.
4. In **Order**, say “Send 0.01 devnet SOL to this address.” Reply with the full Solana recipient address. Connect Phantom when prompted. **Cellar** also connects Phantom and displays its Devnet SOL balance alongside the Gno wallet.
5. Review **Solana Devnet**, the signer and recipient, the amount, and the estimated fee. Choose **Sign in Phantom** and approve the exact transaction in the extension. If the blockhash expires, use **Get fresh review** before opening Phantom again.
6. On the **Chalkboard**, wait for **Transfer confirmed** and open **View on Solana Explorer**. Reloading while the order is pending resumes tracking its saved signature. To verify the destination independently, compare `solana --url devnet balance RECIPIENT` before and after, or inspect the transaction's recipient pre- and post-balances.

### Confirmed Phantom transfer

Local Ollama (`qwen2.5:1.5b`) interpreted “Send 0.01 devnet SOL to DV5Xn6zvenuLamwQRL2dizyVh6C8RzkQVE3e1N7K1kpH.” Bartender simulated the transfer and presented the review in Chrome. Phantom signed after approval, and the Chalkboard showed **Transfer confirmed** with the same signature after a page reload.

| Devnet result | Value |
| --- | --- |
| Finalized transaction | [Solana Explorer](https://explorer.solana.com/tx/5a9qXURxwsfcFcD2Rfe3ZHNWy4t2DFKidoVELFabrqao9Shgy68qhtXuPieE7b6uxEqQTeiavAmP3VG2WUsqTKq9?cluster=devnet) · slot `530437692` |
| Sender `HEUCYR4t5hd963wLsmzhSCK6mR1vSHDrvM9DZHmp2sBK` | 10 SOL → 9.989995 SOL |
| Recipient `DV5Xn6zvenuLamwQRL2dizyVh6C8RzkQVE3e1N7K1kpH` | 0 SOL → 0.01 SOL |
| Actual network fee | 0.000005 SOL (5,000 lamports) |

Bartender sets a zero compute-unit price for this Devnet order so Phantom preserves the reviewed fee. The signer, recipient, amount, and fee in the finalized transaction matched the review.

Native network configuration lives in [src/networks.rs](src/networks.rs).

## Send GNOT to AtomOne

Bartender also supports a test GNOT send from Gno to AtomOne when an IBC v2
route is configured. Set `BARTENDER_IBC_ROUTE=config/ibc-devnet.json` to
use the controlled `dev` ↔ `ibctest-1` pair after starting both chains
and the relayer. See the [devnet proof and setup](docs/ibc-devnet-proof.md)
for the restart, voucher credit, and refund transactions. The public
`onyx-1` ↔ `atomone-testnet-1` route awaits deployment and registration.

## Deploy the Web demo

The default Docker image serves the Web build and Rust API on one origin and
uses the Qwen API. It includes the official `gnokey` binary for unsigned Onyx
staking simulations. Adena and Phantom handle signing in the visitor’s browser.

```sh
docker build -t bartender .
docker run --rm --env-file .env -p 127.0.0.1:8787:8787 bartender
```

Open [Bartender](http://127.0.0.1:8787) when
[the health check](http://127.0.0.1:8787/healthz) returns HTTP 200.
Set `BARTENDER_CLOUD_MODEL_URL` to the OpenAI-compatible endpoint for the key’s
region and `BARTENDER_CLOUD_API_KEY` to the key. The hosted image defaults to
`BARTENDER_CLOUD_MODEL=qwen-plus`. For Railway, set the key as a sealed service
variable, deploy the root Dockerfile, generate an HTTPS service domain, and set
the health-check path to `/healthz`. The server honors Railway’s `PORT` and
`RAILWAY_PUBLIC_DOMAIN`. On other hosts, set `BARTENDER_PUBLIC_ORIGIN` to the
public HTTPS origin.

For a keyless Docker run with bundled Ollama, build the `local` target with
`docker build --target local -t bartender-local .` and run it with
`docker run --rm -p 127.0.0.1:8787:8787 bartender-local`. Give it at least 2 GB of RAM.

The image points to the existing intent and staking guard realms on `onyx-1`
and to Solana Devnet. It uses the official Onyx RPC, which provides the
transaction index needed for staking receipts. The controlled AtomOne bridge
route is opt-in and its public counterpart remains pending. Chalkboard
history is stored in each browser for the URL it used.

## Try the complete flow locally

You need Rust and its WASM target, `wasm-pack`, and [Ollama](https://ollama.com/). The local chain and CLI signing examples also use the Gno v1.8.1 `gnodev` and `gnokey` binaries from the [official release](https://github.com/gnolang/gno/releases/tag/v1.8.1). To use Adena on the public testnet, follow [Reproduce on Onyx](#reproduce-on-onyx) after starting Ollama.

```sh
rustup target add wasm32-unknown-unknown
cargo install wasm-pack --locked
ollama pull qwen2.5:1.5b
ollama serve
```

If the Ollama app is already running, skip `ollama serve`. Bartender defaults to `http://127.0.0.1:11434/v1` and `qwen2.5:1.5b`. The model picker lists installed models from Ollama or the configured runner. Install another model in your runner and reopen the picker to refresh the list. Set `BARTENDER_MODEL_URL` and `BARTENDER_MODEL` for a different loopback OpenAI-compatible endpoint and default model, such as an LM Studio server at `http://127.0.0.1:1234/v1`. Use models that support schema-formatted chat responses. Local inference needs no API key.

For optional cloud inference, set the following environment variables on the Bartender server and restart it.

| Variable | Value |
| --- | --- |
| `BARTENDER_CLOUD_MODEL_URL` | HTTPS base URL of an OpenAI-compatible provider, such as `https://api.openai.com/v1` |
| `BARTENDER_CLOUD_API_KEY` | A server-side API key for that provider |
| `BARTENDER_CLOUD_MODEL` | Optional. Starts the server in cloud-only mode and sets its default model. |
| `BARTENDER_CLOUD_MODELS` | Optional comma-separated IDs of models that support JSON-schema chat responses. In cloud-only mode it defaults to the selected model. With Ollama enabled and no list configured, the server discovers models from the provider’s `/models` endpoint. |

The composer lists models by name. When the same model ID is available from both runners, the picker uses the local one. For cloud inference, the server sends your order text, including follow-ups and any typed addresses, to the configured provider. The server keeps the key out of the browser. Each browser session starts with the server’s configured default.

Each **Send** passes the current order and its follow-ups to the selected model for structured intent extraction. You can start before connecting a wallet. If a term is missing, Bartender asks for it in the same conversation. For example, when asked for the minimum output, reply with `0.4` to set a 0.4 GNS minimum on Onyx.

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

Choose **Send** and answer any follow-up questions. When the terms are complete, Bartender quotes the order with a connected wallet. If you use **Connect to get a quote**, Bartender opens the quote after Adena connects. With gnokey, return to **Order** and select **Get quote** after entering your public address. Review the exact token paths, amounts, holdback, wallet addresses, expiry, realm, and estimated fee. With Adena, use **Sign transaction in Adena** to open the wallet prompt. With gnokey, choose **Download unsigned transaction** to download the unsigned transaction, then sign and broadcast the downloaded file. Use the current account number and sequence from the query. Each fresh account starts with sequence zero.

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

### See what you can do with the remainder

In a swap-and-send order, ask “What can I do with the rest?” or select **Remainder options** on the review screen. Bartender subtracts the recipient’s rounded-down payment from the live quote in integer base units. It simulates the eligible full orders and shows the network fee separately from the storage deposit. **Keep the GNS** leaves the remainder available to spend. **Stake with GnoSwap** needs at least 1 GNS and the entire remainder must be a whole number of GNS. The signer gets non-transferable xGNS and can claim their GNS after undelegating and waiting through the seven-day lockup. [GnoSwap xGNS terms](https://docs.gnoswap.io/gnoswap-token/xgns)

Selecting an option replaces the previous review. Bartender gets a fresh quote and simulates the selected order before opening approval. If the remainder changes and staking becomes unavailable, Bartender shows the new amount and returns to the options. The input and payment percentage remain as entered.

After a **Keep** settlement, expand its **Chalkboard** receipt and choose **Stake the GNS from this receipt** if the actual payout was a whole GNS amount. Bartender reads the original on-chain receipt, checks the same wallet’s current liquid GNS balance, and opens a separate stake-only review. Adena asks for a new approval. The new transaction contains only GNS approval and delegation. The original receipt remains a record of what the signer received at settlement.

On December 6, 2026, live Onyx verification found a **1.914171 GNS** fractional remainder, an eligible **1 GNS** remainder, and a refreshed **0.999942 GNS** remainder that made the earlier staking selection unavailable. In Chrome, **Keep the GNS** used a fresh review and settled with Adena. It swapped **0.261159 test GNOT** for **1.110987 GNS**, paid **0.110987 GNS**, and kept **1 GNS**. The source receipt was `0bd471cf1eb34e61be01317d6df9d66b` in block `1667987`. [Confirmed Keep transaction](https://rpc.onyx.testnets.gno.land/tx?hash=0x5CE610BA06A18BE3A840E16DAA2B6C5FFDBF29F6D23F7887BB0D0E1256C5E2C8)

From that Chalkboard receipt, Bartender verified the signer’s live **1.723270 GNS** balance, then simulated and reviewed a **1 GNS → 1 xGNS** stake. Adena confirmed it in a separate transaction in block `1668063`. The actual network fee was **0.065532 test GNOT** and the net storage deposit was **0.4558 test GNOT**. The signer’s liquid GNS fell to **0.723270** and their xGNS increased from **1** to **2**. The Chalkboard kept both entries and linked the stake to the original order ID. On another request from the same receipt, Bartender rejected the stake because the live GNS balance was too low. [Confirmed stake-only transaction](https://rpc.onyx.testnets.gno.land/tx?hash=0x1BF87F244649FD3F175CC5872D8AEDD0D796F64BFC494CBC87B41A2DAC51FE93)

### Swap, send, and stake

Bartender can draft a plan with three actions. **Swap** produces the actual GNS output, **Send** uses that output to calculate the recipient’s share, and **Stake** uses the remainder for the signer. GnoSwap requires a positive whole number of GNS and mints an equal amount of xGNS to the caller. Bartender rejects fractional remainders and aborts the entire batch if the amount changes between review and execution. The signer has to make the last call directly through Adena so the position belongs to their wallet.

Run with Ollama, the built Web interface, and `gnokey` on `PATH` (or set `GNOKEY`). Bartender checks both deployed realms’ source and simulates the unsigned batch before showing the staking review. Adena handles signing.

```sh
BARTENDER_CHAIN=onyx-1 \
  BARTENDER_REALM=gno.land/r/g140slt64r9dwj8v847czzwevp6qnnsulyjscwj2/intent \
  BARTENDER_STAKE_REALM=gno.land/r/g1xmueyddxamdlfkhjhdrjlh3g88lfdk8nk740pc/stake_guard \
  cargo run --locked --bin bartender
```

The confirmed order was “Swap 0.261231 testnet GNOT for GNS. Send 10.02% of the actual output to this wallet. Minimum output: 1.111 GNS. Stake the remainder for me.” Reply with a distinct Gno recipient address, connect a funded Onyx wallet, and review the swap, payment, stake, and fees. Approve the batch once in Adena. Open the **Chalkboard** after settlement to see the position. Amounts and deposits change with pool and wallet state. If the quoted remainder is fractional, adjust the input or percentage and request a fresh quote.

#### Confirmed guarded staking transaction

On December 6, 2026, build [`5806a7a`](https://github.com/ola-893/bartender/commit/5806a7a2a585efaa67d7eb1219fa6b00ef4a8f2e) used local Ollama (`qwen2.5:1.5b`) to interpret the order and its bare-address reply in Chrome. Bartender simulated the full guarded batch, Adena signed and broadcast it after review, and Bartender displayed **Tab settled**. The **Chalkboard** showed the swap, payment, and staking position.

| Onyx result | Value |
| --- | --- |
| Guard deployment | [Public staking guard](https://onyx.testnets.gno.land/r/g1xmueyddxamdlfkhjhdrjlh3g88lfdk8nk740pc/stake_guard) · [block 1667500](https://rpc.onyx.testnets.gno.land/tx?hash=0xE9E3577FA9C8EB04B2D7AD1424CD31F7CA848EB819370886476A053187AFD891) |
| Settlement | [Onyx transaction](https://rpc.onyx.testnets.gno.land/tx?hash=0xDE62822C4B7C77941C5672E8CD0BF51AC3FE691A97AA6AC5AFC033225474D2FB) · block `1667550` |
| Receipt ID | `76a0e79463324e6c9bcc40349974cdc6` |
| Input and minimum output | 0.261231 test GNOT · 1.111 GNS |
| Actual output | 1.111357 GNS |
| Paid to `g1qqarrvq4jfs6y7ml3dalmcctkqq3suzppxapre` | 0.111357 GNS |
| Staked for `g1xmueyddxamdlfkhjhdrjlh3g88lfdk8nk740pc` | 1 GNS → 1 xGNS |
| Gas used and fee | 177,030,578 gas · 0.194734 test GNOT |
| Net storage deposit | 2.6001 test GNOT |

The recipient’s GNS balance went from 0.212728 to 0.324085. The signer’s xGNS balance went from 0 to 1. The realm receipt and the transaction’s transfer, guard, and delegation events matched both changes. Signed local chain tests show that a changed remainder or a failure in the final staking action rolls back the swap, transfer, allowances, and receipt.

To deploy your own guard, copy `gno/stake_guard` to a temporary directory. In the copy, set the module path in `gnomod.toml` to `gno.land/r/YOUR_DEPLOYER_ADDRESS/stake_guard` and replace the `gno.land/r/bartender/intent` import in `stake_guard.gno` with your exact `BARTENDER_REALM` path. Leave the rest of the source intact. Publish on `onyx-1` with `gnokey maketx addpkg` or the Gno Playground, then set `BARTENDER_STAKE_REALM` to your guard path.

### Confirmed browser settlement from a clean checkout

On December 6, 2026, a fresh clone at [`88e8d79`](https://github.com/ola-893/bartender/commit/88e8d7977450ff6935abb0ada76043efab5af3ff) built and launched with the commands below. In Chrome, **Small barter** filled the order, local Ollama (`qwen2.5:1.5b`) asked for the recipient, and a reply prefixed with `Recipient:` completed the draft. Adena 1.23.1 signed and broadcast after review. Bartender showed **Tab settled**, and the matching receipt opened in the **Chalkboard**.

| Onyx result | Value |
| --- | --- |
| Realm | [Public Bartender realm](https://onyx.testnets.gno.land/r/g140slt64r9dwj8v847czzwevp6qnnsulyjscwj2/intent) |
| Transaction | [`3349FCE23FA4C0A553EEC4D72789538835B5736E844BA3763315F15CE1A597E4`](https://rpc.onyx.testnets.gno.land/tx?hash=0x3349FCE23FA4C0A553EEC4D72789538835B5736E844BA3763315F15CE1A597E4) |
| Block and receipt ID | `1666327` · `b327d2aa83124ede8197c6865da7ec71` |
| Input and minimum output | 0.1 test GNOT · 0.24 GNS |
| Actual output | 0.425448 GNS |
| Sent to `g1qqarrvq4jfs6y7ml3dalmcctkqq3suzppxapre` | 0.042544 GNS (10%, rounded down) |
| Kept by `g1xmueyddxamdlfkhjhdrjlh3g88lfdk8nk740pc` | 0.382904 GNS |
| Gas used and fee | 141,253,751 gas · 0.155379 test GNOT |

The recipient’s balance went from 0.170184 to 0.212728 GNS. The signer’s balance went from 0.340366 to 0.723270 GNS. Both increases matched the realm receipt and the transaction’s GNS transfer events.

### Confirmed browser swap and split

On December 6, 2026, local Ollama (`qwen2.5:1.5b`) interpreted the order in Chrome. Bartender showed the quote and reviewed terms, then opened Adena 1.23.1 to sign and broadcast the batch on `onyx-1`. Bartender displayed **Tab settled** after reading the realm receipt.

| Onyx result | Value |
| --- | --- |
| Realm | [Public Bartender realm](https://onyx.testnets.gno.land/r/g140slt64r9dwj8v847czzwevp6qnnsulyjscwj2/intent) |
| Transaction | [`8E7E7629253CBC4D6E3F0BB208708F03DF62D54203AD5FA581F149318E1C2F64`](https://rpc.onyx.testnets.gno.land/tx?hash=0x8E7E7629253CBC4D6E3F0BB208708F03DF62D54203AD5FA581F149318E1C2F64) |
| Block and receipt ID | `1661039` · `5496c9f009af4d0c890839fa363a5317` |
| Input and minimum output | 0.1 test GNOT · 0.4 GNS |
| Actual output | 0.425457 GNS |
| Sent to `g1qqarrvq4jfs6y7ml3dalmcctkqq3suzppxapre` | 0.085091 GNS |
| Kept by `g1xmueyddxamdlfkhjhdrjlh3g88lfdk8nk740pc` | 0.340366 GNS |
| Gas used and fee | 140,336,792 gas · 0.154371 test GNOT |
| Net storage deposit | 0.2969 test GNOT |

The recipient’s balance went from 0.085093 to 0.170184 GNS. The signer’s balance went from 0 to 0.340366 GNS. Both increases matched the receipt and the token transfer events. The signer kept the rounding remainder.

### Earlier gnokey swap and split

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

From your Bartender checkout, run the following with Ollama running and `qwen2.5:1.5b` installed. You can use the public realm with your own funded Onyx wallet and a distinct recipient.

```sh
wasm-pack build --release --no-opt --target web --out-dir platforms/web/pkg
BARTENDER_CHAIN=onyx-1 \
  BARTENDER_REALM=gno.land/r/g140slt64r9dwj8v847czzwevp6qnnsulyjscwj2/intent \
  BARTENDER_FEE_ESTIMATE_UGNOT=180000 \
  cargo run --locked --bin bartender
```

1. In Adena, unlock a funded test wallet, open **Settings → Change Network**, and enable **Testnet Mode**. Select **Onyx** and check the chain ID `onyx-1`. [Adena network settings](https://docs.adena.app/user-guide/sidebar-menu/settings/change-network)
2. Open **Cellar** and select **Connect Adena**. Approve the site connection if Adena asks, then go back to **Order**. [Open Bartender](http://127.0.0.1:8787)
3. Choose **Small barter** and select **Send**. When Bartender asks for the recipient, reply with a distinct Gno address. On commit `88e8d79`, prefix the address with `Recipient:` if the model asks again.
4. Review the signer, recipient, minimum output, split, expiry, and estimated fee. Select **Sign transaction in Adena**, review the wallet’s fee and storage deposit, and approve before the order expires.
5. Close Adena’s result window and wait for **Tab settled**. If the receipt is still pending, select **Check settlement**. Open **Chalkboard** and expand the receipt to see the order ID and both payouts.

Read the confirmed browser receipt directly from Onyx.

```sh
gnokey query vm/qeval -remote https://rpc.onyx.testnets.gno.land:443 -data \
  'gno.land/r/g140slt64r9dwj8v847czzwevp6qnnsulyjscwj2/intent.Receipt("g1xmueyddxamdlfkhjhdrjlh3g88lfdk8nk740pc","b327d2aa83124ede8197c6865da7ec71")'
```

#### Use gnokey to sign

In **Cellar**, select **Use gnokey instead** and enter your Onyx address. Return to **Order**, use the same starter prompt, and select **Download unsigned transaction** after reviewing the quote. Query the account number and sequence, then sign, simulate, and broadcast the exported batch before it expires.

```sh
gnokey query "auth/accounts/YOUR_SIGNER_ADDRESS" -remote https://rpc.onyx.testnets.gno.land:443
gnokey sign -chainid onyx-1 -account-number ACCOUNT_NUMBER -account-sequence SEQUENCE \
  -tx-path /path/to/bartender-NONCE.json YOUR_TESTNET_KEY
gnokey broadcast -dry-run -remote https://rpc.onyx.testnets.gno.land:443 /path/to/bartender-NONCE.json
gnokey broadcast -remote https://rpc.onyx.testnets.gno.land:443 /path/to/bartender-NONCE.json
```

Select **Check settlement** in Bartender to read the matching receipt.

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

Set `GNODEV` and `GNOKEY` if the binaries are outside `PATH`. If you downloaded the standalone `gnodev` binary, also set `GNOROOT` to the matching Gno v1.8.1 source directory containing `gnovm/stdlibs`. The signed settlement test creates its own disposable wallet and loopback node. It checks exact payouts and remainder, caller and allowance checks, minimum output, expiry, duplicate execution, and rollback after the first split payment. The live quote check uses public Onyx RPC and has no wallet side effects.

See [architecture and verification](docs/architecture.md) for the Worka trace, execution details, and public testnet qualification status.
