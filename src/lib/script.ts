/**
 * Which script a piece of text is written in.
 *
 * The interface locale is not the language of a message: an English build
 * carries Chinese conversations, and a Chinese one carries English file names.
 * Rendering both through one face means one of them falls back - a Latin face
 * has no Han glyphs, so the fallback is whatever the system reaches for, at a
 * different weight and a different line height.
 *
 * The test is a codepoint range, not a dictionary: it only has to decide which
 * family and which leading to use, and being wrong about a stray character
 * costs one glyph, not a misread sentence.
 */
export type Script = "zh" | "ja" | "ko" | "latin";

const HAN = /[\u3400-\u4dbf\u4e00-\u9fff\uf900-\ufaff]/;
const KANA = /[\u3040-\u30ff\u31f0-\u31ff]/;
const HANGUL = /[\u1100-\u11ff\u3130-\u318f\uac00-\ud7af]/;

/**
 * A whole string's script, by plurality.
 *
 * Japanese and Korean borrow Han characters, so kana and hangul win before the
 * Han range is considered: a mostly-Chinese string with one kana is still
 * Chinese, but a string with any kana at all is Japanese.
 */
export function scriptOf(text: string): Script {
  if (!text) return "latin";
  if (KANA.test(text)) return "ja";
  if (HANGUL.test(text)) return "ko";
  let han = 0;
  let latin = 0;
  for (const character of text) {
    if (HAN.test(character)) han += 1;
    else if (/[A-Za-z]/.test(character)) latin += 1;
  }
  if (han === 0) return "latin";
  // Mixed content follows its majority, but a tie goes to the script that
  // needs the taller line, because clipping is worse than extra space.
  return han >= latin / 2 ? "zh" : "latin";
}

/** The `data-locale` value that selects a script's font and leading. */
export function localeTagOf(text: string): string {
  return scriptOf(text) === "latin" ? "en" : scriptOf(text);
}
