# Request to All in Bits

**Subject**

Fresh GNOT IBC v2 testnet route between Onyx and AtomOne

Hi All in Bits team,

I’m building Bartender, a Gno testnet agent that lets users review and sign a GNOT transfer to an AtomOne address. Could we coordinate a fresh IBC v2 route between Gno's `onyx-1` and `atomone-testnet-1`?

I verified the historical `test-13` route from Gno client `07-tendermint-2` to AtomOne client `10-gno-8`. It carried GNOT, but `test-13` is retired and AtomOne reports its client expired. Onyx currently reports the core and transfer realms absent. [Historical GNOT receipt](https://atomone-testnet-1-rpc.allinbits.services/tx?hash=0x8905BD227779CB3531AA63CE0B57ABA99096785F2CBCA43F026A46E4FCF4A5A4) · [Client status](https://atomone-testnet-rest.stakerhouse.com/ibc/core/client/v1/client_status/10-gno-8)

Could you help with three steps?

1. Deploy the current compatible All in Bits IBC package set under `gno.land/r/aib/ibc` on `onyx-1`, including `core` and `apps/transfer`, and coordinate package approval so Onyx reports both realms live. Please share the revision, deployment and approval transactions, and callable transfer path.
2. Create and mutually register fresh IBC v2 clients for `onyx-1` and `atomone-testnet-1`. Please share the assigned client ID on each chain, registration transactions, initial heights, and trusting periods.
3. Identify who will operate the relayer, which public Onyx address will be authorized for `MsgRun`, and who will keep both clients updated and relay packets, acknowledgements, and timeouts. Please share the RPC and transaction indexer endpoints you recommend for verifying settlement.

Once the route is live, I can prepare a tiny test-GNOT send and share the source transaction, packet sequence, AtomOne acknowledgement, and recipient voucher credit. This request is for testnet only.

Thanks,

Ola
