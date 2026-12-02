/**
 * ARIA states are enumerated strings, not booleans: Solid 2 types them as
 * `"true" | "false"` and will not accept a boolean. Keep the conversion in one
 * place so the call sites read like the state they describe.
 *
 * `undefined` stays `undefined` - an absent attribute is not the same as
 * `aria-pressed="false"` for a toggle control.
 */
export function ariaBoolean(value: boolean | undefined): "true" | "false" | undefined {
  if (value === undefined) return undefined;
  return value ? "true" : "false";
}
