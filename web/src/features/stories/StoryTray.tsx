import clsx from "clsx";
import { Plus } from "lucide-react";
import { useRef, useState, type ChangeEvent } from "react";

import type { StoryGroup } from "../../api/client";
import { Avatar } from "../../components/ui/Avatar";
import { Skeleton } from "../../components/ui/Skeleton";
import { useToast } from "../../components/ui/Toaster";
import { useMe } from "../auth/session";
import { useStoryTray } from "./queries";
import { StoryComposer } from "./StoryComposer";
import { StoryRing } from "./StoryRing";
import { StoryViewer } from "./StoryViewer";

const ACCEPTED = "image/jpeg,image/png,image/webp,image/gif";
const MAX_FILE_BYTES = 10 * 1024 * 1024;

/** A row of everyone you follow with live stories: yours first, then unseen. */
export function StoryTray() {
  const me = useMe();
  const tray = useStoryTray();
  const toast = useToast();
  const picker = useRef<HTMLInputElement>(null);
  const [viewing, setViewing] = useState<{ groups: StoryGroup[]; start: number } | null>(null);
  const [draft, setDraft] = useState<File | null>(null);

  const items = tray.data?.items ?? [];
  const mine = items.find((group) => group.author.id === me.profile.id);
  const others = items.filter((group) => group !== mine);
  const pick = () => picker.current?.click();

  function onPicked(event: ChangeEvent<HTMLInputElement>) {
    const file = event.target.files?.[0];
    event.target.value = "";
    if (!file) return;
    if (!ACCEPTED.split(",").includes(file.type)) return toast("Stories can be JPEG, PNG, WebP or GIF images.", "error");
    if (file.size > MAX_FILE_BYTES) return toast("That image is over 10 MB.", "error");
    setDraft(file);
  }

  if (tray.isPending) {
    return (
      <div className="flex gap-4 overflow-hidden border-b border-line px-4 py-4 sm:px-6" aria-label="Loading stories" role="status">
        {Array.from({ length: 7 }, (_, i) => (
          <div key={i} className="flex w-[68px] shrink-0 flex-col items-center gap-2">
            <Skeleton className="size-[62px] rounded-[10px]" />
            <Skeleton className="h-2.5 w-12" />
          </div>
        ))}
      </div>
    );
  }
  if (tray.isError) return null;

  return (
    <>
      <nav aria-label="Stories" className="border-b border-line">
        <ul className="scrollbar-none flex gap-3 overflow-x-auto px-4 pt-4 pb-3 sm:px-6">
          <li className="relative shrink-0">
            <Tile
              label="Your story"
              group={mine}
              user={me.profile}
              onClick={mine ? () => setViewing({ groups: items, start: 0 }) : pick}
              ariaLabel={mine ? "Your story, view" : "Your story, add"}
            />
            <button
              type="button"
              onClick={pick}
              aria-label="Add to your story"
              className="absolute top-[46px] left-[48px] grid size-[22px] place-items-center rounded-[5px] border-2 border-bg bg-accent text-accent-fg"
            >
              <Plus className="size-3.5" strokeWidth={2.6} />
            </button>
          </li>
          {others.map((group) => (
            <li key={group.author.id} className="shrink-0">
              <Tile
                label={group.author.username}
                group={group}
                user={group.author}
                onClick={() => setViewing({ groups: items, start: items.indexOf(group) })}
                ariaLabel={`${group.author.username}, ${group.author.display_name}'s story${group.all_seen ? "" : ", new"}`}
              />
            </li>
          ))}
        </ul>
      </nav>
      <input ref={picker} type="file" accept={ACCEPTED} className="hidden" onChange={onPicked} />
      {viewing && <StoryViewer groups={viewing.groups} start={viewing.start} onClose={() => setViewing(null)} />}
      {draft && <StoryComposer file={draft} onClose={() => setDraft(null)} />}
    </>
  );
}

function Tile({
  label,
  group,
  user,
  onClick,
  ariaLabel,
}: {
  label: string;
  group: StoryGroup | undefined;
  user: { username: string; display_name: string; avatar_url: string | null };
  onClick: () => void;
  ariaLabel: string;
}) {
  const state = !group ? "none" : group.all_seen ? "seen" : "unseen";
  return (
    <button type="button" onClick={onClick} aria-label={ariaLabel} className="group flex w-[68px] flex-col items-center gap-1.5">
      <StoryRing state={state}>
        <Avatar user={user} className="size-[56px] text-[20px] transition-transform duration-150 group-active:scale-[0.97]" />
      </StoryRing>
      <span className={clsx("w-full truncate text-center text-[12px]", state === "unseen" ? "font-medium text-fg" : "text-muted")}>
        {label}
      </span>
    </button>
  );
}
