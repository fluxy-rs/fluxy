// One icon per module, on purpose. Importing the `lucide-solid` barrel pulls
// in 2313 icon modules: Vite cannot pre-bundle it (its `solid` export
// condition points at the unconverted .jsx tree), so every dev start crawled
// the whole tree with all module requests waiting behind it. This file is the
// barrel the app actually needs; add a line when a component needs an icon.

export { default as ArrowDown } from "@lucide/solid/icons/arrow-down";
export { default as ArrowDownLeft } from "@lucide/solid/icons/arrow-down-left";
export { default as ArrowLeft } from "@lucide/solid/icons/arrow-left";
export { default as CircleArrowUp } from "@lucide/solid/icons/circle-arrow-up";
export { default as ArrowUpRight } from "@lucide/solid/icons/arrow-up-right";
export { default as Ban } from "@lucide/solid/icons/ban";
export { default as Check } from "@lucide/solid/icons/check";
export { default as ChevronDown } from "@lucide/solid/icons/chevron-down";
export { default as ChevronLeft } from "@lucide/solid/icons/chevron-left";
export { default as ChevronRight } from "@lucide/solid/icons/chevron-right";
export { default as ChevronUp } from "@lucide/solid/icons/chevron-up";
export { default as CircleAlert } from "@lucide/solid/icons/circle-exclamation-point";
export { default as CircleCheck } from "@lucide/solid/icons/circle-check";
export { default as CircleX } from "@lucide/solid/icons/circle-x";
export { default as Clipboard } from "@lucide/solid/icons/clipboard";
export { default as Clock } from "@lucide/solid/icons/clock";
export { default as Clock3 } from "@lucide/solid/icons/clock-3";
export { default as Copy } from "@lucide/solid/icons/copy";
export { default as Download } from "@lucide/solid/icons/download";
export { default as File } from "@lucide/solid/icons/file";
export { default as FileArchive } from "@lucide/solid/icons/file-archive";
export { default as FileCode } from "@lucide/solid/icons/file-code";
export { default as FileImage } from "@lucide/solid/icons/file-image";
export { default as FileMusic } from "@lucide/solid/icons/file-music";
export { default as FilePlay } from "@lucide/solid/icons/file-play";
export { default as FileSpreadsheet } from "@lucide/solid/icons/file-spreadsheet";
export { default as FileText } from "@lucide/solid/icons/file-text";
export { default as FolderOpen } from "@lucide/solid/icons/folder-open";
export { default as Inbox } from "@lucide/solid/icons/inbox";
export { default as Info } from "@lucide/solid/icons/info";
export { default as Keyboard } from "@lucide/solid/icons/keyboard";
export { default as LifeBuoy } from "@lucide/solid/icons/life-buoy";
export { default as Link2 } from "@lucide/solid/icons/link-horizontal";
export { default as LoaderCircle } from "@lucide/solid/icons/loader-circle";
export { default as LockKeyhole } from "@lucide/solid/icons/lock-keyhole";
export { default as MessageCircle } from "@lucide/solid/icons/message-circle";
export { default as Monitor } from "@lucide/solid/icons/monitor";
export { default as MonitorSmartphone } from "@lucide/solid/icons/monitor-smartphone";
export { default as Moon } from "@lucide/solid/icons/moon";
export { default as Network } from "@lucide/solid/icons/network";
export { default as Paperclip } from "@lucide/solid/icons/paperclip";
export { default as QrCode } from "@lucide/solid/icons/qr-code";
export { default as Radio } from "@lucide/solid/icons/radio";
export { default as RefreshCw } from "@lucide/solid/icons/refresh-cw";
export { default as RotateCcw } from "@lucide/solid/icons/rotate-ccw";
export { default as ScanLine } from "@lucide/solid/icons/scan-line";
export { default as Send } from "@lucide/solid/icons/send";
export { default as Settings } from "@lucide/solid/icons/settings";
export { default as Share2 } from "@lucide/solid/icons/share-2";
export { default as ShieldAlert } from "@lucide/solid/icons/shield-exclamation-point";
export { default as ShieldCheck } from "@lucide/solid/icons/shield-check";
export { default as Sun } from "@lucide/solid/icons/sun";
export { default as TextCursorInput } from "@lucide/solid/icons/text-cursor-input";
export { default as Trash } from "@lucide/solid/icons/trash";
export { default as TriangleAlert } from "@lucide/solid/icons/triangle-exclamation-point";
export { default as Unplug } from "@lucide/solid/icons/unplug";
export { default as Users } from "@lucide/solid/icons/users";
export { default as Waypoints } from "@lucide/solid/icons/waypoints";
export { default as Wifi } from "@lucide/solid/icons/wifi";
export { default as WifiOff } from "@lucide/solid/icons/wifi-off";
export { default as X } from "@lucide/solid/icons/x";
