import clsx from "clsx";
import { Hash, Search } from "lucide-react";
import { useId, useRef, useState } from "react";
import { useNavigate } from "react-router";

import { Avatar } from "../../components/ui/Avatar";
import { useDebouncedValue } from "../../lib/useDebouncedValue";
import { postCount, useSearchSuggestions } from "./queries";

type Option =
  | { kind: "search"; key: string; q: string }
  | { kind: "tag"; key: string; tag: string; count: number }
  | { kind: "person"; key: string; username: string; name: string; avatar: string | null };

/**
 * The search field of the right rail. Suggests hashtags and people while
 * you type (arrow keys to move, Enter to open); Enter on the text itself
 * opens the full results on Explore.
 */
export function SearchBox() {
  const navigate = useNavigate();
  const listId = useId();
  const input = useRef<HTMLInputElement>(null);
  const [text, setText] = useState("");
  const [open, setOpen] = useState(false);
  const [highlight, setHighlight] = useState(0);
  const q = text.trim();
  const debounced = useDebouncedValue(q, 120);
  const suggestions = useSearchSuggestions(debounced);

  const options: Option[] = [];
  if (q) {
    options.push({ kind: "search", key: "search", q });
    for (const tag of suggestions.data?.hashtags ?? []) {
      options.push({ kind: "tag", key: `#${tag.tag}`, tag: tag.tag, count: Number(tag.post_count) });
    }
    for (const person of suggestions.data?.people ?? []) {
      options.push({
        kind: "person",
        key: `@${person.id}`,
        username: person.username,
        name: person.display_name,
        avatar: person.avatar_url,
      });
    }
  }
  const showList = open && options.length > 0;
  const active = Math.min(highlight, options.length - 1);

  function choose(option: Option | undefined) {
    if (!option) return;
    setOpen(false);
    input.current?.blur();
    switch (option.kind) {
      case "search":
        navigate(`/explore?q=${encodeURIComponent(option.q)}`);
        break;
      case "tag":
        navigate(`/explore?q=${encodeURIComponent(`#${option.tag}`)}`);
        break;
      case "person":
        navigate(`/${option.username}`);
        break;
    }
    setText("");
  }

  return (
    <div className="relative w-full">
      <label className="relative block">
        <span className="sr-only">Search Althing</span>
        <Search className="pointer-events-none absolute top-1/2 left-3 size-4 -translate-y-1/2 text-muted" strokeWidth={1.8} />
        <input
          ref={input}
          type="search"
          role="combobox"
          aria-expanded={showList}
          aria-controls={listId}
          aria-autocomplete="list"
          aria-activedescendant={showList ? `${listId}-${active}` : undefined}
          value={text}
          placeholder="Search"
          autoComplete="off"
          enterKeyHint="search"
          onChange={(e) => {
            setText(e.target.value);
            setHighlight(0);
            setOpen(true);
          }}
          onFocus={() => setOpen(true)}
          onBlur={() => setOpen(false)}
          onKeyDown={(e) => {
            if (e.key === "ArrowDown" && options.length > 0) {
              e.preventDefault();
              setOpen(true);
              setHighlight((active + 1) % options.length);
            } else if (e.key === "ArrowUp" && options.length > 0) {
              e.preventDefault();
              setHighlight((active - 1 + options.length) % options.length);
            } else if (e.key === "Enter" && q) {
              e.preventDefault();
              choose(showList ? options[active] : { kind: "search", key: "search", q });
            } else if (e.key === "Escape") {
              if (showList) setOpen(false);
              else setText("");
            }
          }}
          className="h-10 w-full rounded-sm border border-line bg-transparent pr-3 pl-9 text-[15px] outline-none transition-[border-color,box-shadow] duration-150 placeholder:text-muted focus:border-accent focus:shadow-[0_0_0_3px_var(--accent-soft)] focus-visible:outline-none"
        />
      </label>

      {showList && (
        <ul
          id={listId}
          role="listbox"
          aria-label="Suggestions"
          className="enter absolute inset-x-0 top-full z-30 mt-1 max-h-[420px] overflow-y-auto rounded-lg border border-line bg-elevated p-1"
          // Keep focus in the input while clicking an option.
          onMouseDown={(e) => e.preventDefault()}
        >
          {options.map((option, index) => (
            <li
              key={option.key}
              id={`${listId}-${index}`}
              role="option"
              aria-selected={index === active}
              onMouseEnter={() => setHighlight(index)}
              onClick={() => choose(option)}
              className={clsx(
                "flex cursor-pointer items-center gap-3 rounded-md px-3 py-2",
                index === active && "bg-surface",
                option.kind === "search" && options.length > 1 && "mb-1",
              )}
            >
              {option.kind === "search" && (
                <>
                  <Search className="size-4 shrink-0 text-muted" strokeWidth={1.8} />
                  <span className="min-w-0 truncate text-[15px]">
                    Search for <span className="font-semibold">“{option.q}”</span>
                  </span>
                </>
              )}
              {option.kind === "tag" && (
                <>
                  <span className="grid size-9 shrink-0 place-items-center rounded-sm bg-surface text-muted">
                    <Hash className="size-4" strokeWidth={1.9} />
                  </span>
                  <span className="min-w-0 leading-tight">
                    <span className="block truncate text-[15px] font-semibold">#{option.tag}</span>
                    <span className="block text-[13px] text-muted">{postCount(option.count)}</span>
                  </span>
                </>
              )}
              {option.kind === "person" && (
                <>
                  <Avatar
                    user={{ username: option.username, display_name: option.name, avatar_url: option.avatar }}
                    className="size-9"
                  />
                  <span className="min-w-0 leading-tight">
                    <span className="block truncate text-[15px] font-semibold">{option.name}</span>
                    <span className="block truncate text-[13px] text-muted">@{option.username}</span>
                  </span>
                </>
              )}
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}
