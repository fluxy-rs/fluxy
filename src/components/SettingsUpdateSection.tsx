import { Show } from "solid-js";
import { Download, LoaderCircle, RefreshCw } from "../lib/icons";
import { openExternal } from "../api/external";
import { releasesPageUrl } from "../api/update";
import { useI18n } from "../i18n";
import { useEngine } from "../state/engine";
import { Button, Progress, toast } from "../ui";
import type { SettingsUpdate, UpdateFailure } from "../state/settings-update";
import { useUpdate } from "../state/update";
import { Section } from "./Section";

/**
 * Software updates for the desktop shell: check, download in place, restart.
 *
 * Everything stays inline - the page is never blocked by a check. The release
 * page is always one click away, because the updater can fail for reasons the
 * app cannot fix (offline, no asset for this platform) and that link is the
 * only way forward then.
 */
export function SettingsUpdateSection() {
  const engine = useEngine();
  const { t } = useI18n();
  const update = useUpdate();
  const version = () => engine.snapshot()?.status.version ?? "?";

  function openReleasePage() {
    void openExternal(releasesPageUrl()).catch((cause: unknown) => {
      const message = cause instanceof Error ? cause.message : String(cause);
      toast.error(t("settings.update.releaseFailed", { message }));
    });
  }

  return (
    <Section
      id="update-heading"
      title={t("settings.update.title")}
      description={t("settings.update.body")}
      aside={<RefreshCw size={18} aria-hidden="true" />}
    >
      <div class="flex flex-col gap-3 px-4 py-3">
        <div class="flex flex-wrap items-center justify-between gap-3">
          <span class="text-sm text-muted-foreground">
            {t("settings.update.currentVersion", { version: version() })}
          </span>
          <Button
            size="sm"
            variant="outline"
            disabled={update.busy()}
            onClick={() => void update.check()}
            icon={
              update.phase() === "checking" ? (
                <LoaderCircle size={14} class="animate-spin" />
              ) : (
                <RefreshCw size={14} />
              )
            }
          >
            {update.phase() === "checking"
              ? t("settings.update.checking")
              : t("settings.update.check")}
          </Button>
        </div>

        <button
          type="button"
          class="w-fit text-xs text-primary underline-offset-2 hover:underline"
          onClick={openReleasePage}
        >
          {t("settings.update.releasePage")}
        </button>

        <UpdateStatus update={update} openReleasePage={openReleasePage} />
      </div>
    </Section>
  );
}

/** The state-specific half: exactly one of these panels is visible at a time. */
function UpdateStatus(props: { update: SettingsUpdate; openReleasePage: () => void }) {
  const { t } = useI18n();
  const phase = () => props.update.phase();

  function failureMessage(failure: UpdateFailure): string {
    const key = failure.code ? `error.code.${failure.code}` : "";
    const localized = key ? t(key) : key;
    const summary = localized && localized !== key ? localized : failure.message;
    return failure.detail ? `${summary}: ${failure.detail}` : summary;
  }

  return (
    <>
      <Show when={phase() === "upToDate"}>
        <p class="text-xs text-muted-foreground" role="status">
          {t("settings.update.upToDate")}
        </p>
      </Show>
      <Show when={phase() === "available" ? props.update.info() : null}>
        {(available) => (
          <div class="flex flex-col gap-2 rounded-lg border border-border bg-muted/30 p-3">
            <p class="text-sm font-medium">
              {t("settings.update.available", { version: available().version })}
            </p>
            <Show when={available().date}>
              <p class="text-xs text-muted-foreground">
                {t("settings.update.released", { date: available().date ?? "" })}
              </p>
            </Show>
            <Show
              when={available().notes}
              fallback={
                <p class="text-xs text-muted-foreground">{t("settings.update.notesEmpty")}</p>
              }
            >
              <p class="whitespace-pre-wrap text-xs text-muted-foreground">{available().notes}</p>
            </Show>
            <div class="flex justify-end">
              <Button
                size="sm"
                onClick={() => void props.update.install()}
                icon={<Download size={14} />}
              >
                {t("settings.update.install")}
              </Button>
            </div>
          </div>
        )}
      </Show>
      <Show when={phase() === "downloading"}>
        <Show
          when={props.update.percent() !== null}
          fallback={
            <p class="text-xs text-muted-foreground" role="status">
              {t("settings.update.downloading")}
            </p>
          }
        >
          <Progress value={props.update.percent() ?? 0} label={t("settings.update.downloading")} />
        </Show>
      </Show>
      <Show when={phase() === "installed"}>
        <div class="flex flex-wrap items-center justify-between gap-3">
          <p class="text-xs text-muted-foreground" role="status">
            {t("settings.update.installed")}
          </p>
          <Button
            size="sm"
            disabled={props.update.restarting()}
            onClick={() => void props.update.restart()}
            icon={<RefreshCw size={14} />}
          >
            {props.update.restarting()
              ? t("settings.update.restarting")
              : t("settings.update.restart")}
          </Button>
        </div>
      </Show>
      <Show when={phase() === "error" ? props.update.failure() : null}>
        {(failure) => (
          <div class="flex flex-wrap items-center justify-between gap-3">
            <p class="text-xs text-destructive" role="alert">
              {failure().missingRelease
                ? t("settings.update.noRelease")
                : t("settings.update.error", { message: failureMessage(failure()) })}
            </p>
            <button
              type="button"
              class="text-xs font-medium text-primary underline-offset-2 hover:underline"
              onClick={() => props.openReleasePage()}
            >
              {t("settings.update.manual")}
            </button>
          </div>
        )}
      </Show>
    </>
  );
}
