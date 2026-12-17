import type { AuthState, IpcError, UiLanguage } from "../../src/types/meeting";
import { emitWebEvent } from "./tauriShim";
import { ipcError } from "./webAudio";

const WEB_CLIENT_ID = (import.meta.env.VITE_GOOGLE_WEB_CLIENT_ID ?? "").trim();

const SCOPES = [
  "openid",
  "email",
  "profile",
  "https://www.googleapis.com/auth/drive",
  "https://www.googleapis.com/auth/generative-language.retriever",
  "https://www.googleapis.com/auth/cloud-platform",
].join(" ");

const GEMINI_SCOPES = new Set([
  "https://www.googleapis.com/auth/generative-language.retriever",
  "https://www.googleapis.com/auth/generative-language",
]);

interface GisTokenResponse {
  access_token?: string;
  expires_in?: number | string;
  scope?: string;
  error?: string;
  error_description?: string;
}

interface GisError {
  type?: string;
}

interface GisTokenClient {
  requestAccessToken: (overrideConfig?: { prompt?: string; hint?: string }) => void;
}

interface GisNamespace {
  accounts?: {
    oauth2?: {
      initTokenClient: (config: {
        client_id: string;
        scope: string;
        callback: (response: GisTokenResponse) => void;
        error_callback?: (error: GisError) => void;
      }) => GisTokenClient;
      revoke: (accessToken: string, done: () => void) => void;
    };
  };
}

function getGisOAuth2() {
  const g = (window as unknown as { google?: GisNamespace }).google;
  return g?.accounts?.oauth2 ?? null;
}

async function waitForGisOAuth2(timeoutMs = 4_000) {
  const immediate = getGisOAuth2();
  if (immediate) return immediate;
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    await new Promise((resolve) => setTimeout(resolve, 100));
    const found = getGisOAuth2();
    if (found) return found;
  }
  return null;
}

type InMemorySession = {
  accessToken: string;
  expiresAt: number;
  sub: string;
  email: string;
  name: string | null;
  picture: string | null;
  geminiReady: boolean;
};

let session: InMemorySession | null = null;
let authState: AuthState = { status: "signed_out", reason: null };

let pendingAttempt: {
  resolve: (state: AuthState) => void;
  reject: (err: IpcError) => void;
  timer: ReturnType<typeof setTimeout>;
  previousSession: InMemorySession | null;
  previousState: AuthState;
  cancelled: boolean;
} | null = null;

function setAuthState(next: AuthState): void {
  authState = next;
  emitWebEvent("auth:state-changed", next);
}

function buildSignedInState(s: InMemorySession): AuthState {
  return {
    status: "signed_in",
    email: s.email,
    name: s.name,
    picture: s.picture,
    geminiReady: s.geminiReady,
  };
}

function hasGeminiScope(scopeText: string | undefined): boolean {
  if (!scopeText) return false;
  const granted = scopeText.trim().split(/\s+/);
  return granted.some((scope) => GEMINI_SCOPES.has(scope));
}

async function fetchUserProfile(accessToken: string): Promise<{
  sub: string;
  email: string;
  name: string | null;
  picture: string | null;
}> {
  let response: Response;
  try {
    response = await fetch("https://www.googleapis.com/oauth2/v3/userinfo", {
      headers: { Authorization: `Bearer ${accessToken}` },
    });
  } catch {
    throw ipcError("network", true);
  }
  if (!response.ok) {
    if (response.status === 401) throw ipcError("reauth_required");
    throw ipcError("oauth_failed");
  }
  let data: Record<string, unknown>;
  try {
    data = await response.json() as Record<string, unknown>;
  } catch {
    throw ipcError("invalid_response");
  }
  const sub = typeof data.sub === "string" ? data.sub.trim() : "";
  const email = typeof data.email === "string" ? data.email.trim() : "";
  if (!sub || !email) throw ipcError("invalid_response");
  const name = typeof data.name === "string" && data.name.trim() ? data.name.trim() : null;
  const picture = typeof data.picture === "string" && data.picture.trim() ? data.picture.trim() : null;
  return { sub, email, name, picture };
}

function expireSessionIfNeeded(): void {
  if (session && Date.now() >= session.expiresAt) {
    session = null;
    setAuthState({ status: "signed_out", reason: "session_expired" });
  }
}

export const webAuth = {
  getAuthState(): AuthState {
    if (pendingAttempt) return { status: "signing_in" };
    expireSessionIfNeeded();
    return authState;
  },

  login(_uiLang: UiLanguage): Promise<AuthState> {
    if (!WEB_CLIENT_ID) {
      return Promise.reject(ipcError("google_setup_required"));
    }
    if (pendingAttempt) {
      return Promise.reject(ipcError("busy"));
    }

    const previousSession = session;
    const previousState = authState;

    const finishError = (err: IpcError) => {
      const attempt = pendingAttempt;
      if (!attempt) return;
      pendingAttempt = null;
      clearTimeout(attempt.timer);
      if (attempt.previousSession && Date.now() < attempt.previousSession.expiresAt) {
        session = attempt.previousSession;
        setAuthState(attempt.previousState);
      } else {
        session = null;
        setAuthState({ status: "signed_out", reason: null });
      }
      attempt.reject(err);
    };

    const startClient = (oauth2: NonNullable<ReturnType<typeof getGisOAuth2>>) => {
      const attempt = pendingAttempt;
      if (!attempt || attempt.cancelled) return;
      try {
        const client = oauth2.initTokenClient({
          client_id: WEB_CLIENT_ID,
          scope: SCOPES,
          error_callback: (gisErr) => {
            if (gisErr?.type === "popup_closed") {
              finishError(ipcError("cancelled"));
            } else if (gisErr?.type === "popup_failed_to_open") {
              finishError(ipcError("permission_denied"));
            } else {
              finishError(ipcError("oauth_failed"));
            }
          },
          callback: (resp) => {
            const active = pendingAttempt;
            if (!active || active.cancelled) return;
            if (resp.error) {
              if (resp.error === "access_denied") {
                finishError(ipcError("cancelled"));
              } else {
                finishError(ipcError("oauth_failed"));
              }
              return;
            }
            const token = typeof resp.access_token === "string" ? resp.access_token.trim() : "";
            if (!token) {
              finishError(ipcError("oauth_failed"));
              return;
            }
            const expiresSec = Math.max(60, Number(resp.expires_in) || 3600);
            const expiresAt = Date.now() + expiresSec * 1000 - 30_000;
            const geminiReady = hasGeminiScope(resp.scope);

            void fetchUserProfile(token).then(
              (profile) => {
                const current = pendingAttempt;
                if (!current || current.cancelled) return;
                pendingAttempt = null;
                clearTimeout(current.timer);
                session = {
                  accessToken: token,
                  expiresAt,
                  sub: profile.sub,
                  email: profile.email,
                  name: profile.name,
                  picture: profile.picture,
                  geminiReady,
                };
                const signedIn = buildSignedInState(session);
                setAuthState(signedIn);
                current.resolve(signedIn);
              },
              (err) => {
                finishError(
                  typeof err === "object" && err !== null && "messageKey" in err
                    ? (err as IpcError)
                    : ipcError("oauth_failed"),
                );
              },
            );
          },
        });
        client.requestAccessToken({ prompt: "consent" });
      } catch {
        finishError(ipcError("oauth_failed"));
      }
    };

    return new Promise<AuthState>((resolve, reject) => {
      const timer = setTimeout(() => finishError(ipcError("timeout", true)), 5 * 60_000);
      pendingAttempt = {
        resolve,
        reject,
        timer,
        previousSession,
        previousState,
        cancelled: false,
      };
      setAuthState({ status: "signing_in" });

      // Invoke synchronously when GIS is already loaded to preserve iOS Safari user gesture.
      const immediate = getGisOAuth2();
      if (immediate) {
        startClient(immediate);
      } else {
        void waitForGisOAuth2().then((loaded) => {
          if (!pendingAttempt || pendingAttempt.cancelled) return;
          if (!loaded) {
            finishError(ipcError("network", true));
            return;
          }
          startClient(loaded);
        });
      }
    });
  },

  cancelLogin(): void {
    const attempt = pendingAttempt;
    if (!attempt) return;
    attempt.cancelled = true;
    pendingAttempt = null;
    clearTimeout(attempt.timer);
    if (attempt.previousSession && Date.now() < attempt.previousSession.expiresAt) {
      session = attempt.previousSession;
      setAuthState(attempt.previousState);
    } else {
      session = null;
      setAuthState({ status: "signed_out", reason: null });
    }
    attempt.reject(ipcError("cancelled"));
  },

  logout(): AuthState {
    if (pendingAttempt) {
      this.cancelLogin();
    }
    const token = session?.accessToken;
    session = null;
    const next: AuthState = { status: "signed_out", reason: null };
    setAuthState(next);
    if (token) {
      try {
        getGisOAuth2()?.revoke(token, () => {});
      } catch {
        // Ignore network errors when revoking on logout.
      }
    }
    return next;
  },

  getValidToken(options?: { requireGemini?: boolean }): { token: string; sub: string } {
    if (!session) throw ipcError("auth_required");
    if (Date.now() >= session.expiresAt) {
      session = null;
      setAuthState({ status: "signed_out", reason: "session_expired" });
      throw ipcError("reauth_required");
    }
    if (options?.requireGemini && !session.geminiReady) {
      throw ipcError("reauth_required");
    }
    return { token: session.accessToken, sub: session.sub };
  },

  markTokenRejected(rejectedToken: string): void {
    if (!session || session.accessToken !== rejectedToken) return;
    session = null;
    setAuthState({ status: "signed_out", reason: "session_expired" });
  },

  markGeminiScopeMissing(): void {
    if (!session || !session.geminiReady) return;
    session = { ...session, geminiReady: false };
    setAuthState(buildSignedInState(session));
  },
};
