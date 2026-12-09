import { keepPreviousData, useQuery } from "@tanstack/react-query";
import clsx from "clsx";
import { Hash } from "lucide-react";
import { useId, useState, type KeyboardEvent, type RefObject } from "react";

import { api } from "../../api/client";
import { Avatar } from "../../components/ui/Avatar";
import { postCount } from "../discovery/queries";
import { useDebouncedValue } from "../../lib/useDebouncedValue";

/** "@ada" or "#rus" right before the caret, not inside a word or URL. */
const TOKEN = /(?:^|[^\p{L}\p{N}_@#&/])([@#])([\p{L}\p{N}_]{1,30})$/u;

interface Token {
  trigger: "@" | "#";
  query: string;
  /** Index of the trigger character. */
  start: number;
}

function tokenBefore(text: string, caret: number): Token | null {
  const match = TOKEN.exec(text.slice(0, caret));
  if (!match) return null;
  const trigger = match[1] as "@" | "#";
  const query = match[2]!;
  if (trigger === "#" && /^\p{N}+$/u.test(query)) return null;
  return { trigger, query, start: caret - query.length - 1 };
}

interface Option {
  value: string;
  label: string;
  detail: string;
  avatar?: { username: string; display_name: string; avatar_url: string | null };
}

/**
 * Suggests people after '@' and hashtags after '#' as you type in a
 * textarea. Arrow keys move, Enter or Tab inserts, Escape dismisses.
 *
 * Returns the textarea props to spread (it must be controlled by `text`)
 * and the popover to render under it.
 */
export function useMentionAutocomplete({
  text,
  setText,
  textarea,
}: {
  text: string;
  setText: (text: string) => void;
  textarea: RefObject<HTMLTextAreaElement | null>;
}) {
  const listId = useId();
  const [caret, setCaret] = useState(0);
  const [highlight, setHighlight] = useState(0);
  // The token start the user dismissed with Escape (until they move on).
  const [dismissed, setDismissed] = useState<number | null>(null);

  const token = tokenBefore(text, caret);
  const debounced = useDebouncedValue(token ? `${token.trigger}${token.query}` : "", 120);
  const trigger = debounced[0];
  const query = debounced.slice(1);

  const results = useQuery({
    queryKey: ["compose-autocomplete", debounced],
    queryFn: async (): Promise<Option[]> => {
      if (trigger === "@") {
        const people = await api.people(query);
        return people.items.map((person) => ({
          value: person.username,
          label: person.display_name,
          detail: `@${person.username}`,
          avatar: person,
        }));
      }
      const tags = await api.hashtags(query);
      return tags.items.map((tag) => ({ value: tag.tag, label: `#${tag.tag}`, detail: postCount(Number(tag.post_count)) }));
    },
    enabled: Boolean(debounced),
    placeholderData: keepPreviousData,
    staleTime: 30_000,
  });

  // Only show results for the token being typed (not a stale one).
  const options = token && debounced[0] === token.trigger ? (results.data ?? []) : [];
  const open = Boolean(token) && options.length > 0 && dismissed !== token?.start;
  const active = Math.min(highlight, Math.max(options.length - 1, 0));

  function syncCaret() {
    const element = textarea.current;
    if (element) setCaret(element.selectionStart ?? 0);
  }

  function insert(option: Option | undefined) {
    if (!option || !token) return;
    const before = text.slice(0, token.start);
    const after = text.slice(caret);
    const inserted = `${token.trigger}${option.value}${after.startsWith(" ") ? "" : " "}`;
    const next = before + inserted + after;
    const position = before.length + inserted.length + (after.startsWith(" ") ? 1 : 0);
    setText(next);
    setCaret(position);
    setHighlight(0);
    requestAnimationFrame(() => {
      textarea.current?.focus();
      textarea.current?.setSelectionRange(position, position);
    });
  }

  function onKeyDown(event: KeyboardEvent<HTMLTextAreaElement>) {
    if (!open || event.metaKey || event.ctrlKey || event.altKey) return;
    if (event.key === "ArrowDown") {
      event.preventDefault();
      setHighlight((active + 1) % options.length);
    } else if (event.key === "ArrowUp") {
      event.preventDefault();
      setHighlight((active - 1 + options.length) % options.length);
    } else if (event.key === "Enter" || event.key === "Tab") {
      event.preventDefault();
      insert(options[active]);
    } else if (event.key === "Escape") {
      // Close the list, not the dialog the composer may be in.
      event.preventDefault();
      event.stopPropagation();
      setDismissed(token?.start ?? null);
    }
  }

  // A textarea keeps its textbox role (combobox isn't allowed on it); the
  // textbox properties below still tie it to the suggestion list.
  const inputProps = {
    "aria-autocomplete": "list" as const,
    "aria-controls": open ? listId : undefined,
    "aria-activedescendant": open ? `${listId}-${active}` : undefined,
    onKeyDown,
    onSelect: syncCaret,
    onKeyUp: syncCaret,
    onClick: syncCaret,
  };

  const popover = open ? (
    <ul
      id={listId}
      role="listbox"
      aria-label={token?.trigger === "@" ? "People" : "Hashtags"}
      className="enter absolute top-full left-0 z-30 mt-1 max-h-[min(18rem,40dvh)] w-72 max-w-full overflow-y-auto rounded-lg border border-line bg-elevated p-1"
      onMouseDown={(e) => e.preventDefault()}
    >
      {options.map((option, index) => (
        <li
          key={option.value}
          id={`${listId}-${index}`}
          role="option"
          aria-selected={index === active}
          onMouseEnter={() => setHighlight(index)}
          onClick={() => insert(option)}
          className={clsx("flex cursor-pointer items-center gap-3 rounded-md px-3 py-2", index === active && "bg-surface")}
        >
          {option.avatar ? (
            <Avatar user={option.avatar} className="size-8" />
          ) : (
            <span className="grid size-8 shrink-0 place-items-center rounded-sm bg-surface text-muted">
              <Hash className="size-4" strokeWidth={1.9} />
            </span>
          )}
          <span className="min-w-0 leading-tight">
            <span className="block truncate text-[15px] font-semibold">{option.label}</span>
            <span className="block truncate text-[13px] text-muted">{option.detail}</span>
          </span>
        </li>
      ))}
    </ul>
  ) : null;

  return { inputProps, popover, syncCaret };
}
