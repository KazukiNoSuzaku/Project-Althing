import { useMutation, useQuery, useQueryClient, type QueryClient } from "@tanstack/react-query";

import { ApiError, api, type StoryGroup, type StoryTray } from "../../api/client";
import { useToast } from "../../components/ui/Toaster";

export const storyKeys = {
  all: ["stories"] as const,
  tray: ["stories", "tray"] as const,
  user: (username: string) => ["stories", "user", username.toLowerCase()] as const,
  viewers: (id: string) => ["stories", "viewers", id] as const,
};

/** Your stories and those of people you follow: unseen first. */
export function useStoryTray() {
  return useQuery({ queryKey: storyKeys.tray, queryFn: api.stories, staleTime: 60_000 });
}

/** One account's live stories, for the ring around their avatar. */
export function useUserStories(username: string, enabled = true) {
  return useQuery({ queryKey: storyKeys.user(username), queryFn: () => api.userStories(username), enabled });
}

/**
 * Marks a story seen in every cached copy at once (the tray keeps its order
 * until the viewer closes, so groups don't jump around under the user).
 */
export function markSeenInCache(queryClient: QueryClient, storyId: string) {
  const patch = (group: StoryGroup): StoryGroup => {
    if (!group.stories.some((story) => story.id === storyId)) return group;
    const stories = group.stories.map((story) => (story.id === storyId ? { ...story, seen: true } : story));
    return { ...group, stories, all_seen: stories.every((story) => story.seen) };
  };
  queryClient.setQueryData<StoryTray>(storyKeys.tray, (tray) => tray && { items: tray.items.map(patch) });
  queryClient.setQueriesData<StoryGroup | null>({ queryKey: ["stories", "user"] }, (group) => group && patch(group));
}

export function useMarkSeen() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: (id: string) => api.viewStory(id),
    onMutate: (id) => markSeenInCache(queryClient, id),
  });
}

export function useCreateStory(onCreated: () => void) {
  const queryClient = useQueryClient();
  const toast = useToast();
  return useMutation({
    mutationFn: ({ image, caption }: { image: Blob; caption: string }) => api.createStory(image, caption),
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: storyKeys.all });
      toast("Story shared");
      onCreated();
    },
    onError: (error) =>
      toast(error instanceof ApiError ? error.message : "Couldn't share your story. Try again.", "error"),
  });
}

export function useDeleteStory(onDeleted: (id: string) => void) {
  const queryClient = useQueryClient();
  const toast = useToast();
  return useMutation({
    mutationFn: (id: string) => api.deleteStory(id),
    onSuccess: (_, id) => {
      void queryClient.invalidateQueries({ queryKey: storyKeys.all });
      toast("Story deleted");
      onDeleted(id);
    },
    onError: () => toast("Couldn't delete that story. Try again.", "error"),
  });
}
