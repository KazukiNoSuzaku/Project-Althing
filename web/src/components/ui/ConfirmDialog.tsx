import { useEffect, useRef } from "react";

import { Button } from "./Button";
import { openModal } from "../../lib/dialog";

interface ConfirmDialogProps {
  title: string;
  description: string;
  confirmLabel: string;
  danger?: boolean;
  busy?: boolean;
  onConfirm: () => void;
  onCancel: () => void;
}

/** A small modal question with one action and a way out. */
export function ConfirmDialog({ title, description, confirmLabel, danger, busy, onConfirm, onCancel }: ConfirmDialogProps) {
  const ref = useRef<HTMLDialogElement>(null);
  useEffect(() => openModal(ref.current), []);

  return (
    <dialog
      ref={ref}
      aria-labelledby="confirm-title"
      onCancel={(event) => {
        event.preventDefault();
        onCancel();
      }}
      onClick={(event) => {
        event.stopPropagation();
        if (event.target === ref.current) onCancel(); // backdrop click
      }}
      className="m-auto w-[calc(100%-2rem)] max-w-[340px] rounded-lg border border-line bg-elevated p-6 text-fg"
    >
      <h2 id="confirm-title" className="text-[22px] leading-tight font-semibold tracking-[-0.03em]">
        {title}
      </h2>
      <p className="mt-2 text-[15px] text-muted">{description}</p>
      <Button variant={danger ? "danger" : "primary"} className="mt-6 w-full" loading={busy} onClick={onConfirm}>
        {confirmLabel}
      </Button>
      <Button variant="secondary" className="mt-2 w-full" onClick={onCancel} data-autofocus>
        Cancel
      </Button>
    </dialog>
  );
}
