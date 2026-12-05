// Local fixture for the deployed GnoSwap ABI. Never deploy publicly.
package router

import (
	"chain"
	"chain/runtime"
	"errors"
	"strconv"
	"time"

	"gno.land/r/gnoland/wugnot"
	"gno.land/r/gnoswap/gns"
)

const routeKey = "gno.land/r/gnoland/wugnot.wugnot:gno.land/r/gnoswap/gns.GNS:3000"

func DrySwapRoute(input, output, amount, swapType, route, weights, min string) (string, string, error) {
	exact, err := strconv.ParseInt(amount, 10, 64)
	if err != nil || exact < 1000 || exact > 100_000_000_000 || swapType != "EXACT_IN" ||
		weights != "100" || route != routeKey || input+":"+output+":3000" != route {
		return "", "", errors.New("fixture route or liquidity unavailable")
	}
	return amount, strconv.FormatInt(exact*3+3, 10), nil
}

func ExactInSingleSwapRoute(cur realm, input, output, amount, route, min, priceLimit string, deadline int64, referrer string) (string, string) {
	if runtime.ChainID() != "bartender-local" {
		panic("local fixture only")
	}
	if deadline <= time.Now().Unix() || priceLimit != "0" || referrer != "" {
		panic("invalid fixture swap terms")
	}
	used, reported, err := DrySwapRoute(input, output, amount, "EXACT_IN", route, "100", min)
	if err != nil {
		panic(err)
	}
	actual, _ := strconv.ParseInt(reported, 10, 64)
	minimum, err := strconv.ParseInt(min, 10, 64)
	if err != nil || actual < minimum {
		panic("fixture minimum output not met")
	}
	exact, _ := strconv.ParseInt(used, 10, 64)
	caller := cur.Previous().Address()
	wugnot.TransferFrom(cross(cur), caller, cur.Address(), exact)
	gns.Transfer(cross(cur), caller, actual)
	chain.Emit("FixtureSwap", "input", used, "output", reported)
	return used, reported
}
