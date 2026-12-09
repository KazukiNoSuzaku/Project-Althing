import { X } from "lucide-react";
import { createContext, useCallback, useContext, useEffect, useRef, useState, type ReactNode } from "react";

import { useSearchParams } from "react-router";

import type { PostView } from "../../api/client";
import { useToast } from "../../components/ui/Toaster";
import { useMe } from "../auth/session";
import { Composer } from "./Composer";
import { draftKey, saveDraft } from "./drafts";
import { useOutbox } from "./OutboxProvider";

interface ComposeOptions {
  replyTo?: PostView;
  quote?: PostView;
}

const ComposeContext = createContext<((options?: ComposeOptions) => void) | null>(null);

/** Lets any button open the composer dialog (New post, Reply). */
export function ComposeProvider({ children }: { children: ReactNode }) {
  const [options, setOptions] = useState<(ComposeOptions & { opened: number }) | null>(null);
  // A fresh dialog each time (so a draft that came back while it was open is loaded).
  const open = useCallback((next: ComposeOptions = {}) => setOptions({ ...next, opened: Date.now() }), []);
  const outbox = useOutbox();
  useEffect(() => outbox.setReopen(open), [outbox, open]);

  // The installed app's "New post" shortcut opens /?compose=1.
  const [params, setParams] = useSearchParams();
  useEffect(() => {
    if (params.get("compose") !== "1") return;
    open();
    setParams((current) => {
      current.delete("compose");
      return current;
    }, { replace: true });
  }, [params, setParams, open]);
  return (
    <ComposeContext.Provider value={open}>
      {children}
      {options && <ComposeDialog key={options.opened} replyTo={options.replyTo} quote={options.quote} onClose={() => setOptions(null)} />}
    </ComposeContext.Provider>
  );
}

export function useCompose() {
  const open = useContext(ComposeContext);
  if (!open) throw new Error("useCompose must be used inside <ComposeProvider>");
  return open;
}

/**
 * The composer in a dialog. Closing it keeps what was written as a draft
 * (the composer saves as you type); the toast offers to throw it away.
 */
function ComposeDialog({ replyTo, quote, onClose }: { replyTo?: PostView; quote?: PostView; onClose: () => void }) {
  const ref = useRef<HTMLDialogElement>(null);
  const me = useMe();
  const toast = useToast();
  const [dirty, setDirty] = useState(false);

  useEffect(() => {
    const dialog = ref.current;
    dialog?.showModal();
    // showModal focuses the first button (Close); writing is what you came for.
    // The composer's own autofocus ran earlier, in a child effect.
    const text = dialog?.querySelector("textarea");
    if (text) {
      text.focus();
      text.setSelectionRange(text.value.length, text.value.length);
    }
  }, []);

  const close = () => {
    if (dirty) {
      const key = draftKey({ replyTo, quote });
      toast("Saved as a draft", "info", { label: "Discard", onClick: () => saveDraft(me.profile.id, key, null) });
    }
    onClose();
  };

  return (
    <dialog
      ref={ref}
      aria-label={replyTo ? "Reply" : quote ? "Quote" : "New post"}
      onCancel={(e) => {
        e.preventDefault();
        close();
      }}
      onClick={(e) => e.target === ref.current && close()}
      className="m-0 h-dvh max-h-none w-full open:flex open:flex-col max-w-none bg-bg text-fg sm:bottom-auto sm:mx-auto sm:mt-[8vh] sm:h-auto sm:max-h-[84vh] sm:max-w-[600px] sm:rounded-lg sm:border sm:border-line"
    >
      <div className="flex h-14 shrink-0 items-center border-b border-line px-2">
        <button type="button" onClick={close} aria-label="Close" className="icon-btn">
          <X className="size-5" strokeWidth={1.8} />
        </button>
        <h2 className="ml-2 text-[17px] font-semibold tracking-[-0.02em]">{replyTo ? "Reply" : quote ? "Quote" : "New post"}</h2>
      </div>
      <Composer variant="dialog" replyTo={replyTo} quote={quote} autoFocus onDirtyChange={setDirty} onPosted={onClose} />
    </dialog>
  );
}
