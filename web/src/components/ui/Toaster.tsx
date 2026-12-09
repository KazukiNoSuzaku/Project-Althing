import { createContext, useCallback, useContext, useRef, useState, type ReactNode } from "react";

import { Mark } from "./Logo";

type Tone = "success" | "error" | "info";

export interface ToastAction {
  label: string;
  onClick: () => void;
}

interface Toast {
  id: number;
  message: string;
  tone: Tone;
  action?: ToastAction;
}

/** `durationMs` defaults to 4 s; give more when the action needs time (Undo). */
type ShowToast = (message: string, tone?: Tone, action?: ToastAction, durationMs?: number) => void;

const ToastContext = createContext<ShowToast | null>(null);

const DURATION_MS = 4000;

/** Short, non-blocking messages, bottom-left on desktop, above the tab bar on phones. */
export function ToastProvider({ children }: { children: ReactNode }) {
  const [toasts, setToasts] = useState<Toast[]>([]);
  const nextId = useRef(1);

  const show = useCallback<ShowToast>((message, tone = "info", action, durationMs = DURATION_MS) => {
    const id = nextId.current++;
    setToasts((current) => [...current.slice(-2), { id, message, tone, action }]);
    window.setTimeout(() => setToasts((current) => current.filter((t) => t.id !== id)), durationMs);
  }, []);

  return (
    <ToastContext.Provider value={show}>
      {children}
      <div
        aria-live="polite"
        className="toasts pointer-events-none fixed inset-x-4 bottom-20 z-50 flex flex-col items-start gap-2 sm:inset-x-auto sm:bottom-6 sm:left-6"
      >
        {toasts.map((toast) => (
          <div
            key={toast.id}
            role={toast.tone === "error" ? "alert" : "status"}
            className="enter flex max-w-sm items-center gap-3 rounded-md bg-fg py-3 pr-5 pl-4 text-[15px] font-medium text-bg"
          >
            {toast.tone === "error" ? (
              <span aria-hidden className="size-2 shrink-0 bg-danger" />
            ) : (
              <Mark className="size-2" />
            )}
            {toast.message}
            {toast.action && (
              <button
                type="button"
                onClick={() => {
                  toast.action?.onClick();
                  setToasts((current) => current.filter((t) => t.id !== toast.id));
                }}
                className="pointer-events-auto ml-3 font-semibold text-accent underline-offset-4 hover:underline"
              >
                {toast.action.label}
              </button>
            )}
          </div>
        ))}
      </div>
    </ToastContext.Provider>
  );
}

export function useToast(): ShowToast {
  const show = useContext(ToastContext);
  if (!show) throw new Error("useToast must be used inside <ToastProvider>");
  return show;
}
