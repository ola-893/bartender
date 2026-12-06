# Architecture and verification

Bartender uses Worka's pattern of a reducer dispatching a typed async job and a result reducer applying the result. The model drafts an intent. The GnoSwap pack resolves it against one configured market, queries the router's exact-input quote, and prepares a review. Clicking the review action is the only way to request Adena signing or export the same transaction to gnokey. Confirmation reads a committed realm receipt.

## Worka reference

I traced the published Visual App tool path on the `web` branch at [`7e2df150`](https://github.com/worka-ai/worka/tree/7e2df15027eead5fa5ad516d22598f390295c09e).

1. An A2UI interaction resolves a named, typed tool invocation. The shell puts the UI into a pending state and dispatches the job. [Interaction and reducer](https://github.com/worka-ai/worka/blob/7e2df15027eead5fa5ad516d22598f390295c09e/crates/worka-ui/src/lib.rs#L842), [host function binding](https://github.com/worka-ai/worka/blob/7e2df15027eead5fa5ad516d22598f390295c09e/crates/worka-ui/src/screens/authenticated/visual_app.rs#L141)
2. The UI client sends the protobuf request. The published runtime resolves the app and tool binding, authorizes it, and calls the installed pack runtime. [UI client](https://github.com/worka-ai/worka/blob/7e2df15027eead5fa5ad516d22598f390295c09e/crates/worka-ui-client/src/visual_app.rs#L248), [server tool execution](https://github.com/worka-ai/worka/blob/7e2df15027eead5fa5ad516d22598f390295c09e/crates/worka-api/src/server/grpc/studio/visual_app.rs#L497)
3. Result reducers clear pending state and apply the successful result or error to the rendered surface. [Result reducers](https://github.com/worka-ai/worka/blob/7e2df15027eead5fa5ad516d22598f390295c09e/crates/worka-ui/src/lib.rs#L389)

Bartender adapts the small `UpdateHomePrompt` reducer and independently implements typed request and result contracts, explicit states, and the tool boundary. See [NOTICE](../NOTICE) for provenance and licensing. The browser talks to its own loopback Rust process. The inference adapter has access to a chat endpoint. The pack has read-only RPC methods for market quotes and receipts. The wallet adapter receives a typed, reviewed intent. Bartender builds without Worka, Copernica, or Keldra.

## One signed transaction

The GnoSwap v2 router rejects native coins attached to a swap. The deployed wrapped-GNOT realm requires that its deposit be called directly by the signer. This is implemented as three wallet messages in the same transaction.

1. The signer deposits the exact input amount into the canonical wrapping realm.
2. The wallet grants Bartender exactly that many wrapped units.
3. Bartender verifies the direct caller, chain, pool, amounts, split, expiry, and nonce. It pulls the wrapped units, grants the router the exact input allowance, and calls the single-pool exact-input swap. The router transfers its net output to its immediate caller, which is Bartender. Bartender verifies the actual balance delta and both amounts reported by the router. Both allowances must end at zero. Bartender transfers the recipient share and the remaining balance to the signer, checks both credits, and records a receipt. Integer division rounds the recipient share down. The signer receives the remainder.

Any failure in the batch rolls back the token effects, including the wrap and prior transfers. The network can still charge transaction fees. The receipt key is the wallet address plus a random intent nonce. The realm refuses a second execution even if a new chain transaction uses the same nonce. The browser trusts the receipt only after checking it against the original reviewed terms. A wallet-provided hash is labeled as such.

## Composing a stake on Onyx

The supported plan adds `Stake` after `Swap` and `Send`. The send reads the actual swap output, and the stake reads the send’s remainder. The existing realm continues to settle the swap and transfer. A separate guard checks its receipt against the reviewed, whole-GNS remainder, then the same wallet transaction approves that amount and calls GnoSwap’s `Delegate` directly. The guard checks that the signer’s existing allowance is zero before authorizing the approval step.

GnoSwap uses the immediate caller’s address for the stake and xGNS credit. Its `to` parameter controls voting delegation. The direct signer messages preserve ownership and allow the existing swap realm to stay deployed unchanged. A moved quote or failed delegation aborts the complete batch.

The server simulates the exact batch before opening review and requires the confirmed transaction to contain the swap receipt event, its matching guard event, the xGNS mint to the signer, and the signer’s self-delegation. The Chalkboard stores the resulting position alongside the original swap and recipient payment. See [Onyx setup and qualification](../README.md#swap-send-and-stake).

The first release supports one market per configured network, one recipient, and one input. The user explicitly sets the minimum total output and a digit-based split percentage. Expiry defaults to five minutes and is bounded again on-chain. Wallet approval is always required. The router is an upgradeable public dependency.

## Verified paths

- Onyx RPC reported chain `onyx-1`. The deployed router and token sources confirmed the origin-only wrapping call, caller-based payout, and allowance-backed transfer. The GNS/wrapped-GNOT 3000 pool reported active liquidity of 18,776,101,998 and balances of 1,214,032,524 wrapped units and 5,292,396,022 GNS base units. Its dry swap used all 10,000,000 input units and returned 42,500,497 GNS base units at the time of the check.
- The browser used local Ollama `qwen2.5:1.5b` to interpret the sample, produced a 30.000003 Token X review, and downloaded the reviewed transaction. Gnokey signed that exact file and broadcast it to the loopback chain. The same browser session showed the matching confirmed receipt. The local transaction hash was `ZAgDlOvGQa5yu+T/ijxuJmRpKAsFh2ip9gslzRN6rEs=` on `gno.land/r/bartender/intent`. Desktop and narrow mobile layouts were exercised with Fission LiveTest. [Adena signed and broadcast a separate Onyx transaction in Chrome](../README.md#confirmed-browser-swap-and-split).
- Signed local chain tests checked the payouts, minimum, expiry, replay, caller identity, exact allowance, and atomic rollback when the second split transfer fails. The local chain uses ABI-compatible token and router fixtures and the production Bartender realm.
- The Onyx wallet received 100 test GNOT from the official faucet. The realm was uploaded at `gno.land/r/g140slt64r9dwj8v847czzwevp6qnnsulyjscwj2/intent` in block 1654219 (deployment hash `+wm03ZSiVio35UUZIAjDBYErkYtxX9pfMW1oNxiBHT8=`). The live router needed about 145 million gas for the complete wrap, approval, swap, and split. The gnokey export now carries the gas limit from the review and defaults to 180 million on Onyx. The subsequent UI-exported swap confirmed in block 1654283. See [the Onyx receipt](../README.md#earlier-gnokey-swap-and-split) and [reproduction steps](../README.md#reproduce-on-onyx).

References: [Gno networks](https://docs.gno.land/resources/gnoland-networks/), [Gno deployment](https://docs.gno.land/builders/getting-started/), [Gno realm identity](https://docs.gno.land/resources/gno-interrealm-v2/), [GnoSwap contracts](https://docs.gnoswap.io/contracts/overview), [GnoSwap source](https://github.com/gnoswap-labs/gnoswap), [Adena signing](https://docs.adena.app/integrations/transactions/sign-and-send-a-transaction), and [Ollama structured outputs](https://ollama.com/blog/structured-outputs).
