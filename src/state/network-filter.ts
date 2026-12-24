import { createSignal } from "solid-js";

const STORAGE_KEY = "fluxy.network.showVirtual";

function read(): boolean {
  try {
    return localStorage.getItem(STORAGE_KEY) === "1";
  } catch {
    return false;
  }
}

const [showVirtual, setShowVirtual] = createSignal(read());

/**
 * Whether the network chooser lists virtual/VPN adapters.
 *
 * They are hidden by default: a VPN or hypervisor adapter usually cannot carry
 * a LAN transfer, and showing it only invites a wrong pick. The switch is a
 * local display preference (like the theme), not an engine setting a peer sees.
 */
export function showVirtualAdapters(): boolean {
  return showVirtual();
}

export function setShowVirtualAdapters(next: boolean): void {
  setShowVirtual(next);
  try {
    localStorage.setItem(STORAGE_KEY, next ? "1" : "0");
  } catch {
    // A hardened WebView may refuse storage; the session still follows the switch.
  }
}
