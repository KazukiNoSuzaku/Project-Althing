import { keepPreviousData, useQuery } from "@tanstack/react-query";

import { api } from "../../api/client";

export const discoveryKeys = {
  all: ["discovery"] as const,
  suggest: (q: string) => ["discovery", "suggest", q] as const,
  search: (q: string, kind: string) => ["discovery", "search", kind, q] as const,
  hashtag: (tag: string) => ["discovery", "hashtag", tag] as const,
  hashtagPosts: (tag: string) => ["discovery", "hashtag-posts", tag] as const,
  trends: (limit: number) => ["discovery", "trends", limit] as const,
  accounts: (limit: number) => ["discovery", "accounts", limit] as const,
};

/** Trends change with each analytics snapshot (every ~10 minutes). */
export function useTrends(limit: number) {
  return useQuery({
    queryKey: discoveryKeys.trends(limit),
    queryFn: () => api.trends(limit),
    staleTime: 60_000,
    refetchInterval: 5 * 60_000,
  });
}

export function useSuggestedAccounts(limit: number) {
  return useQuery({
    queryKey: discoveryKeys.accounts(limit),
    queryFn: () => api.suggestedAccounts(limit),
    staleTime: 5 * 60_000,
  });
}

/** People and hashtags for a search box, keeping the last results while typing. */
export function useSearchSuggestions(q: string) {
  const query = q.trim();
  return useQuery({
    queryKey: discoveryKeys.suggest(query),
    queryFn: () => api.searchSuggestions(query),
    enabled: query.length > 0,
    placeholderData: keepPreviousData,
    staleTime: 30_000,
  });
}

/** The tag a query is about, if the query is exactly one hashtag ("#rust"). */
export function hashtagOf(q: string): string | null {
  const match = /^#([\p{L}\p{N}_]{1,64})$/u.exec(q.trim());
  return match && !/^\p{N}+$/u.test(match[1]!) ? match[1]!.toLowerCase() : null;
}

/** "1,234 posts" */
export function postCount(count: number): string {
  return `${count.toLocaleString()} ${count === 1 ? "post" : "posts"}`;
}
