/**
 * Text areas always hand back "\n" line breaks, so the editor works in "\n" and puts the file's
 * own line ending back when saving. Without this, opening and saving a Windows (CRLF) file would
 * silently rewrite every line.
 */
export type LineEnding = "\n" | "\r\n";

/** The file's line ending: CRLF when most of its line breaks are CRLF. */
export function detectLineEnding(text: string): LineEnding {
  let crlf = 0;
  let lf = 0;
  for (let i = text.indexOf("\n"); i !== -1; i = text.indexOf("\n", i + 1)) {
    if (i > 0 && text[i - 1] === "\r") crlf += 1;
    else lf += 1;
  }
  return crlf > lf ? "\r\n" : "\n";
}

/** The text as the editor holds it: "\n" line breaks only. */
export function toEditorText(text: string): string {
  return text.includes("\r\n") ? text.replace(/\r\n/g, "\n") : text;
}

/** The editor's text with the file's line ending restored. */
export function toFileText(text: string, ending: LineEnding): string {
  return ending === "\r\n" ? text.replace(/\n/g, "\r\n") : text;
}
