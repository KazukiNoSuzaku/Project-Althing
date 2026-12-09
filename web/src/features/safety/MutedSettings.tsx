import { useInfiniteQuery, useMutation, useQuery } from "@tanstack/react-query";
import { X } from "lucide-react";
import { useState } from "react";
import { Link } from "react-router";

import { ApiError, api, type ListedProfile } from "../../api/client";
import { Avatar } from "../../components/ui/Avatar";
import { Button } from "../../components/ui/Button";
import { Skeleton } from "../../components/ui/Skeleton";
import { useToast } from "../../components/ui/Toaster";
import { safetyKeys, useMute, useMutedWordsChanged } from "./queries";

/** Words and phrases that hide posts from feeds. */
export function MutedWords() {
  const toast = useToast();
  const changed = useMutedWordsChanged();
  const [word, setWord] = useState("");
  const [error, setError] = useState<string | null>(null);
  const words = useQuery({ queryKey: safetyKeys.mutedWords, queryFn: api.mutedWords });

  const add = useMutation({
    mutationFn: (value: string) => api.muteWord(value),
    onSuccess: () => {
      setWord("");
      setError(null);
      changed();
    },
    onError: (e) => setError(e instanceof ApiError ? (e.fields[0]?.message ?? e.message) : "Couldn't add that. Try again."),
  });
  const remove = useMutation({
    mutationFn: (value: string) => api.unmuteWord(value),
    onSuccess: changed,
    onError: () => toast("Couldn't remove that word. Try again.", "error"),
  });

  return (
    <>
      <form
        className="flex gap-2"
        onSubmit={(e) => {
          e.preventDefault();
          // Always clickable (a faded button looked broken); empty is explained instead.
          if (word.trim()) add.mutate(word.trim());
          else {
            setError("Enter a word or phrase to mute.");
            document.getElementById("muted-word")?.focus();
          }
        }}
      >
        <label htmlFor="muted-word" className="sr-only">
          Word or phrase to mute
        </label>
        <input
          id="muted-word"
          value={word}
          onChange={(e) => {
            setWord(e.target.value);
            setError(null);
          }}
          placeholder="Word, phrase or #hashtag"
          maxLength={100}
          aria-invalid={Boolean(error) || undefined}
          aria-describedby={error ? "muted-word-error" : undefined}
          className="h-11 min-w-0 flex-1 rounded-sm border border-line-strong bg-elevated px-3.5 text-[15px] outline-none placeholder:text-faint focus:border-accent"
        />
        <Button type="submit" variant="secondary" loading={add.isPending}>
          Mute
        </Button>
      </form>
      {error && (
        <p id="muted-word-error" role="alert" className="mt-2 text-[13px] font-medium text-danger">
          {error}
        </p>
      )}

      {words.isPending ? (
        <Skeleton className="mt-5 h-10 w-full" />
      ) : words.data && words.data.items.length > 0 ? (
        <ul className="mt-5 flex flex-wrap gap-2" aria-label="Muted words">
          {words.data.items.map(({ word: muted }) => (
            <li key={muted} className="flex h-9 items-center gap-1 rounded-sm border border-line-strong pr-1 pl-3 text-[14px] font-medium">
              {muted}
              <button
                type="button"
                aria-label={`Unmute “${muted}”`}
                onClick={() => remove.mutate(muted)}
                className="grid size-7 place-items-center rounded-[2px] text-muted hover:bg-surface hover:text-fg"
              >
                <X className="size-3.5" strokeWidth={2.2} />
              </button>
            </li>
          ))}
        </ul>
      ) : (
        <p className="mt-4 text-[14px] text-faint">No muted words.</p>
      )}
    </>
  );
}

/** Accounts you've muted, with a way to unmute each. */
export function MutedAccounts() {
  const query = useInfiniteQuery({
    queryKey: safetyKeys.mutedAccounts,
    queryFn: ({ pageParam }) => api.mutedAccounts(pageParam),
    initialPageParam: null as string | null,
    getNextPageParam: (page) => page.next_cursor,
  });
  const items = query.data?.pages.flatMap((page) => page.items) ?? [];

  if (query.isPending) return <Skeleton className="h-14 w-full" />;
  if (items.length === 0) return <p className="text-[14px] text-faint">You haven't muted anyone.</p>;
  return (
    <>
      <ul className="border-t border-line" aria-label="Muted accounts">
        {items.map((item) => (
          <MutedAccount key={item.profile.id} item={item} />
        ))}
      </ul>
      {query.hasNextPage && (
        <Button variant="ghost" className="mt-3" loading={query.isFetchingNextPage} onClick={() => void query.fetchNextPage()}>
          Show more
        </Button>
      )}
    </>
  );
}

function MutedAccount({ item }: { item: ListedProfile }) {
  const mute = useMute(item.profile.username);
  return (
    <li className="flex items-center gap-3 border-b border-line py-3">
      <Avatar user={item.profile} className="size-9" />
      <Link to={`/${item.profile.username}`} className="min-w-0 flex-1 leading-tight">
        <span className="block truncate text-[15px] font-semibold hover:underline underline-offset-4">{item.profile.display_name}</span>
        <span className="block truncate text-[13px] text-muted">@{item.profile.username}</span>
      </Link>
      <Button size="sm" variant="secondary" loading={mute.isPending} onClick={() => mute.mutate(false)}>
        Unmute
      </Button>
    </li>
  );
}
