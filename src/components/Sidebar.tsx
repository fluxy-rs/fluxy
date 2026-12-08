import { Show, createSignal } from "solid-js";
import { useHref, useLocation } from "@solidjs/router";
import { copyText } from "../lib/format";
import { useEngine } from "../state/engine";
import { useI18n } from "../i18n";
import { PairingQrDialog } from "./PairingQrDialog";
import { QrCode } from "../lib/icons";
import { toast } from "../ui";
import { isActivePath, primaryNav } from "../nav";
import { UpdateButton } from "./UpdateButton";
import { BrandMark } from "./BrandMark";

/**
 * A 64px strip of icons, not a panel.
 *
 * It used to be 264px and carried the brand name, this device's name and id, a
 * QR button, a trust link and three labelled destinations - a column of mostly
 * low-frequency information sitting on top of the content for the whole
 * session. Everything that is not a destination moved to Settings, which is
 * where you go when you want to change something.
 */
export function Sidebar() {
  const engine = useEngine();
  const { t } = useI18n();
  const location = useLocation();
  const [qrOpen, setQrOpen] = createSignal(false);
  const [copied, setCopied] = createSignal(false);

  const status = () => engine.snapshot()?.status;

  async function copyDeviceId() {
    const id = status()?.device_id;
    if (!id) return;
    if (await copyText(id)) {
      setCopied(true);
      toast.success(t("common.copied"));
      window.setTimeout(() => setCopied(false), 1600);
    } else {
      toast.error(t("common.copyFailed"));
    }
  }

  // The dot reflects the same three states the label does, so the two cannot
  // disagree.
  const statusDotClass = () =>
    engine.loading()
      ? "bg-[var(--warning)]"
      : engine.snapshot()
        ? "bg-[var(--success)]"
        : "bg-[var(--destructive)]";

  return (
    <aside class="hidden h-full w-16 shrink-0 flex-col items-center gap-3 bg-sidebar py-3 text-sidebar-foreground md:flex">
      <div class="grid size-10 place-items-center" title="Fluxy">
        <BrandMark />
      </div>

      <nav class="flex flex-col items-center gap-1" aria-label={t("nav.primary")}>
        {primaryNav.map((item) => {
          const Icon = item.icon;
          const active = () => isActivePath(location.pathname, item.href);
          // Router 2 has no <A>; useHref renders the hash form ("#/devices"),
          // which keeps middle-click and open-in-new-tab working.
          const href = useHref(() => item.href);
          return (
            <a
              href={href()}
              class={[
                "grid size-10 place-items-center rounded-lg text-[var(--sidebar-foreground)] transition-colors hover:bg-white/10 hover:text-[var(--sidebar-foreground)] aria-[current=page]:bg-primary aria-[current=page]:text-primary-foreground",
                { "is-active": active() },
              ]}
              aria-current={active() ? "page" : undefined}
              aria-label={t(item.key)}
              title={t(item.key)}
            >
              <Icon size={20} aria-hidden="true" />
            </a>
          );
        })}
      </nav>

      <div class="mt-auto flex flex-col items-center gap-1">
        <UpdateButton />
        <button
          type="button"
          class="grid size-9 place-items-center rounded-lg text-[var(--sidebar-foreground)] transition-colors hover:bg-white/10 hover:text-[var(--sidebar-foreground)]"
          aria-label={t("pairing.myQrTitle")}
          title={t("pairing.myQrTitle")}
          onClick={() => setQrOpen(true)}
        >
          <QrCode size={19} aria-hidden="true" />
        </button>
        <button
          type="button"
          class="grid size-9 place-items-center rounded-lg text-[var(--sidebar-foreground)] transition-colors hover:bg-white/10 hover:text-[var(--sidebar-foreground)]"
          aria-label={t("home.copyId")}
          title={`${status()?.device_name ?? ""} · ${
            copied() ? t("common.copied") : (status()?.device_id ?? "")
          }`}
          onClick={() => void copyDeviceId()}
        >
          <span
            class="grid size-9 place-items-center rounded-full bg-white/10 text-xs font-semibold"
            aria-hidden="true"
          >
            {(status()?.device_name ?? "?").slice(0, 1).toUpperCase()}
          </span>
        </button>
      </div>

      <div class="mt-2 flex flex-col items-center gap-1 px-1">
        <span class={`size-1.5 rounded-full ${statusDotClass()}`} aria-hidden="true" />
        <span class="text-meta leading-none text-[var(--sidebar-foreground)]">
          {engine.loading()
            ? t("status.connecting")
            : engine.snapshot()
              ? t("status.ready")
              : t("status.offline")}
        </span>
      </div>

      <Show when={qrOpen()}>
        <PairingQrDialog open={qrOpen()} onOpenChange={setQrOpen} />
      </Show>
    </aside>
  );
}
