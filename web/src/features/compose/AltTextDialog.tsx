import { useEffect, useRef, useState } from "react";

import { Button } from "../../components/ui/Button";
import { charCount } from "../../components/ui/TextField";
import { openModal } from "../../lib/dialog";

const MAX = 1000;

/** Describe an image for people who use screen readers. */
export function AltTextDialog({
  preview,
  initial,
  onSave,
  onClose,
}: {
  preview: string;
  initial: string;
  onSave: (alt: string) => void;
  onClose: () => void;
}) {
  const ref = useRef<HTMLDialogElement>(null);
  const [alt, setAlt] = useState(initial);
  useEffect(() => openModal(ref.current), []);
  const length = charCount(alt);

  return (
    <dialog
      ref={ref}
      aria-labelledby="alt-title"
      onCancel={(e) => {
        e.preventDefault();
        onClose();
      }}
      onKeyDown={(e) => e.stopPropagation()}
      className="m-auto w-[calc(100%-2rem)] max-w-[520px] rounded-lg border border-line bg-bg text-fg"
    >
      <div className="flex h-14 items-center justify-between border-b border-line px-5">
        <h2 id="alt-title" className="text-[19px] font-semibold tracking-[-0.025em]">
          Image description
        </h2>
        <Button size="sm" onClick={() => onSave(alt.trim())} disabled={length > MAX}>
          Save
        </Button>
      </div>
      <div className="bg-[#0f0f0e] p-4">
        <img src={preview} alt="" className="mx-auto max-h-64 object-contain" />
      </div>
      <div className="p-5">
        <div className="mb-2 flex items-baseline justify-between">
          <label htmlFor="alt-text" className="label">
            Description
          </label>
          <span className={`font-mono text-xs tnum ${length > MAX ? "text-danger" : "text-faint"}`}>
            {length}/{MAX}
          </span>
        </div>
        <textarea
          id="alt-text"
          value={alt}
          onChange={(e) => setAlt(e.target.value)}
          data-autofocus
          rows={4}
          placeholder="What's in the image? Mention text, people and what's happening."
          className="w-full resize-none rounded-md border border-line-strong bg-elevated px-3.5 py-3 text-[15px] leading-relaxed outline-none placeholder:text-faint focus:border-accent"
        />
        <p className="mt-2 text-[13px] text-muted">Descriptions are read aloud by screen readers and shown when images don't load.</p>
      </div>
    </dialog>
  );
}
