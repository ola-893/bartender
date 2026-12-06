// Local fixture. Never deploy this module to a public network.
package staker

import (
	"chain/runtime"
	"gno.land/r/gnoswap/gns"
)

var balances = make(map[address]int64)

func Delegate(cur realm, to address, amount int64, referrer string) int64 {
	runtime.AssertOriginCall()
	if runtime.ChainID() != "bartender-local" {
		panic("local fixture only")
	}
	from := cur.Previous().Address()
	if from != to || referrer != "" || amount < 1000000 || amount%1000000 != 0 {
		panic("invalid fixture delegation")
	}
	gns.TransferFrom(cross(cur), from, cur.Address(), amount)
	balances[from] += amount
	return amount
}

func BalanceOf(owner address) int64 {
	return balances[owner]
}
