import { useQuery } from "@tanstack/react-query";
import { Check, X } from "lucide-react";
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
    <AuthLayout title="Create your account" subtitle="You can change your name and photo later. Your username is how people find you.">
      <form onSubmit={submit} noValidate>
        {generalError && (
          <p role="alert" className="mb-6 border-l-2 border-danger py-1 pl-3 text-[15px] text-danger">
            {generalError}
          </p>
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
          className="mt-3 w-full"
          loading={signup.isPending}
          disabled={!complete || username.unavailable}
        >
          Create account
        </Button>
      </form>
      <p className="mt-10 border-t border-line pt-6 text-[15px] text-muted">
        Already have an account?{" "}
        <Link to="/login" className="link font-medium">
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
    return { unavailable: false, icon: <Spinner className="mr-3 size-4 text-muted" />, hint: "Checking…" };
  }
  if (query.data.available) {
    return {
      unavailable: false,
      icon: <Check className="mr-3 size-[18px] text-repost" strokeWidth={2.2} aria-hidden />,
      hint: `@${value} is available.`,
    };
  }
  return {
    unavailable: true,
    icon: <X className="mr-3 size-[18px] text-danger" strokeWidth={2.2} aria-hidden />,
    error: query.data.message ?? "That username isn't available.",
  };
}
