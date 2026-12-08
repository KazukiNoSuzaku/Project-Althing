import { useMutation, useQueryClient } from "@tanstack/react-query";

import { ApiError, api } from "../../api/client";
import { useToast } from "../../components/ui/Toaster";
import { applyProfileUpdate, postKeys } from "../posts/queries";

export const safetyKeys = {
  mutedWords: ["safety", "muted-words"] as const,
  mutedAccounts: ["safety", "muted-accounts"] as const,
};

/**
 * Mute or unmute an account. Muting is quiet: they aren't told, and their
 * posts and notifications stop showing up. A toast offers to undo.
 */
export function useMute(username: string) {
  const queryClient = useQueryClient();
  const toast = useToast();
  const mutation = useMutation({
    mutationFn: (mute: boolean) => (mute ? api.mute(username) : api.unmute(username)),
    onSuccess: (profile, mute) => {
      applyProfileUpdate(queryClient, profile);
      void queryClient.invalidateQueries({ queryKey: postKeys.all });
      void queryClient.invalidateQueries({ queryKey: ["notifications"] });
      void queryClient.invalidateQueries({ queryKey: safetyKeys.mutedAccounts });
      toast(
        mute ? `Muted @${profile.username}` : `Unmuted @${profile.username}`,
        "info",
        mute ? { label: "Undo", onClick: () => mutation.mutate(false) } : undefined,
      );
    },
    onError: (error) => toast(error instanceof ApiError ? error.message : "Couldn't do that. Try again.", "error"),
  });
  return mutation;
}

/** After the muted words change, every list may show different posts. */
export function useMutedWordsChanged() {
  const queryClient = useQueryClient();
  return () => {
    void queryClient.invalidateQueries({ queryKey: safetyKeys.mutedWords });
    void queryClient.invalidateQueries({ queryKey: postKeys.all });
  };
}
