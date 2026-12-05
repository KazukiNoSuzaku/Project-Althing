/**
 * Typed client for the Althing API.
 *
 * Every non-2xx response is turned into an `ApiError` carrying the server's
 * stable error `code` and a user-safe `message`, so UI code can branch on
 * `error.code` and show `error.message` directly.
 *
 * From Phase 1 on, request/response types are generated from the Rust structs
 * with ts-rs; until then they are declared below by hand.
 */

export class ApiError extends Error {
  constructor(
    readonly status: number,
    readonly code: string,
    message: string,
  ) {
    super(message);
    this.name = "ApiError";
  }
}

const BASE = "/api/v1";

async function request<T>(path: string, init?: RequestInit): Promise<T> {
  let response: Response;
  try {
    response = await fetch(`${BASE}${path}`, {
      credentials: "same-origin",
      ...init,
      headers: { Accept: "application/json", ...init?.headers },
    });
  } catch {
    throw new ApiError(0, "network", "Can't reach Althing. Check your connection and try again.");
  }

  if (!response.ok) {
    const body = (await response.json().catch(() => null)) as { error?: { code?: string; message?: string } } | null;
    throw new ApiError(
      response.status,
      body?.error?.code ?? "unknown",
      body?.error?.message ?? "Something went wrong. Please try again.",
    );
  }

  return (await response.json()) as T;
}

export interface HealthResponse {
  status: "ok";
  version: string;
  database: "ok";
  uptime_secs: number;
}

export const api = {
  health: () => request<HealthResponse>("/health"),
};
