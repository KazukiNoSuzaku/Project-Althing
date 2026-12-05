import type { ReactNode } from "react";
import { Navigate, useLocation, useSearchParams } from "react-router";

import { Button } from "../../components/ui/Button";
import { Logo } from "../../components/ui/Logo";
import { safeNext, useCurrentUser } from "./session";

/** Full-screen brand splash while the session is being checked. */
export function Splash() {
  return (
    <div className="grid min-h-dvh place-items-center" role="status" aria-label="Loading Althing">
      <Logo className="size-14 animate-shimmer" />
    </div>
  );
}

function SessionError({ retry }: { retry: () => void }) {
  return (
    <div className="grid min-h-dvh place-items-center px-6 text-center">
      <div>
        <Logo className="mx-auto mb-6 size-12" />
        <h1 className="text-2xl font-extrabold">Can't reach Althing</h1>
        <p className="mt-2 text-muted">Check your connection, then try again.</p>
        <Button className="mt-6" onClick={retry}>
          Try again
        </Button>
      </div>
    </div>
  );
}

/** Renders children only for logged-in users; otherwise sends them to log in. */
export function RequireAuth({ children }: { children: ReactNode }) {
  const { data: user, isPending, isError, refetch } = useCurrentUser();
  const location = useLocation();

  if (isPending) return <Splash />;
  if (isError) return <SessionError retry={() => void refetch()} />;
  if (!user) {
    const next = location.pathname === "/" ? "" : `?next=${encodeURIComponent(location.pathname)}`;
    return <Navigate to={`/login${next}`} replace />;
  }
  return children;
}

/** Login/signup pages: logged-in users are sent on to the app. */
export function GuestOnly({ children }: { children: ReactNode }) {
  const { data: user, isPending } = useCurrentUser();
  const [params] = useSearchParams();

  if (isPending) return <Splash />;
  if (user) return <Navigate to={safeNext(params.get("next"))} replace />;
  return children;
}
