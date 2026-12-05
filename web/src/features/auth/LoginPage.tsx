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
    <AuthLayout title="Log in" subtitle="Use your username or email address.">
      <form onSubmit={submit} noValidate>
        {error && (
          // Re-keyed per attempt so the shake replays on every failed try.
          <p key={attempt} role="alert" className="shake mb-6 border-l-2 border-danger py-1 pl-3 text-[15px] text-danger">
            {error}
          </p>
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
          className="mt-3 w-full"
          loading={login.isPending}
          disabled={!form.login.trim() || !form.password}
        >
          Log in
        </Button>
      </form>
      <p className="mt-10 border-t border-line pt-6 text-[15px] text-muted">
        No account yet?{" "}
        <Link to="/signup" className="link font-medium">
          Create one
        </Link>
      </p>
    </AuthLayout>
  );
}
