import { X } from "lucide-react";
import { createContext, useCallback, useContext, useEffect, useRef, useState, type ReactNode } from "react";

import type { PostView } from "../../api/client";
import { ConfirmDialog } from "../../components/ui/ConfirmDialog";
import { Composer } from "./Composer";

interface ComposeOptions {
  replyTo?: PostView;
  quote?: PostView;
}

const ComposeContext = createContext<((options?: ComposeOptions) => void) | null>(null);

/** Lets any button open the composer dialog (New post, Reply). */
export function ComposeProvider({ children }: { children: ReactNode }) {
  const [options, setOptions] = useState<ComposeOptions | null>(null);
  const open = useCallback((next: ComposeOptions = {}) => setOptions(next), []);
  return (
    <ComposeContext.Provider value={open}>
      {children}
      {options && <ComposeDialog replyTo={options.replyTo} quote={options.quote} onClose={() => setOptions(null)} />}
    </ComposeContext.Provider>
  );
}

export function useCompose() {
  const open = useContext(ComposeContext);
  if (!open) throw new Error("useCompose must be used inside <ComposeProvider>");
  return open;
}

function ComposeDialog({ replyTo, quote, onClose }: { replyTo?: PostView; quote?: PostView; onClose: () => void }) {
  const ref = useRef<HTMLDialogElement>(null);
  const [dirty, setDirty] = useState(false);
  const [confirming, setConfirming] = useState(false);

  useEffect(() => ref.current?.showModal(), []);

  const requestClose = () => (dirty ? setConfirming(true) : onClose());

  return (
    <dialog
      ref={ref}
      aria-label={replyTo ? "Reply" : quote ? "Quote" : "New post"}
      onCancel={(e) => {
        e.preventDefault();
        requestClose();
      }}
      onClick={(e) => e.target === ref.current && requestClose()}
      className="m-0 h-dvh max-h-none w-full max-w-none bg-bg text-fg sm:bottom-auto sm:mx-auto sm:mt-[8vh] sm:h-auto sm:max-h-[84vh] sm:max-w-[600px] sm:rounded-lg sm:border sm:border-line"
    >
      <div className="flex h-14 items-center border-b border-line px-2">
        <button type="button" onClick={requestClose} aria-label="Close" className="icon-btn">
          <X className="size-5" strokeWidth={1.8} />
        </button>
        <h2 className="ml-2 text-[17px] font-semibold tracking-[-0.02em]">{replyTo ? "Reply" : quote ? "Quote" : "New post"}</h2>
      </div>
      <Composer variant="dialog" replyTo={replyTo} quote={quote} autoFocus onDirtyChange={setDirty} onPosted={onClose} />

      {confirming && (
        <ConfirmDialog
          title="Discard this post?"
          description="What you've written won't be saved."
          confirmLabel="Discard"
          danger
          onConfirm={onClose}
          onCancel={() => setConfirming(false)}
        />
      )}
    </dialog>
  );
}
