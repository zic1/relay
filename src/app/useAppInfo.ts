import { useEffect, useState } from "react";
import type { IpcError } from "@/core/ipc/errors";
import { type AppInfo, ipc } from "@/core/ipc/client";

export type AppInfoState =
  | { status: "loading" }
  | { status: "ready"; info: AppInfo }
  | { status: "error"; error: IpcError };

export function useAppInfo(): AppInfoState {
  const [state, setState] = useState<AppInfoState>({ status: "loading" });
  useEffect(() => {
    let cancelled = false;
    ipc
      .appInfo()
      .then((info) => !cancelled && setState({ status: "ready", info }))
      .catch((error: IpcError) => !cancelled && setState({ status: "error", error }));
    return () => {
      cancelled = true;
    };
  }, []);
  return state;
}
