# GNOT transfer to AtomOne testnet

Checked December 6, 2026. Bartender checkout `main` at `9419cc1`.

## Existing IBC v2 route

| Chain | Local client | Registered peer | Status at check |
| --- | --- | --- | --- |
| AtomOne `atomone-testnet-1` | `10-gno-8` | `07-tendermint-2` on Gno `test-13` | `Expired` |
| Gno `test-13` | `07-tendermint-2` | `10-gno-8` on `atomone-testnet-1` | Historical registration verified. Live status unavailable on the retired chain. |

AtomOne's IBC v2 counterparty registration stores the two proof prefix
segments `main` and `/pv/vm:gno.land/r/aib/ibc/core:`. Its last trusted
consensus state for `test-13` was at height `13-135876`, timestamped June 11,
2026 at 11:52:44 UTC. The 16-hour trusting period elapsed on June 12 at
03:52:44 UTC. The client state reports `allow_update_after_expiry: false`.
[Client state](https://atomone-testnet-rest.stakerhouse.com/ibc/core/client/v1/client_states/10-gno-8) ·
[Client status](https://atomone-testnet-rest.stakerhouse.com/ibc/core/client/v1/client_status/10-gno-8) ·
[Consensus state](https://atomone-testnet-rest.stakerhouse.com/ibc/core/client/v1/consensus_states/10-gno-8/revision/13/height/135876) ·
[IBC v2 counterparty query](https://atomone-testnet-1-rpc.allinbits.services/abci_query?path=%22%2Fibc.core.client.v2.Query%2FCounterpartyInfo%22&data=0x0a0831302d676e6f2d38)

Gno's `test-13` archive records submissions for `gno.land/r/aib/ibc/core`
and `gno.land/r/aib/ibc/apps/transfer` at lines 25 and 26 of the
`0000001-0100000` export. Lines 7, 32 and 34 of the `0100001-0200000`
export record the reciprocal registration, a `42ugnot` transfer, and the
sequence 2 acknowledgement submitted back to Gno. AtomOne transaction
`8905BD227779CB3531AA63CE0B57ABA99096785F2CBCA43F026A46E4FCF4A5A4` at
height `7505654` succeeded, wrote the success acknowledgement for sequence
2 and credited 42 units of the GNOT voucher with trace
`transfer/10-gno-8/ugnot`. This proves historical relay and destination
credit. The current AtomOne client cannot verify new packets over that
route. Gno lists `test-13` as archived and the tested `test-13` RPC host
did not resolve.
[Historical Gno exports](https://github.com/gnolang/tx-exports/tree/06fbd252f331a0dbf91799d68fff662210dc4992/test13.gno.land) ·
[AtomOne receive and acknowledgement](https://atomone-testnet-1-rpc.allinbits.services/tx?hash=0x8905BD227779CB3531AA63CE0B57ABA99096785F2CBCA43F026A46E4FCF4A5A4) ·
[Voucher trace](https://atomone-testnet-rest.stakerhouse.com/ibc/apps/transfer/v1/denoms/C667D70490CB5A52A767BB7D1110EAD258C4F3928ABBEEAC5E3484311022E624)

## Fresh Onyx route

The live chain IDs are `onyx-1` and `atomone-testnet-1`. AtomOne's complete
client listing contained no client tracking `onyx-1`, and Onyx reported both
All in Bits realms above as `absent`. AtomOne allows `10-gno` clients and
has transfers enabled. A fresh pair has no verified client IDs yet.
[Onyx status](https://rpc.onyx.testnets.gno.land/status) ·
[AtomOne status](https://atomone-testnet-1-rpc.allinbits.services/status) ·
[AtomOne client list](https://atomone-testnet-rest.stakerhouse.com/ibc/core/client/v1/client_states?pagination.limit=150) ·
[Allowed client types](https://atomone-testnet-rest.stakerhouse.com/ibc/core/client/v1/params) ·
[Transfer parameters](https://atomone-testnet-rest.stakerhouse.com/ibc/apps/transfer/v1/params)

All in Bits supplies Onyx deployment scripts and relayer code that creates
both clients, registers their proof prefixes, and relays packets and
acknowledgements. Onyx resolves `aib` to the same public address as the
upstream deployment configuration, `g1gkqe9c90tfuk2a7f07ygs8t826aff03vxasjsl`.
The namespace holder must deploy and a package approver must activate the
realms under Onyx's observed `inert` policy. The relayer uses `MsgRun` on
Gno. The live `run_submitters` list contained only
`g1aeddlftlfk27ret5rf750d7w5dume3kcsm8r8m`, so an operator needs that
authorized signer or approval for a dedicated relayer signer. The tooling
supports bootstrapping the pair once those prerequisites are met. This
qualification did not execute that bootstrap.
[Deployment prerequisites](https://github.com/allinbits/gno-realms/blob/60d6e5f6fef1755e22e3b671749a0c76b0f8f68e/scripts/deploy.sh#L13-L35) ·
[Onyx configuration](https://github.com/allinbits/gno-realms/blob/60d6e5f6fef1755e22e3b671749a0c76b0f8f68e/scripts/env.sh#L28-L42) ·
[Relayer pairing and packet handling](https://github.com/allinbits/ibc-v2-ts-relayer/blob/98000f90dbf82b8c369c2364841cd06f79469517/src/links/v2/link.ts)

Read-only Onyx checks:

```sh
onyx_rpc=https://rpc.onyx.testnets.gno.land
gnokey query vm/qpkgmeta_json -remote "$onyx_rpc" -data gno.land/r/aib/ibc/core
gnokey query vm/qpkgmeta_json -remote "$onyx_rpc" -data gno.land/r/aib/ibc/apps/transfer
gnokey query vm/qeval -remote "$onyx_rpc" -data 'gno.land/r/sys/users.ResolveName("aib")'
gnokey query -remote "$onyx_rpc" params/vm:p:code_submission_policy
gnokey query -remote "$onyx_rpc" params/vm:p:run_submitters
```

The expired and retired route blocked simulation of a new transfer. No
wallet approval, broadcast, or Bartender UI change occurred.

Rechecked December 7, 2026. AtomOne still reports `10-gno-8` as
`Expired`. Its complete list of 18 clients contains no client tracking
`onyx-1`. Onyx still reports the core and transfer realms as `absent`.
Bartender's [controlled devnet proof](ibc-devnet-proof.md) uses a separate
client pair.
