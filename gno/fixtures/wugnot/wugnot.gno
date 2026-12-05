// Local fixture. Never deploy this module to a public network.
package wugnot

import (
	"chain/runtime"
	"chain/runtime/unsafe"
)

var balances = make(map[address]int64)
var allowances = make(map[string]int64)

func BalanceOf(owner address) int64 {
	return balances[owner]
}

func Allowance(owner, spender address) int64 {
	return allowances[owner.String()+"/"+spender.String()]
}

func Deposit(cur realm) {
	runtime.AssertOriginCall()
	checkLocal()
	amount := unsafe.OriginSend().AmountOf("ugnot")
	if amount < 1000 {
		panic("fixture deposit below minimum")
	}
	balances[cur.Previous().Address()] += amount
}

func Approve(cur realm, spender address, amount int64) {
	checkLocal()
	if amount < 0 {
		panic("negative allowance")
	}
	allowances[cur.Previous().Address().String()+"/"+spender.String()] = amount
}

func TransferFrom(cur realm, from, to address, amount int64) {
	checkLocal()
	key := from.String() + "/" + cur.Previous().Address().String()
	if amount <= 0 || allowances[key] < amount || balances[from] < amount {
		panic("insufficient wrapped funds or allowance")
	}
	allowances[key] -= amount
	balances[from] -= amount
	balances[to] += amount
}

func checkLocal() {
	if runtime.ChainID() != "bartender-local" {
		panic("local fixture only")
	}
}
