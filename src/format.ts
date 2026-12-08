/** "Owner-Package_Name" → "Package Name". Owners may contain dashes; package names may not. */
export function packageName(fullName: string): string {
  const i = fullName.lastIndexOf("-");
  return (i >= 0 ? fullName.slice(i + 1) : fullName).replace(/_/g, " ");
}

export function packageOwner(fullName: string): string {
  const i = fullName.lastIndexOf("-");
  return i >= 0 ? fullName.slice(0, i) : "";
}

export function formatBytes(n?: number | null): string {
  if (!n) return "";
  const units = ["B", "KB", "MB", "GB"];
  let i = 0;
  let v = n;
  while (v >= 1024 && i < units.length - 1) {
    v /= 1024;
    i++;
  }
  return `${v.toFixed(v < 10 && i > 0 ? 1 : 0)} ${units[i]}`;
}

export function formatDate(ts?: number | null): string {
  if (!ts) return "";
  return new Date(ts * 1000).toLocaleDateString(undefined, { year: "numeric", month: "short", day: "numeric" });
}

export function timeAgo(ts?: number | null): string {
  if (!ts) return "never";
  const s = Date.now() / 1000 - ts;
  if (s < 60) return "just now";
  if (s < 3600) return `${Math.floor(s / 60)} min ago`;
  if (s < 86400) return `${Math.floor(s / 3600)} h ago`;
  if (s < 86400 * 2) return "yesterday";
  if (s < 86400 * 30) return `${Math.floor(s / 86400)} days ago`;
  return formatDate(ts);
}

/** Such as 1.2k or 34M. */
export function formatCount(n: number): string {
  if (n >= 1e6) return `${(n / 1e6).toFixed(n >= 1e7 ? 0 : 1)}M`;
  if (n >= 1e3) return `${(n / 1e3).toFixed(n >= 1e4 ? 0 : 1)}k`;
  return String(n);
}
