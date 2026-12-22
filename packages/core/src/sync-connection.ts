// The connection of one synced document: one value and the one function that
// moves it. Whether the app listens to remote edits is not a phase, since local
// edits are sent either way.

import type { SheetwriteError } from "./errors.js";

/**
 * The connection as `SyncCoordinator` reports it. Local edits are sent unless
 * it is `"offline"` (set by your app) or `"destroyed"`. `"error"` means remote
 * edits stopped arriving: call `subscribe` again. It ends then, or when the
 * next remote edit is applied.
 */
export type SyncConnectionState = "offline" | "connecting" | "online" | "error" | "destroyed";

export type SyncConnection =
  /** `failure` waits here so that coming back online cannot hide a broken subscription. */
  | { readonly phase: "offline"; readonly failure: SheetwriteError | null }
  | { readonly phase: "error"; readonly failure: SheetwriteError }
  | { readonly phase: Exclude<SyncConnectionState, "offline" | "error"> };

export type SyncConnectionEvent =
  | { readonly type: "network-lost" }
  | { readonly type: "network-back" }
  | { readonly type: "subscribing" }
  | { readonly type: "subscribed" }
  | { readonly type: "unsubscribed" }
  | { readonly type: "remote-failed"; readonly failure: SheetwriteError }
  | { readonly type: "remote-applied" }
  | { readonly type: "destroyed" };

/** Returns `connection` itself when `event` changes nothing. */
export function stepConnection(
  connection: SyncConnection,
  event: SyncConnectionEvent,
): SyncConnection {
  if (connection.phase === "destroyed") return connection;
  const offline = connection.phase === "offline";
  switch (event.type) {
    case "network-lost":
      return offline ? connection : { phase: "offline", failure: connectionFailure(connection) };
    case "network-back":
      if (!offline) return connection;
      return connection.failure === null
        ? { phase: "online" }
        : { phase: "error", failure: connection.failure };
    case "subscribing":
      return offline ? without_failure(connection) : { phase: "connecting" };
    case "subscribed":
      return connection.phase === "connecting" ? { phase: "online" } : connection;
    case "unsubscribed":
    case "remote-applied":
      return without_failure(connection);
    case "remote-failed":
      return { phase: offline ? "offline" : "error", failure: event.failure };
    case "destroyed":
      return { phase: "destroyed" };
  }
}

function without_failure(connection: SyncConnection): SyncConnection {
  if (connectionFailure(connection) === null) return connection;
  return connection.phase === "offline" ? { phase: "offline", failure: null } : { phase: "online" };
}

export function connectionFailure(connection: SyncConnection): SheetwriteError | null {
  return "failure" in connection ? connection.failure : null;
}

export function sendsLocalEdits(connection: SyncConnection): boolean {
  return connection.phase !== "offline" && connection.phase !== "destroyed";
}
