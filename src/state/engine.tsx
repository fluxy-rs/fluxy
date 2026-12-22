import {
  createContext,
  createEffect,
  onCleanup,
  onSettled,
  useContext,
  type ParentProps,
} from "solid-js";

import { setShellLabels as setShellLabelsCommand } from "../api/engine";
import { useI18n } from "../i18n";
import { createEventPipeline } from "./engine/pipeline";
import { useEngineState } from "./engine/state";
import { shellLabels } from "./shell-labels";

export type { EngineContextValue } from "./engine/context-value";
import type { EngineContextValue } from "./engine/context-value";
export type {
  EngineFailure,
  PairingChallenge,
  PairingNotice,
  ShellRequest,
} from "./engine/types";
/**
 * The transfer drop a drag carries. Re-exported here because the provider's
 * context type mentions it and callers import both from this module.
 */
export type { TransferDrop } from "./engine/transfers";

export const EngineContext = createContext<EngineContextValue>();

export function EngineProvider(props: ParentProps) {
  // Filled once the pipeline exists; the stores and commands call it lazily so
  // the construction order stays readable.
  let refreshInternal: (initial: boolean) => Promise<void> = async () => {};
  const engine = useEngineState(() => refreshInternal(false));

  const pipeline = createEventPipeline({
    desktop: engine.desktop,
    setSnapshot: engine.setSnapshot,
    setError: engine.setError,
    setLoading: engine.setLoading,
    setLastEvent: engine.setLastEvent,
    setEventCount: engine.setEventCount,
    setShellRequest: engine.setShellRequest,
    chatBuffers: engine.chatBuffers,
    transferStore: engine.transferStore,
    chatStore: engine.chatStore,
    clipboardStore: engine.clipboardStore,
    pairingStore: engine.pairingStore,
  });
  refreshInternal = pipeline.refresh;

  const { t, locale } = useI18n();

  // Native labels follow the language; the command is the side effect.
  createEffect(
    () => locale(),
    () => {
      if (!engine.desktop) return;
      void setShellLabelsCommand(shellLabels(t)).catch(() => {
        // Native labels are non-critical; the app remains usable without them.
      });
    },
  );

  onSettled(() => {
    void (async () => {
      await refreshInternal(true);
      if (!engine.desktop) {
        return;
      }
      if (engine.snapshot()) {
        await pipeline.subscribe();
      }
    })();
  });

  onCleanup(() => {
    pipeline.dispose();
    engine.clearPairingTimer();
  });

  return (
    <EngineContext
      value={{
        ...engine.accessors,
        clearShellRequest: () => engine.setShellRequest(null),
        refresh: () => refreshInternal(false),
        ...engine.commands,
      }}
    >
      {props.children}
    </EngineContext>
  );
}

export function useEngine(): EngineContextValue {
  const value = useContext(EngineContext);
  if (!value) {
    throw new Error("useEngine must be used inside EngineProvider");
  }
  return value;
}
