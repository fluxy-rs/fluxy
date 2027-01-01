// The bridge's typed surface, split by domain. Call sites keep importing from
// this module, so the barrel is the only place that knows the layout.
export * from "./client";
export * from "./chat";
export * from "./pairing";
export * from "./transfers";
export * from "./devices";
export * from "./clipboard";
