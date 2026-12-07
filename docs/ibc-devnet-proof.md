# Gno to AtomOne IBC v2 proof

December 6, 2026. Two controlled chains on loopback. All amounts below are
test GNOT.

| Chain | Chain ID | IBC v2 client |
| --- | --- | --- |
| Gno | `dev` | `07-tendermint-1` |
| AtomOne | `ibctest-1` | `10-gno-0` |

Both clients were active and mutually registered. The source executed the
All in Bits `gno.land/r/aib/ibc/apps/transfer` realm. The AtomOne Gno light
client verified the Gno packet proof. Gno verified the acknowledgement back
against the AtomOne client.

## Relayer restart

The relay loop ran with a persistent database and shut down on SIGTERM.
While it was stopped, a direct `Transfer` call attached **42 µGNOT** to the
realm and committed at Gno height **103**. A new relayer process opened
the same database after that commit and forwarded packet **1**.

| Evidence | ID or value |
| --- | --- |
| Gno source transaction | `FA764ED3A5027F02BBE4EA988A031134B268A5C71F4512EEC00282CB3C62082B` |
| Sender | `g19rl4cm2hmr8afy4kldpxz3fka4jguq0a0u3773` |
| AtomOne recipient | `atone19rl4cm2hmr8afy4kldpxz3fka4jguq0ajq36fd` |
| Packet | `07-tendermint-1 → 10-gno-0 / 1` |
| AtomOne receive and write-ack transaction, height 72 | `72EDAB4633932D1F2E97D1D608A8F53ED07A06335EEC9D47B21F2414829C2163` |
| ICS-20 application acknowledgement | `{"result":"AQ=="}` |
| Gno acknowledge transaction, height 135 | `74A0A6C40997A5BEDAC1AEDDE459E8B946744F234F7EC2E1E06E174609F6720C` |
| AtomOne voucher denomination | `ibc/C12F7F6F108CF04E62D18CE0A9804A8CB4FEB60705F6B825343B494F4F056AF4` |
| Recipient bank balance, before → after | **0 → 42** voucher units |

The source call used a 1 GNOT network fee and reported a separate 3.1563
GNOT storage deposit.

## Timeout and refund

A second source call sent **17 µGNOT** as packet **2** while the relayer was
stopped. The relayer resumed after the packet deadline. The AtomOne voucher
balance gained no units from packet 2. The Gno timeout transaction proves
non-receipt and records the transfer realm refunding 17 µGNOT to the
original sender.

| Evidence | ID |
| --- | --- |
| Gno source transaction, height 184 | `33794DF41CDDA03FBBC2D196A5AF67B82303E1680E8461F2A60996450BEC7580` |
| Gno timeout and refund, height 203 | `A355F99E83099CA298647FB1E3E9179DBBB42813505DB7B273A07913B2912D32` |

Bartender's tracker returned `Arrived` for packet 1 and `Refunded`
with a confirmed timeout for packet 2. It matches the destination
acknowledgement against the encoded packet and checks the exact voucher
credit to the reviewed recipient in the same AtomOne message.

## Bartender browser run

In Chrome, Bartender prepared **0.000021 test GNOT** for the same
recipient and displayed both chain IDs, a **1 GNOT source fee**, and an
estimated **0.5343 GNOT storage deposit**. The unsigned transaction came
from the review screen and was signed and broadcast with the isolated
devnet `gnokey` wallet. This run used the CLI export path.

With the relayer stopped, the Chalkboard showed packet **3** as **Sent ·
waiting for AtomOne**. Reloading Chrome retained the source hash and packet
ID. After the relayer restarted, the Chalkboard changed to **Arrived** and
displayed the AtomOne transaction and voucher denomination. A separate
AtomOne bank query measured the recipient balance increasing from **42 to
63** voucher units.

| Evidence | ID |
| --- | --- |
| Gno source transaction, height 1094 | `84AD1B0E409C337EE7E3572C4547E1F3ECCADF2B8EB6C30A17FD706BD99269A2` |
| AtomOne receive and write-ack, height 1176 | `24F6548B1009691C1DB1C0357B7DBA6865FA3BA2489A213F714D18AF0E074B98` |
| Gno acknowledgement, height 1177 | `4901D1D2FB99DD0CB9AF9107EC6BB5BAAD278F99A3037CCEEBFC56CDC53F9C4D` |

## Multi-chain build replay

On December 7, 2026, the build containing the native Onyx and Solana
Devnet adapters repeated the bridge order in Chrome. The reviewed
transfer sent **13 µGNOT** with a **1 GNOT source network fee** and a
separate **0.5343 GNOT storage deposit**. Signing used the reviewed
`gnokey` export. The relayer was paused during the source transaction.
The Chalkboard restored **Sent · waiting for AtomOne** after reload and
changed to **Arrived** after relay resumed. The destination transaction
credited **13** voucher units, and an independent bank query measured
**63 → 76**.

| Evidence | ID or value |
| --- | --- |
| Gno source transaction, height 30190 | `AC0CEDB644FB02E71DFF44925044562C401CA974860A47EC965928949A352031` |
| Packet | `07-tendermint-1 → 10-gno-0 / 4` |
| AtomOne receive and write-ack, height 32191 | `012FEE05C5C0D09F8811A7B212B9E522B336850239C2C54FBBA6EDEAE3BD8549` |
| ICS-20 application acknowledgement | `{"result":"AQ=="}` |
| Gno acknowledgement, height 30249 | `60417483707680AC0F7143B64A50E332B844790B93D6164A5991F51E69800D9E` |

## Reproduce

Start the [upstream Gno and AtomOne e2e chains](https://github.com/allinbits/ibc-v2-ts-relayer/blob/98000f90dbf82b8c369c2364841cd06f79469517/.github/workflows/e2e.yml),
with the source RPC on port 46657, Gno indexer on 8546, AtomOne RPC on
56657, and AtomOne's REST API enabled on 3317. Use separate funded devnet
signers for relaying and transfers, or serialize all transactions if they
share a signer. On a fresh pair, verify the assigned IDs before using
`config/ibc-devnet.json`.

The recorded run built natively because the registry serving the upstream
images required authentication. It used Gno at `053c6c2a7771`, All in Bits
realms at `60d6e5f6fef1755e22e3b671749a0c76b0f8f68e`, AtomOne at
`3063e664eda91d4335bf5f67fd479a9ca18b163c`, Gno indexer at
`085228830cd5feda125e924720e3c0dfaeaf1663`, and the relayer at
`98000f90dbf82b8c369c2364841cd06f79469517`. It used the upstream genesis
realm list and the AtomOne `uphoton` fee configuration. The native devnet
relayer accepted the disposable test mnemonic via a process-local adapter
in its scratch checkout. That kept the devnet proof out of the desktop
keychain. Its client, proof, packet, database and restart logic came from
upstream.

For either setup, run the upstream `add-path` with `--ibcv 2`,
`-s ibctest-1 -d dev --dt gno` and the source and destination RPCs and
Gno indexer listed above. Start `relay` with a persistent `DB_FILE`,
stop the loop, broadcast a native GNOT transfer, then restart `relay`
with the same database file. Query AtomOne's bank balance before and after
and match the exact packet and sequence in its `write_acknowledgement`
event and Gno's `acknowledge_packet` event.

For Bartender, build the Web frontend and start the local server.

```sh
wasm-pack build --release --no-opt --target web --out-dir platforms/web/pkg
GNOKEY=/path/to/gnokey BARTENDER_IBC_ROUTE=config/ibc-devnet.json \
  cargo run --locked --bin bartender
```

Enter “Send test GNOT from Gno to my AtomOne address.”
Provide the amount, AtomOne address and Gno signing address. Review and use
Adena on the configured source chain or download the reviewed transaction
for `gnokey sign` and `gnokey broadcast`. For CLI signing, use the current
account number and sequence for `dev` and paste the source hash into
Bartender. The Chalkboard saves it and resumes its checks after reload.

The public pair is `onyx-1` ↔ `atomone-testnet-1`. There is no verified
public client pair to configure. See [current qualification](onyx-atomone-qualification.md)
and the [request to All in Bits](all-in-bits-onyx-request.md).
