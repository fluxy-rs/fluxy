import { Show, type ParentProps } from "solid-js";
import { useLocation } from "@solidjs/router";
import { TooltipProvider } from "@neut/ui/components/tooltip";
import { useEngine } from "../state/engine";
import { useI18n } from "../i18n";
import { ErrorBanner, ErrorState } from "./ErrorState";
import { LoadingState } from "./LoadingState";
import { PairingDialog } from "./PairingDialog";
import { MobileNav } from "./MobileNav";
import { Sidebar } from "./Sidebar";
import { ToastOutlet } from "../ui";
import { IncomingOfferDialog } from "./IncomingOfferDialog";
import { ReceiveDirDialog } from "./ReceiveDirDialog";
import { IncomingShareBridge } from "./IncomingShareBridge";
import { createCompact } from "../lib/viewport";
import { useShellEffects } from "./useShellEffects";

export function AppShell(props: ParentProps) {
  const engine = useEngine();
  const { t } = useI18n();
  const location = useLocation();

  /// Whether the page should be a flex column that owns the full height.
  /// A question about the window, not the platform: a car unit is Android on
  /// a 1280 px screen, and `engine.mobile()` sized its device card to content.
  const compact = createCompact();

  useShellEffects();

  return (
    <TooltipProvider delay={420} closeDelay={100}>
      <div class="grid h-dvh grid-cols-1 grid-rows-[minmax(0,1fr)_auto] overflow-hidden bg-background text-foreground md:grid-cols-[4rem_minmax(0,1fr)] md:grid-rows-1">
        <a
          class="sr-only focus:not-sr-only focus:absolute focus:top-2 focus:left-2 focus:z-50 focus:rounded-md focus:bg-primary focus:px-3 focus:py-2 focus:text-primary-foreground"
          href="#main"
          onClick={(event) => {
            event.preventDefault();
            document.getElementById("main")?.focus();
          }}
        >
          {t("nav.skip")}
        </a>
        <Sidebar />
        <div class="grid min-h-0 min-w-0 grid-rows-[minmax(0,1fr)]">
          <main
            id="main"
            class={[
              "relative min-h-0 min-w-0 overflow-y-auto p-4 max-md:p-0",
              {
                // Sections that own the full height - the conversation workspace
                // and, on a desktop, the device list - must not scroll as a whole
                // page: their columns scroll independently.
                //
                // The platform check is not `engine.desktop`: that only asks
                // whether the Tauri bridge exists, which is equally true on
                // Android. Using it here locked the phone's device page to
                // overflow:hidden, so the page could not be dragged at all.
                "flex flex-col overflow-hidden":
                  location.pathname.startsWith("/chat") ||
                  (!compact() && location.pathname.startsWith("/devices")),
              },
            ]}
            tabindex="-1"
          >
            <Show
              when={engine.snapshot()}
              fallback={
                <Show when={engine.error()} fallback={<LoadingState />}>
                  {(failure) => (
                    <ErrorState
                      failure={failure()}
                      desktop={engine.desktop}
                      onRetry={() => void engine.refresh()}
                    />
                  )}
                </Show>
              }
            >
              <Show when={engine.error()}>
                {(failure) => (
                  <ErrorBanner failure={failure()} onRetry={() => void engine.refresh()} />
                )}
              </Show>
              {props.children}
            </Show>
          </main>
        </div>
        <MobileNav />
        <PairingDialog />
        <ToastOutlet />
      </div>
      {/* Outside .fx-shell: the dialog renders a container even when closed, and
          as a grid item it claimed a whole row of the shell - 102 px of empty
          space above every page. */}
      <IncomingOfferDialog />
      <ReceiveDirDialog />
      <IncomingShareBridge />
    </TooltipProvider>
  );
}
