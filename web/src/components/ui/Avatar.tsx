import clsx from "clsx";

/**
 * Initials scale with the avatar (container query units), whatever its size.
 *
 * Square avatars with a slight radius. Users without a photo get their
 * initials on a muted tone picked from their username (no rainbow).
 */
const FALLBACK_TONES = ["#2b2a27", "#4a4741", "#6b4f3a", "#3d4a44", "#44403c", "#5a4636"];

function toneFor(username: string): string {
  let hash = 0;
  for (const char of username.toLowerCase()) hash = (hash * 31 + char.charCodeAt(0)) >>> 0;
  return FALLBACK_TONES[hash % FALLBACK_TONES.length] ?? FALLBACK_TONES[0]!;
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
        "@container relative inline-grid shrink-0 place-items-center overflow-hidden rounded-md font-semibold text-[#f7f6f3] select-none",
        className,
      )}
      style={url ? undefined : { backgroundColor: toneFor(user.username) }}
    >
      {url ? (
        <img src={url} alt="" className="size-full object-cover" draggable={false} />
      ) : (
        // Drawn by CSS (with empty alt text) rather than as text: decoration,
        // so it never becomes part of a link's or button's name.
        <span
          aria-hidden
          data-initials={initials(user.display_name) || "?"}
          className="avatar-initials text-[36cqw] leading-none tracking-[-0.02em]"
        />
      )}
    </span>
  );
}
