// Local fixture. Never deploy this module to a public network.
package gns

import (
	"chain"
	"chain/runtime"
)

var balances = make(map[address]int64)
var blocked address

func init() {
	balances[chain.PackageAddress("gno.land/r/gnoswap/router")] = 1_000_000_000_000
}

func BalanceOf(owner address) int64 {
	return balances[owner]
}

func Transfer(cur realm, to address, amount int64) {
	checkLocal()
	from := cur.Previous().Address()
	if to == blocked {
		panic("fixture split transfer rejected")
	}
	if amount <= 0 || balances[from] < amount {
		panic("insufficient fixture output")
	}
	balances[from] -= amount
	balances[to] += amount
}

func BlockRecipient(cur realm, recipient address) {
	runtime.AssertOriginCall()
	checkLocal()
	blocked = recipient
}

func checkLocal() {
	if runtime.ChainID() != "bartender-local" {
		panic("local fixture only")
	}
}
