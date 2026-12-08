import { useMutation } from "@tanstack/react-query";
import clsx from "clsx";
import { useEffect, useRef, useState } from "react";

import { ApiError, api, type ReportReasonView } from "../../api/client";
import { Button } from "../../components/ui/Button";
import { charCount } from "../../components/ui/TextField";
import { useToast } from "../../components/ui/Toaster";

const MAX_DETAILS = 500;

const REASONS: { id: ReportReasonView; label: string; hint: string }[] = [
  { id: "spam", label: "Spam", hint: "Misleading links, fake engagement, repeated posts" },
  { id: "harassment", label: "Harassment", hint: "Targeting, insulting or threatening someone" },
  { id: "hate", label: "Hate", hint: "Attacks on people for who they are" },
  { id: "violence", label: "Violence", hint: "Threats or glorifying violence" },
  { id: "self_harm", label: "Self-harm", hint: "Encouraging suicide or self-injury" },
  { id: "impersonation", label: "Impersonation", hint: "Pretending to be someone else" },
  { id: "other", label: "Something else", hint: "Tell us below" },
];

export type ReportTarget = { kind: "post"; id: string; username: string } | { kind: "user"; username: string };

/**
 * Report a post or an account to moderators. The person reported isn't
 * told who reported them. Reporting again replaces the earlier report.
 */
export function ReportDialog({ target, onClose }: { target: ReportTarget; onClose: () => void }) {
  const ref = useRef<HTMLDialogElement>(null);
  const toast = useToast();
  const [reason, setReason] = useState<ReportReasonView | null>(null);
  const [details, setDetails] = useState("");
  const [error, setError] = useState<string | null>(null);
  useEffect(() => ref.current?.showModal(), []);

  const submit = useMutation({
    mutationFn: () =>
      api.report({
        kind: target.kind,
        id: target.kind === "post" ? target.id : target.username,
        reason: reason ?? "other",
        details: details.trim(),
      }),
    onSuccess: () => {
      toast("Thanks. Our moderators will take a look.", "success");
      onClose();
    },
    onError: (e) => setError(e instanceof ApiError ? e.message : "Couldn't send the report. Try again."),
  });

  const length = charCount(details);
  const title = target.kind === "post" ? "Report post" : `Report @${target.username}`;

  return (
    <dialog
      ref={ref}
      aria-labelledby="report-title"
      onCancel={(e) => {
        e.preventDefault();
        onClose();
      }}
      onClick={(e) => {
        e.stopPropagation();
        if (e.target === ref.current) onClose();
      }}
      onKeyDown={(e) => e.stopPropagation()}
      className="m-auto w-[calc(100%-2rem)] max-w-[480px] rounded-lg border border-line bg-bg text-fg"
    >
      <form
        onSubmit={(e) => {
          e.preventDefault();
          if (reason) submit.mutate();
        }}
      >
        <div className="border-b border-line px-5 py-4">
          <h2 id="report-title" className="text-[19px] font-semibold tracking-[-0.025em]">
            {title}
          </h2>
          <p className="mt-1 text-[14px] text-muted">
            {target.kind === "post" ? `@${target.username} won't know who reported this.` : "They won't know who reported them."}
          </p>
        </div>

        <fieldset className="px-2 py-2">
          <legend className="sr-only">Why are you reporting this?</legend>
          {REASONS.map(({ id, label, hint }) => (
            <label
              key={id}
              className={clsx(
                "flex cursor-pointer items-start gap-3 rounded-sm px-3 py-2.5 hover:bg-surface",
                reason === id && "bg-surface",
              )}
            >
              <input
                type="radio"
                name="reason"
                value={id}
                checked={reason === id}
                onChange={() => setReason(id)}
                className="mt-1 size-4 accent-[var(--color-accent)]"
              />
              <span>
                <span className="block text-[15px] font-medium">{label}</span>
                <span className="block text-[13px] text-muted">{hint}</span>
              </span>
            </label>
          ))}
        </fieldset>

        <div className="px-5 pb-5">
          <div className="mb-2 flex items-baseline justify-between">
            <label htmlFor="report-details" className="label">
              Details <span className="font-normal text-faint">(optional)</span>
            </label>
            <span className={clsx("font-mono text-xs tnum", length > MAX_DETAILS ? "text-danger" : "text-faint")}>
              {length}/{MAX_DETAILS}
            </span>
          </div>
          <textarea
            id="report-details"
            value={details}
            onChange={(e) => setDetails(e.target.value)}
            rows={3}
            className="w-full resize-y rounded-md border border-line-strong bg-elevated px-3.5 py-2.5 text-[15px] leading-relaxed outline-none placeholder:text-faint focus:border-accent"
          />
          {error && (
            <p role="alert" className="mt-2 text-[13px] font-medium text-danger">
              {error}
            </p>
          )}
          <div className="mt-5 flex justify-end gap-2">
            <Button type="button" variant="secondary" onClick={onClose}>
              Cancel
            </Button>
            <Button type="submit" disabled={!reason || length > MAX_DETAILS} loading={submit.isPending}>
              Send report
            </Button>
          </div>
        </div>
      </form>
    </dialog>
  );
}
