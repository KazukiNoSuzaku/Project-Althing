import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "react-router";

import { ApiError, api, type CurrentUser, type LoginRequest, type SignupRequest } from "../../api/client";

export const meQueryKey = ["auth", "me"] as const;
export const profileQueryKey = (username: string) => ["profile", username.toLowerCase()] as const;

/** The logged-in user, `null` when logged out. */
export function useCurrentUser() {
  return useQuery({
    queryKey: meQueryKey,
    queryFn: async (): Promise<CurrentUser | null> => {
      try {
        return await api.me();
      } catch (error) {
        if (error instanceof ApiError && error.status === 401) return null;
        throw error;
      }
    },
    staleTime: 5 * 60_000,
    retry: (count, error) => !(error instanceof ApiError && error.status < 500) && count < 2,
  });
}

/** The logged-in user inside routes guarded by <RequireAuth>. */
export function useMe(): CurrentUser {
  const { data } = useCurrentUser();
  if (!data) throw new Error("useMe() used outside <RequireAuth>");
  return data;
}

/** Only allow same-site relative redirects (prevents open-redirect attacks). */
export function safeNext(next: string | null): string {
  return next && next.startsWith("/") && !next.startsWith("//") ? next : "/";
}

function useSessionStarted() {
  const queryClient = useQueryClient();
  const navigate = useNavigate();
  return (user: CurrentUser, next: string) => {
    queryClient.setQueryData(meQueryKey, user);
    queryClient.setQueryData(profileQueryKey(user.profile.username), user.profile);
    navigate(next, { replace: true });
  };
}

export function useLogin(next: string) {
  const started = useSessionStarted();
  return useMutation({
    mutationFn: (body: LoginRequest) => api.login(body),
    onSuccess: (user) => started(user, next),
  });
}

export function useSignup() {
  const started = useSessionStarted();
  return useMutation({
    mutationFn: (body: SignupRequest) => api.signup(body),
    onSuccess: (user) => started(user, "/"),
  });
}

export function useLogout() {
  const queryClient = useQueryClient();
  const navigate = useNavigate();
  return useMutation({
    mutationFn: () => api.logout(),
    onSettled: () => {
      // Drop every cached query so nothing from this account leaks to the next.
      queryClient.clear();
      queryClient.setQueryData(meQueryKey, null);
      navigate("/login", { replace: true });
    },
  });
}
