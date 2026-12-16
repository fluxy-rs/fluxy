import { Show, type ParentProps } from "solid-js";
import { useNavigate } from "@solidjs/router";
import { TooltipProvider } from "@neut/ui/components/tooltip";
import { useEngine } from "../state/engine";
import { useI18n } from "../i18n";
import { ErrorBanner, ErrorState } from "./ErrorState";
import { LoadingState } from "./LoadingState";
import { PairingDialog } from "./PairingDialog";
import { Sidebar } from "./Sidebar";
import { TabBar } from "./TabBar";
import { ToastOutlet } from "../ui";
import { IncomingOfferDialog } from "./IncomingOfferDialog";
import { ReceiveDirDialog } from "./ReceiveDirDialog";
import { IncomingShareBridge } from "./IncomingShareBridge";
import { createWindowShape } from "../lib/viewport";
import { useShellEffects } from "./useShellEffects";
import { UpdateBanner } from "./UpdateBanner";
import { DropOverlay } from "./DropOverlay";

/**
 * The shell: one navigation spine, one content region, one set of overlays.
 *
 * The spine is fixed and the content is whatever the route draws; every
 * section then puts a list and a detail inside that content, which is why the
 * sections can share a frame without sharing a layout. Nothing scrolls at this
 * level - a section that wants a page scroll says so itself.
 *
 * On a phone the spine becomes a bottom tab bar, and the overlays stay outside
 * the flex row so a container that renders while closed cannot claim a lane.
 */
export function AppShell(props: ParentProps) {
  const engine = useEngine();
  const { t } = useI18n();
  const navigate = useNavigate();
  const shape = createWindowShape();

  useShellEffects();

  return (
    <TooltipProvider delay={420} closeDelay={100}>
      <div class="flex h-dvh flex-col overflow-hidden bg-background text-foreground">
        {/*
          A real link to a focusable target: main carries tabindex="-1", so the
          browser moves focus there itself. The old handler called preventDefault
          and focused the element by hand, which made this an anchor that behaved
          like a button.
        */}
        <a
          class="sr-only focus:not-sr-only focus:absolute focus:top-2 focus:left-2 focus:z-50 focus:rounded-md focus:bg-primary focus:px-3 focus:py-2 focus:text-primary-foreground"
          href="#main"
        >
          {t("nav.skip")}
        </a>

        <div class="flex min-h-0 flex-1">
          <Sidebar visible={shape().rail} />
          <div class="flex min-h-0 min-w-0 flex-1 flex-col">
            <UpdateBanner />
            <main
              id="main"
              class="relative flex min-h-0 min-w-0 flex-1 flex-col overflow-hidden"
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
        </div>

        <Show when={!shape().rail}>
          <TabBar />
        </Show>

        <PairingDialog />
        <ToastOutlet />
      </div>
      {/* Outside the shell column: each of these renders a container even when
          closed, and as a flex item it claimed a lane of the layout. */}
      <IncomingOfferDialog />
      <ReceiveDirDialog />
      <IncomingShareBridge />
      <DropOverlay
        onOpen={(deviceId: string) => navigate(`/devices/${encodeURIComponent(deviceId)}`)}
      />
    </TooltipProvider>
  );
}
