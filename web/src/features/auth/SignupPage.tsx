import { useQuery } from "@tanstack/react-query";
import { CircleAlert, CircleCheck, CircleX } from "lucide-react";
import { useState, type FormEvent } from "react";
import { Link } from "react-router";

import { ApiError, api } from "../../api/client";
import { Button } from "../../components/ui/Button";
import { Spinner } from "../../components/ui/Spinner";
import { TextField } from "../../components/ui/TextField";
import { useDebouncedValue } from "../../lib/useDebouncedValue";
import { AuthLayout } from "./AuthLayout";
import { PasswordField } from "./PasswordField";
import { useSignup } from "./session";

type Field = "display_name" | "username" | "email" | "password";

export function SignupPage() {
  const signup = useSignup();
  const [form, setForm] = useState<Record<Field, string>>({
    display_name: "",
    username: "",
    email: "",
    password: "",
  });
  const [serverErrors, setServerErrors] = useState<Partial<Record<Field, string>>>({});
  const [generalError, setGeneralError] = useState<string | null>(null);

  const update = (field: Field) => (event: { target: { value: string } }) => {
    setForm((current) => ({ ...current, [field]: event.target.value }));
    // Clear a field's server error as soon as the user edits it.
    setServerErrors((current) => ({ ...current, [field]: undefined }));
  };

  const username = useUsernameCheck(form.username);

  function submit(event: FormEvent) {
    event.preventDefault();
    setGeneralError(null);
    signup.mutate(form, {
      onError: (error) => {
        if (error instanceof ApiError && error.code === "validation") {
          setServerErrors(error.fieldErrors());
        } else {
          setGeneralError(error instanceof ApiError ? error.message : "Something went wrong. Please try again.");
        }
      },
    });
  }

  const complete = form.display_name.trim() && form.username.trim() && form.email.trim() && form.password;

  return (
    <AuthLayout title="Join Althing" subtitle="It only takes a minute.">
      <form onSubmit={submit} noValidate>
        {generalError && (
          <div role="alert" className="mb-5 flex gap-2 rounded-lg bg-danger/10 p-3 text-sm text-danger">
            <CircleAlert className="size-5 shrink-0" />
            {generalError}
          </div>
        )}
        <TextField
          label="Name"
          value={form.display_name}
          onChange={update("display_name")}
          error={serverErrors.display_name}
          maxChars={50}
          autoComplete="name"
          autoFocus
        />
        <TextField
          label="Username"
          value={form.username}
          onChange={update("username")}
          error={serverErrors.username ?? username.error}
          hint={username.hint}
          trailing={username.icon}
          autoComplete="username"
          autoCapitalize="none"
          spellCheck={false}
          maxLength={21}
        />
        <TextField
          label="Email"
          type="email"
          value={form.email}
          onChange={update("email")}
          error={serverErrors.email}
          autoComplete="email"
          autoCapitalize="none"
          spellCheck={false}
        />
        <PasswordField
          value={form.password}
          onChange={update("password")}
          error={serverErrors.password}
          autoComplete="new-password"
          showStrength
        />
        <Button
          type="submit"
          size="lg"
          variant="inverted"
          className="mt-2 w-full"
          loading={signup.isPending}
          disabled={!complete || username.unavailable}
        >
          Create account
        </Button>
      </form>
      <p className="mt-8 text-center text-muted">
        Already have an account?{" "}
        <Link to="/login" className="font-semibold text-accent hover:underline">
          Log in
        </Link>
      </p>
    </AuthLayout>
  );
}

/** Live "is this username available?" feedback, debounced while typing. */
function useUsernameCheck(raw: string) {
  const value = raw.trim().replace(/^@/, "");
  const debounced = useDebouncedValue(value, 350);
  const query = useQuery({
    queryKey: ["username-available", debounced.toLowerCase()],
    queryFn: () => api.usernameAvailable(debounced),
    enabled: debounced.length > 0,
    staleTime: 30_000,
  });

  if (!value) return { unavailable: false };
  const settled = debounced === value && !query.isFetching && query.data;
  if (!settled) {
    return { unavailable: false, icon: <Spinner className="size-5 text-muted" />, hint: "Checking…" };
  }
  if (query.data.available) {
    return {
      unavailable: false,
      icon: <CircleCheck className="size-5 text-repost" aria-hidden />,
      hint: `althing/@${value} is available`,
    };
  }
  return {
    unavailable: true,
    icon: <CircleX className="size-5 text-danger" aria-hidden />,
    error: query.data.message ?? "That username isn't available.",
  };
}
