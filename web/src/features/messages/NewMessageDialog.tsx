import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import clsx from "clsx";
import { Check, Search, X } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { useNavigate } from "react-router";

import { ApiError, api, type AuthorView, type ConversationView } from "../../api/client";
import { Avatar } from "../../components/ui/Avatar";
import { Button } from "../../components/ui/Button";
import { Spinner } from "../../components/ui/Spinner";
import { messageKeys } from "./queries";
import { openModal } from "../../lib/dialog";

/** Most people in a group, the creator included (as on the server). */
const MAX_GROUP_MEMBERS = 32;

function useDebounced<T>(value: T, ms: number): T {
  const [debounced, setDebounced] = useState(value);
  useEffect(() => {
    const timer = window.setTimeout(() => setDebounced(value), ms);
    return () => window.clearTimeout(timer);
  }, [value, ms]);
  return debounced;
}

/**
 * Pick people to message. One person opens your conversation with them;
 * two or more start a group. With `addTo`, adds people to that group.
 */
export function NewMessageDialog({ onClose, addTo }: { onClose: () => void; addTo?: ConversationView }) {
  const ref = useRef<HTMLDialogElement>(null);
  const input = useRef<HTMLInputElement>(null);
  const navigate = useNavigate();
  const queryClient = useQueryClient();
  const [query, setQuery] = useState("");
  const [selected, setSelected] = useState<AuthorView[]>([]);
  const [title, setTitle] = useState("");
  const debounced = useDebounced(query.trim(), 150);
  useEffect(() => openModal(ref.current), []);

  const existing = new Set(addTo?.members.filter((m) => m.state !== "left").map((m) => m.user.id));
  const room = MAX_GROUP_MEMBERS - 1 - (addTo ? existing.size - 1 : 0);

  const people = useQuery({
    queryKey: ["people", debounced],
    queryFn: () => api.people(debounced),
    placeholderData: (previous) => previous,
    staleTime: 30_000,
  });
  const results = (people.data?.items ?? []).filter((person) => !existing.has(person.id));

  const submit = useMutation({
    mutationFn: async () => {
      const usernames = selected.map((person) => person.username);
      return addTo
        ? api.addMembers(addTo.id, usernames)
        : api.openConversation({ usernames, title: selected.length > 1 ? title : "" });
    },
    onSuccess: (conversation) => {
      queryClient.setQueryData(messageKeys.conversation(conversation.id), conversation);
      void queryClient.invalidateQueries({ queryKey: messageKeys.lists });
      onClose();
      if (!addTo) navigate(`/messages/${conversation.id}`);
    },
  });

  const toggle = (person: AuthorView) => {
    setSelected((current) =>
      current.some((p) => p.id === person.id)
        ? current.filter((p) => p.id !== person.id)
        : current.length >= room
          ? current
          : [...current, person],
    );
    setQuery("");
    input.current?.focus();
  };

  const error = submit.error instanceof ApiError ? submit.error.message : submit.error ? "Something went wrong." : null;
  const label = addTo ? "Add" : selected.length > 1 ? "Start group" : "Chat";

  return (
    <dialog
      ref={ref}
      aria-labelledby="new-message-title"
      onCancel={(event) => {
        event.preventDefault();
        onClose();
      }}
      onClick={(event) => {
        if (event.target === ref.current) onClose();
      }}
      className="m-auto flex h-[min(640px,calc(100dvh-2rem))] w-[calc(100%-1.5rem)] max-w-[520px] flex-col overflow-hidden rounded-lg border border-line bg-elevated p-0 text-fg backdrop:bg-overlay"
    >
      <div className="flex h-14 shrink-0 items-center gap-2 border-b border-line px-3">
        <button type="button" aria-label="Close" onClick={onClose} className="icon-btn size-9">
          <X className="size-5" strokeWidth={1.9} />
        </button>
        <h2 id="new-message-title" className="flex-1 text-[18px] font-semibold tracking-[-0.025em]">
          {addTo ? "Add people" : "New message"}
        </h2>
        <Button size="sm" disabled={selected.length === 0} loading={submit.isPending} onClick={() => submit.mutate()}>
          {label}
        </Button>
      </div>

      <div className="flex flex-wrap items-center gap-1.5 border-b border-line px-4 py-2.5">
        <Search className="size-4 shrink-0 text-muted" strokeWidth={1.8} />
        {selected.map((person) => (
          <button
            key={person.id}
            type="button"
            onClick={() => toggle(person)}
            aria-label={`Remove ${person.display_name}`}
            className="flex h-7 items-center gap-1.5 rounded-sm bg-surface pr-2 pl-1 text-[13px] font-medium hover:bg-surface-hover"
          >
            <Avatar user={person} className="size-5" />
            {person.display_name}
            <X className="size-3.5 text-muted" />
          </button>
        ))}
        <input
          ref={input}
          data-autofocus
          value={query}
          onChange={(event) => setQuery(event.target.value)}
          onKeyDown={(event) => {
            if (event.key === "Backspace" && query === "" && selected.length > 0) {
              setSelected((current) => current.slice(0, -1));
            }
            if (event.key === "Enter" && results[0] && query.trim()) {
              event.preventDefault();
              toggle(results[0]);
            }
          }}
          placeholder={selected.length ? "Add someone else" : "Search people"}
          aria-label="Search people"
          className="h-8 min-w-[10ch] flex-1 bg-transparent text-[15px] outline-none placeholder:text-faint"
        />
      </div>

      {!addTo && selected.length > 1 && (
        <label className="flex items-center gap-3 border-b border-line px-4 py-2.5">
          <span className="text-[13px] font-medium text-muted">Group name</span>
          <input
            value={title}
            maxLength={50}
            onChange={(event) => setTitle(event.target.value)}
            placeholder="Optional"
            className="h-8 flex-1 bg-transparent text-[15px] outline-none placeholder:text-faint"
          />
        </label>
      )}

      {error && (
        <p role="alert" className="border-b border-line bg-accent-soft/50 px-4 py-2.5 text-[14px] text-danger">
          {error}
        </p>
      )}

      <div className="min-h-0 flex-1 overflow-y-auto">
        {!debounced && results.length > 0 && (
          <p className="px-4 pt-3 pb-1 text-[12px] font-semibold tracking-[0.06em] text-muted uppercase">People you follow</p>
        )}
        {people.isPending ? (
          <div className="grid h-24 place-items-center">
            <Spinner className="size-5 text-muted" />
          </div>
        ) : results.length === 0 ? (
          <p className="px-4 py-6 text-[15px] text-muted">
            {debounced ? `No one matches “${debounced}”.` : "Search for someone by name or @username."}
          </p>
        ) : (
          <ul role="listbox" aria-multiselectable aria-label="People">
            {results.map((person) => {
              const isSelected = selected.some((p) => p.id === person.id);
              return (
                <li key={person.id} role="option" aria-selected={isSelected}>
                  <button
                    type="button"
                    onClick={() => toggle(person)}
                    className={clsx(
                      "flex w-full items-center gap-3 px-4 py-2.5 text-left transition-colors duration-150 hover:bg-surface",
                      isSelected && "bg-surface/70",
                    )}
                  >
                    <Avatar user={person} className="size-10" />
                    <span className="min-w-0 flex-1">
                      <span className="block truncate text-[15px] font-semibold">{person.display_name}</span>
                      <span className="block truncate text-[14px] text-muted">@{person.username}</span>
                    </span>
                    <span
                      aria-hidden
                      className={clsx(
                        "grid size-5 place-items-center rounded-sm border",
                        isSelected ? "border-fg bg-fg text-bg" : "border-line-strong",
                      )}
                    >
                      {isSelected && <Check className="size-3.5" strokeWidth={3} />}
                    </span>
                  </button>
                </li>
              );
            })}
          </ul>
        )}
      </div>
    </dialog>
  );
}
