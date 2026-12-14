import type { WorkspacePath } from "@/core/workspace/types";

export const ROOT = "" as WorkspacePath;

export function joinPath(dir: string, name: string): WorkspacePath {
  return (dir ? `${dir}/${name}` : name) as WorkspacePath;
}

export function parentOf(path: string): WorkspacePath {
  const i = path.lastIndexOf("/");
  return (i === -1 ? "" : path.slice(0, i)) as WorkspacePath;
}

export function baseName(path: string): string {
  return path.slice(path.lastIndexOf("/") + 1);
}

/** True if `path` is `ancestor` or inside it. */
export function isWithin(path: string, ancestor: string): boolean {
  return ancestor === "" || path === ancestor || path.startsWith(`${ancestor}/`);
}

/** Client-side check for a single file or folder name; Rust validates again. */
export function validateName(name: string): string | null {
  const trimmed = name.trim();
  if (!trimmed) return "Enter a name";
  if (trimmed === "." || trimmed === "..") return "That name is reserved";
  if (/[\\/:*?"<>|\0]/.test(trimmed)) return 'Names cannot contain \\ / : * ? " < > |';
  return null;
}
