import { X } from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";

import { Button } from "../../components/ui/Button";
import { shrinkForUpload } from "../compose/useImageDrafts";
import { useCreateStory } from "./queries";

const MAX_CAPTION = 200;

/** Preview a picked photo in the story frame, add a caption, share. */
export function StoryComposer({ file, onClose }: { file: File; onClose: () => void }) {
  const dialog = useRef<HTMLDialogElement>(null);
  const preview = useMemo(() => URL.createObjectURL(file), [file]);
  const [caption, setCaption] = useState("");
  const [preparing, setPreparing] = useState(false);
  const create = useCreateStory(onClose);
  const busy = preparing || create.isPending;

  useEffect(() => dialog.current?.showModal(), []);
  useEffect(() => () => URL.revokeObjectURL(preview), [preview]);

  async function share() {
    setPreparing(true);
    try {
      const image = await shrinkForUpload(file);
      create.mutate({ image, caption: caption.trim() });
    } finally {
      setPreparing(false);
    }
  }

  return (
    <dialog
      ref={dialog}
      aria-label="New story"
      onCancel={(event) => {
        event.preventDefault();
        if (!busy) onClose();
      }}
      onClick={(event) => event.stopPropagation()}
      className="m-0 h-dvh max-h-none w-full max-w-none bg-[#0f0f0e] text-white backdrop:bg-transparent"
    >
      <form
        className="flex h-full items-center justify-center sm:py-4"
        onSubmit={(event) => {
          event.preventDefault();
          if (!busy) void share();
        }}
      >
        <div className="relative h-full w-full overflow-hidden bg-[#1a1a19] sm:aspect-[9/16] sm:w-auto sm:rounded-lg">
          <img src={preview} alt="Your story" className="absolute inset-0 size-full object-contain" />

          <div className="absolute inset-x-0 top-0 flex items-center justify-between bg-gradient-to-b from-black/55 to-transparent px-2 pt-2 pb-8">
            <button
              type="button"
              onClick={onClose}
              disabled={busy}
              aria-label="Discard"
              className="icon-btn text-white hover:bg-white/10"
            >
              <X className="size-5" strokeWidth={1.8} />
            </button>
            <span className="pr-3 text-[13px] font-medium text-white/75">New story · 24 hours</span>
          </div>

          <div className="absolute inset-x-0 bottom-0 bg-gradient-to-t from-black/70 to-transparent px-4 pt-16 pb-5">
            <label className="sr-only" htmlFor="story-caption">
              Caption
            </label>
            <input
              id="story-caption"
              value={caption}
              onChange={(event) => setCaption(event.target.value)}
              maxLength={MAX_CAPTION}
              placeholder="Add a caption"
              autoComplete="off"
              className="h-11 w-full border-b border-white/35 bg-transparent text-[16px] text-white placeholder:text-white/55 focus:border-white focus:outline-none"
            />
            <div className="mt-4 flex items-center justify-between gap-3">
              <span className="font-mono text-[12px] text-white/55 tnum">
                {caption.length > MAX_CAPTION - 40 ? `${MAX_CAPTION - caption.length} left` : ""}
              </span>
              <Button type="submit" loading={busy} className="min-w-28 bg-white text-[#141413] hover:bg-white/90">
                Share
              </Button>
            </div>
          </div>
        </div>
      </form>
    </dialog>
  );
}
