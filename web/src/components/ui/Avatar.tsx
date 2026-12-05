import clsx from "clsx";

/** Fallback colors for users without a photo, picked deterministically from the username. */
const FALLBACK_COLORS = ["#0d9488", "#7c3aed", "#db2777", "#ea580c", "#2563eb", "#16a34a", "#ca8a04", "#0891b2"];

function colorFor(username: string): string {
  let hash = 0;
  for (const char of username.toLowerCase()) hash = (hash * 31 + char.charCodeAt(0)) >>> 0;
  return FALLBACK_COLORS[hash % FALLBACK_COLORS.length] ?? FALLBACK_COLORS[0]!;
}

function initials(name: string): string {
  const parts = name.trim().split(/\s+/).filter(Boolean);
  const letters = parts.length > 1 ? [parts[0]![0], parts[parts.length - 1]![0]] : [parts[0]?.[0]];
  return letters.filter(Boolean).join("").toUpperCase();
}

interface AvatarProps {
  user: { username: string; display_name: string; avatar_url: string | null };
  /** Overrides `user.avatar_url`, e.g. for a preview of an unsaved photo. */
  src?: string | null;
  className?: string;
}

export function Avatar({ user, src, className }: AvatarProps) {
  const url = src === undefined ? user.avatar_url : src;
  return (
    <span
      className={clsx(
        "relative inline-grid shrink-0 place-items-center overflow-hidden rounded-full font-bold text-white select-none",
        className,
      )}
      style={url ? undefined : { backgroundColor: colorFor(user.username) }}
    >
      {url ? (
        <img src={url} alt="" className="size-full object-cover" draggable={false} />
      ) : (
        <span aria-hidden className="text-[0.4em] leading-none">
          {initials(user.display_name) || "?"}
        </span>
      )}
    </span>
  );
}
