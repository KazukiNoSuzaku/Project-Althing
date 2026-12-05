import { CircleAlert } from "lucide-react";
import { useState, type FormEvent } from "react";
import { Link, useSearchParams } from "react-router";

import { ApiError } from "../../api/client";
import { Button } from "../../components/ui/Button";
import { TextField } from "../../components/ui/TextField";
import { AuthLayout } from "./AuthLayout";
import { PasswordField } from "./PasswordField";
import { safeNext, useLogin } from "./session";

export function LoginPage() {
  const [params] = useSearchParams();
  const login = useLogin(safeNext(params.get("next")));
  const [form, setForm] = useState({ login: "", password: "" });
  const [attempt, setAttempt] = useState(0);

  const error = login.error instanceof ApiError ? login.error.message : login.error ? "Something went wrong." : null;

  function submit(event: FormEvent) {
    event.preventDefault();
    if (!form.login.trim() || !form.password) return;
    setAttempt((n) => n + 1);
    login.mutate(form);
  }

  return (
    <AuthLayout title="Welcome back" subtitle="Log in to see what's happening.">
      <form onSubmit={submit} noValidate>
        {error && (
          // Re-keyed per attempt so the shake replays on every failed try.
          <div key={attempt} role="alert" className="shake mb-5 flex gap-2 rounded-lg bg-danger/10 p-3 text-sm text-danger">
            <CircleAlert className="size-5 shrink-0" />
            {error}
          </div>
        )}
        <TextField
          label="Username or email"
          value={form.login}
          onChange={(e) => setForm({ ...form, login: e.target.value })}
          autoComplete="username"
          autoCapitalize="none"
          spellCheck={false}
          autoFocus
          required
        />
        <PasswordField
          value={form.password}
          onChange={(e) => setForm({ ...form, password: e.target.value })}
          autoComplete="current-password"
          required
        />
        <Button
          type="submit"
          size="lg"
          variant="inverted"
          className="mt-2 w-full"
          loading={login.isPending}
          disabled={!form.login.trim() || !form.password}
        >
          Log in
        </Button>
      </form>
      <p className="mt-8 text-center text-muted">
        New to Althing?{" "}
        <Link to="/signup" className="font-semibold text-accent hover:underline">
          Create an account
        </Link>
      </p>
    </AuthLayout>
  );
}
