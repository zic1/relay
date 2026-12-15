/** Mirrors `AppError` in src-tauri/src/error.rs. */
export type AppErrorKind =
  | "out-of-scope"
  | "invalid-path"
  | "protected"
  | "workspace-not-open"
  | "not-found"
  | "already-exists"
  | "conflict"
  | "invalid-command"
  | "invalid-input"
  | "credential-store"
  | "provider"
  | "io"
  | "database"
  | "internal";

export class IpcError extends Error {
  constructor(
    readonly kind: AppErrorKind | "not-in-tauri" | "unknown",
    message: string,
  ) {
    super(message);
    this.name = "IpcError";
  }
}

function isAppErrorPayload(value: unknown): value is { kind: AppErrorKind; message: string } {
  return (
    typeof value === "object" &&
    value !== null &&
    "kind" in value &&
    "message" in value &&
    typeof (value as { message: unknown }).message === "string"
  );
}

export function toIpcError(raw: unknown): IpcError {
  if (raw instanceof IpcError) return raw;
  if (isAppErrorPayload(raw)) return new IpcError(raw.kind, raw.message);
  if (typeof raw === "string") return new IpcError("unknown", raw);
  if (raw instanceof Error) return new IpcError("unknown", raw.message);
  return new IpcError("unknown", "Unexpected error");
}

export function errorMessage(err: unknown): string {
  return toIpcError(err).message;
}
