/**
 * Typed client for the Althing API.
 *
 * All request/response types are generated from the Rust structs (ts-rs) in
 * ./generated — never edit those by hand; run `cargo test` to regenerate.
 *
 * Every non-2xx response becomes an `ApiError` carrying the server's stable
 * `code`, a user-safe `message`, and per-field errors for forms.
 */

import type { ApiErrorBody } from "./generated/ApiErrorBody";
import type { CurrentUser } from "./generated/CurrentUser";
import type { FieldError } from "./generated/FieldError";
import type { HealthResponse } from "./generated/HealthResponse";
import type { LoginRequest } from "./generated/LoginRequest";
import type { PublicProfile } from "./generated/PublicProfile";
import type { SignupRequest } from "./generated/SignupRequest";
import type { UpdateProfileRequest } from "./generated/UpdateProfileRequest";
import type { UsernameAvailability } from "./generated/UsernameAvailability";

export type { CurrentUser, PublicProfile, SignupRequest, LoginRequest, UpdateProfileRequest };

export class ApiError extends Error {
  constructor(
    readonly status: number,
    readonly code: string,
    message: string,
    readonly fields: FieldError[] = [],
  ) {
    super(message);
    this.name = "ApiError";
  }

  /** Field errors as `{ fieldName: message }`, for showing next to inputs. */
  fieldErrors(): Record<string, string> {
    return Object.fromEntries(this.fields.map((f) => [f.field, f.message]));
  }
}

const BASE = "/api/v1";

/** Sent on every request; the server rejects writes without it (CSRF protection). */
const CSRF_HEADERS = { "X-Althing-CSRF": "1" };

async function request<T>(method: string, path: string, body?: unknown): Promise<T> {
  const isForm = body instanceof FormData;
  let response: Response;
  try {
    response = await fetch(`${BASE}${path}`, {
      method,
      credentials: "same-origin",
      headers: {
        Accept: "application/json",
        ...CSRF_HEADERS,
        ...(body !== undefined && !isForm ? { "Content-Type": "application/json" } : {}),
      },
      body: body === undefined ? undefined : isForm ? body : JSON.stringify(body),
    });
  } catch {
    throw new ApiError(0, "network", "Can't reach Althing. Check your connection and try again.");
  }

  if (!response.ok) {
    const payload = (await response.json().catch(() => null)) as ApiErrorBody | null;
    throw new ApiError(
      response.status,
      payload?.error.code ?? "unknown",
      payload?.error.message ?? "Something went wrong. Please try again.",
      payload?.error.fields ?? [],
    );
  }

  if (response.status === 204) return undefined as T;
  return (await response.json()) as T;
}

export type ImageSlot = "avatar" | "banner";

export const api = {
  health: () => request<HealthResponse>("GET", "/health"),

  // auth
  me: () => request<CurrentUser>("GET", "/auth/me"),
  signup: (body: SignupRequest) => request<CurrentUser>("POST", "/auth/signup", body),
  login: (body: LoginRequest) => request<CurrentUser>("POST", "/auth/login", body),
  logout: () => request<void>("POST", "/auth/logout"),
  usernameAvailable: (username: string) =>
    request<UsernameAvailability>("GET", `/auth/username-available?username=${encodeURIComponent(username)}`),

  // users
  profile: (username: string) => request<PublicProfile>("GET", `/users/${encodeURIComponent(username)}`),
  updateProfile: (body: UpdateProfileRequest) => request<CurrentUser>("PATCH", "/users/me", body),
  uploadImage: (slot: ImageSlot, image: Blob) => {
    const form = new FormData();
    form.append("file", image, slot);
    return request<CurrentUser>("POST", `/users/me/${slot}`, form);
  },
  removeImage: (slot: ImageSlot) => request<CurrentUser>("DELETE", `/users/me/${slot}`),
};
