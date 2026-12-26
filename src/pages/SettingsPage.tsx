import { For, Show, createMemo } from "solid-js";
import { useNavigate, useParams } from "@solidjs/router";
import { useI18n } from "../i18n";
import { useEngine } from "../state/engine";
import { Workspace, PaneHeader } from "../components/Workspace";
import { createCompact } from "../lib/viewport";
import { settingsSections, settingsSectionAt } from "../nav";
import { GeneralSettings } from "../components/Settings/GeneralSettings";
import { ConnectionSettings } from "../components/Settings/ConnectionSettings";
import { FilesSettings } from "../components/Settings/FilesSettings";
import { DiagnosticsSettings } from "../components/Settings/DiagnosticsSettings";
import { AboutSettings } from "../components/Settings/AboutSettings";
import { NetworkSwitcher } from "../components/NetworkSwitcher";

/**
 * Settings, as a list of decisions rather than a wall of panels.
 *
 * The previous build put identity, appearance, notifications, receiving,
 * autostart and updates on one page, network and diagnostics on a route that
 * opened a side sheet, and firewall advice on a third. Nothing told you which
 * of the three had the switch you wanted. One list now, one screen per kind of
 * decision, and the address bar still names the screen.
 */
export function SettingsPage() {
  const { t } = useI18n();
  const params = useParams();
  const navigate = useNavigate();
  const engine = useEngine();
  const compact = createCompact();

  const section = createMemo(() =>
    settingsSectionAt(params.section ? `/settings/${params.section}` : "/settings"),
  );

  return (
    <Workspace
      label={t("settings.title")}
      // `/settings` is the list at compact widths; a section URL opens the
      // detail. Without this, 908px settings had no way back to the list:
      // the back button only led to `/settings`, which is the General detail.
      detailOpen={compact() && Boolean(params.section)}
      list={
        <>
          <PaneHeader
            title={t("settings.title")}
            subtitle={`${engine.snapshot()?.status.device_name ?? ""} · v${engine.snapshot()?.status.version ?? ""}`}
          />
          <nav class="min-h-0 flex-1 overflow-y-auto py-1" aria-label={t("settings.title")}>
            <For each={settingsSections}>
              {(item) => {
                const Icon = item.icon;
                // At a compact width /settings is the list, not the General
                // screen; nothing there is the current page until a section is open.
                const active = () =>
                  (!compact() || Boolean(params.section)) && section().href === item.href;
                const slug = item.href.replace(/\//g, "-");
                return (
                  <button
                    type="button"
                    class={[
                      "relative flex w-full items-start gap-2.5 px-3 py-2 text-left transition-colors",
                      active() ? "bg-accent/60" : "hover:bg-muted/50",
                    ]}
                    aria-current={active() ? "page" : undefined}
                    aria-labelledby={`settings-label-${slug}`}
                    aria-describedby={`settings-hint-${slug}`}
                    onClick={() => navigate(item.href)}
                  >
                    <Show when={active()}>
                      <span
                        class="absolute inset-y-1 left-0 w-0.75 rounded-full flow-rule"
                        aria-hidden="true"
                      />
                    </Show>
                    <Icon
                      size={16}
                      class="mt-0.5 shrink-0 text-muted-foreground"
                      aria-hidden="true"
                    />
                    <span class="flex min-w-0 flex-col gap-0.5">
                      <span id={`settings-label-${slug}`} class="truncate text-body font-medium">
                        {t(item.key)}
                      </span>
                      <span
                        id={`settings-hint-${slug}`}
                        class="truncate text-meta text-muted-foreground"
                      >
                        {t(item.hint)}
                      </span>
                    </span>
                  </button>
                );
              }}
            </For>
          </nav>
          <NetworkSwitcher />
        </>
      }
      detail={
        <div class="flex min-h-0 flex-1 flex-col">
          <PaneHeader
            title={t(section().key)}
            onBack={compact() ? () => navigate("/settings") : undefined}
            backLabel={t("settings.backToList")}
          />
          <div class="min-h-0 flex-1 overflow-y-auto">
            <div class="flex flex-col gap-3 p-3">
              <Show when={section().href === "/settings/general"}>
                <GeneralSettings />
              </Show>
              <Show when={section().href === "/settings/connection"}>
                <ConnectionSettings />
              </Show>
              <Show when={section().href === "/settings/files"}>
                <FilesSettings />
              </Show>
              <Show when={section().href === "/settings/diagnostics"}>
                <DiagnosticsSettings />
              </Show>
              <Show when={section().href === "/settings/about"}>
                <AboutSettings />
              </Show>
            </div>
          </div>
        </div>
      }
    />
  );
}
