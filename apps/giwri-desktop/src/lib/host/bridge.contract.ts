// Compile-time assertion module for the host bridge selection contract.
//
// Named `.contract.ts`, not `.test.ts`, on purpose: nothing here runs under a
// test runner, and a `*.test.ts` glob (an IDE test explorer, a future vitest
// step) would list it as a runnable test that does nothing. vitest is
// deliberately not added for this scaffold; svelte-check (`pnpm check`) is the
// enforcement mechanism. Every assertion below is a type-only
// construct: a `satisfies` check, an exhaustiveness check over a union, or a
// call whose return type would fail to typecheck if it changed shape. None
// of it executes or asserts at runtime; a broken contract fails `pnpm
// check`, not a test run.

import type { HostBridge, SubstrateProbe } from "./bridge";
import { selectHostBridge } from "./bridge";
import { mockBridge } from "./mock";
import { tauriBridge } from "./tauri";

// Both concrete implementations must satisfy the public HostBridge shape.
mockBridge satisfies HostBridge;
tauriBridge satisfies HostBridge;

// selectHostBridge() must return exactly a HostBridge — a typed witness that
// the isTauri()-based selection in bridge.ts (the only place transport
// selection happens) still produces the documented interface.
selectHostBridge() satisfies HostBridge;

// Exhaustiveness check over the `transport` union: if a third transport is
// ever added to SubstrateProbe without updating this function, the missing
// branch fails to typecheck rather than silently falling through at
// runtime.
function assertExhaustiveTransport(
  transport: SubstrateProbe["transport"],
): string {
  switch (transport) {
    case "tauri":
      return "tauri";
    case "browser-mock":
      return "browser-mock";
    default: {
      const exhaustive: never = transport;
      return exhaustive;
    }
  }
}

// Reference the function so it is not reported as unused by lint/check.
export const _assertExhaustiveTransportWitness = assertExhaustiveTransport;
