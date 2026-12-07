// BeatLeader's API with the login cookie (src/app/net/net.ts fetchWithLogin, passed in): the API decides who may do what.

interface ApiError extends Error {
  status?: number;
  body?: string;
}

export type Api = <T = any>(
  path: string,
  options?: { method?: string; body?: unknown },
) => Promise<T>;

export interface Network {
  fetchWithLogin(url: string, options?: RequestInit): Promise<Response>;
  apiUrl(): string;
}

// A JSON body (or a Blob: the cover); an error carries the status and the answer's text.
export function createApi({ fetchWithLogin, apiUrl }: Network): Api {
  return async (path, { method = "GET", body } = {}) => {
    const isJson = body !== undefined && !(body instanceof Blob);
    const response = await fetchWithLogin(apiUrl() + path, {
      method,
      headers: isJson ? { "Content-Type": "application/json" } : undefined,
      body: isJson ? JSON.stringify(body) : (body as Blob | undefined),
    });
    if (!response.ok) {
      const error: ApiError = new Error(response.statusText);
      error.status = response.status;
      error.body = await response.text().catch(() => "");
      throw error;
    }
    const text = await response.text();
    return text ? JSON.parse(text) : null;
  };
}

export function statusOf(error: unknown): number | undefined {
  return (error as ApiError | null)?.status;
}

export function bodyOf(error: unknown): string | undefined {
  return (error as ApiError | null)?.body;
}
