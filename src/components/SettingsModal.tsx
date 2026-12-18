import { useEffect, useRef, useState } from "react";
import { Download, FolderOpen, LogIn, RefreshCw, Sparkles, X } from "lucide-react";
import { AudioTestPanel } from "./AudioTestPanel";
import { languages, useTranslation } from "../i18n";
import { phase5 } from "../i18n/phase5";
import { useComposition } from "../lib/useDraft";
import { useRecorder } from "../services/recorderService";
import { formatIpcError, normalizeIpcError, tauriApi } from "../services/tauriApi";
import { isUpdaterSupported } from "../services/updaterService";
import { useAuthStore } from "../store/useAuthStore";
import { useSettingsStore } from "../store/useSettingsStore";
import { useStorageStore } from "../store/useStorageStore";
import { formatUpdaterStatus, useUpdaterStore } from "../store/useUpdaterStore";
import type { AiProvider, IpcError, Settings, SettingInput, SpokenLanguage, SummaryLanguage, WhisperLanguage, WhisperProvider } from "../types/meeting";

const providers = ["gemini", "groq", "openai", "custom"] as const;
const whisperProviders = ["gemini", "groq", "openai"] as const;
const spokenLanguages = ["vi-VN", "en-US", "ja-JP"] as const;

export function SettingsModal({ onClose, busy = false }: { onClose: () => void; busy?: boolean }) {
  const { t, language } = useTranslation();
  const copy = phase5[language];
  const { settings, pending, error, save } = useSettingsStore();
  const { auth, pending: authPending, login } = useAuthStore();
  const storageInfo = useStorageStore((state) => state.info);
  const [storageError, setStorageError] = useState<string | null>(null);
  const updaterSupported = isUpdaterSupported();
  const recordingBusy = useRecorder((state) => state.status !== "idle");
  const updateBusy = busy || recordingBusy;
  const currentVersion = useUpdaterStore((state) => state.currentVersion);
  const updaterStatus = useUpdaterStore((state) => state.status);
  const availableVersion = useUpdaterStore((state) => state.availableVersion);
  const updaterProgress = useUpdaterStore((state) => state.progress);
  const updaterErrorKey = useUpdaterStore((state) => state.errorKey);
  const checkUpdate = useUpdaterStore((state) => state.check);
  const installUpdate = useUpdaterStore((state) => state.install);
  const updaterStatusText = formatUpdaterStatus(updaterStatus, availableVersion, updaterProgress, t.updater);
  const dialog = useRef<HTMLDialogElement>(null);
  const composing = useRef(false);
  useEffect(() => {
    const current = dialog.current;
    current?.showModal();
    return () => { current?.close(); };
  }, []);

  return <dialog ref={dialog} className="phase-dialog" aria-labelledby="settings-heading"
    onCompositionStart={() => { composing.current = true; }}
    onCompositionEnd={() => { composing.current = false; }}
    onCancel={(event) => {
      event.preventDefault();
      if (!composing.current) onClose();
    }}>
    <div className="phase-heading">
      <h2 id="settings-heading">{t.settings.title}</h2>
      <button type="button" className="icon-button" aria-label={t.common.dismiss} onClick={onClose}><X size={20} aria-hidden="true" /></button>
    </div>
    <AudioTestPanel />
    {storageInfo && (
      <section className="phase-panel" aria-labelledby="local-storage-heading">
        <div className="phase-heading">
          <h3 id="local-storage-heading">{t.settings.localStorage}</h3>
          <button type="button" className="tool-button" onClick={async () => {
            setStorageError(null);
            try {
              await tauriApi.openLocalStorage({ meetingId: null });
            } catch (err) {
              setStorageError(formatIpcError(normalizeIpcError(err), t, language));
            }
          }}>
            <FolderOpen size={14} aria-hidden="true" />
            <span>{t.settings.openFolder}</span>
          </button>
        </div>
        <code className="storage-path-box">{storageInfo.dataDir}</code>
        {storageError && <p className="error-text" role="alert">{storageError}</p>}
      </section>
    )}
    {updaterSupported && (
      <section className="phase-panel" aria-labelledby="updater-heading">
        <div className="phase-heading">
          <h3 id="updater-heading" className="ai-section-title">
            <RefreshCw size={14} aria-hidden="true" />
            <span>{t.updater.title}</span>
          </h3>
          <div className="phase-actions">
            {updaterStatus === "available" && (
              <button
                type="button"
                className="tool-button"
                disabled={updateBusy}
                title={updateBusy ? t.updater.busyRecording : undefined}
                onClick={() => void installUpdate({ busy })}
              >
                <Download size={14} aria-hidden="true" />
                <span>{t.updater.install}</span>
              </button>
            )}
            {updaterStatus !== "downloading" && updaterStatus !== "installing" && (
              <button
                type="button"
                className="tool-button"
                disabled={updaterStatus === "checking"}
                onClick={() => void checkUpdate()}
              >
                {updaterStatus === "checking" ? t.updater.checking : t.updater.check}
              </button>
            )}
          </div>
        </div>
        {(currentVersion || updaterStatusText) && (
          <p className="audio-test-status">
            {[
              currentVersion ? t.updater.currentVersion.replace("{version}", () => currentVersion) : null,
              updaterStatusText,
            ].filter(Boolean).join(" — ")}
          </p>
        )}
        {updaterStatus === "downloading" && (
          <progress className="updater-progress" max={100} value={updaterProgress ?? undefined} />
        )}
        {updaterErrorKey && <p role="alert" className="error-text">{t.updater[updaterErrorKey]}</p>}
      </section>
    )}
    {settings && <>
      <section className="phase-panel" aria-labelledby="google-ai-quick-heading">
        <div className="phase-heading">
          <h3 id="google-ai-quick-heading" className="ai-section-title">
            <Sparkles size={14} aria-hidden="true" />
            <span>{copy.gemini}</span>
          </h3>
          {auth?.status === "signed_in" ? (
            auth.geminiReady ? (
              (settings.aiProvider !== "gemini" || settings.whisperProvider !== "gemini") && (
                <button type="button" className="tool-button" disabled={pending}
                  onClick={async () => {
                    if (settings.aiProvider !== "gemini") await save({ key: "ai_provider", value: "gemini" });
                    if (settings.whisperProvider !== "gemini") await save({ key: "whisper_provider", value: "gemini" });
                  }}>
                  {copy.useGoogleForAi}
                </button>
              )
            ) : (
              <button type="button" className="tool-button" disabled={authPending} onClick={() => void login(language)}>
                <LogIn size={14} aria-hidden="true" />
                <span>{copy.googleAiReauthAction}</span>
              </button>
            )
          ) : (
            <button type="button" className="tool-button" disabled={authPending || auth?.status === "signing_in"}
              onClick={() => void login(language)}>
              <LogIn size={14} aria-hidden="true" />
              <span>{auth?.status === "signing_in" ? copy.signingIn : copy.signIn}</span>
            </button>
          )}
        </div>
        <p className="audio-test-status">
          {auth?.status === "signed_in"
            ? (auth.geminiReady
                ? copy.googleAiReady.replace("{email}", auth.email)
                : copy.googleAiNeedsReauth)
            : copy.googleAiNeedsLogin}
        </p>
      </section>
      <div className="phase-grid">
        <label>{t.settings.spokenLanguage}<select value={settings.spokenLanguage} disabled={pending}
          onChange={(event) => void save({ key: "spoken_language", value: event.currentTarget.value as SpokenLanguage })}>
          {spokenLanguages.map((lang) => <option key={lang} value={lang}>{t.spokenLanguageNames[lang]}</option>)}
        </select></label>
        <label>{t.settings.whisperProvider}<select value={settings.whisperProvider} disabled={pending}
          onChange={(event) => void save({ key: "whisper_provider", value: event.currentTarget.value as WhisperProvider })}>
          {whisperProviders.map((provider) => <option key={provider} value={provider}>{copy[provider]}</option>)}
        </select></label>
        <label>{t.settings.whisperLanguage}<select value={settings.whisperLanguage} disabled={pending}
          onChange={(event) => void save({ key: "whisper_language", value: event.currentTarget.value as WhisperLanguage })}>
          <option value="auto">{t.settings.auto}</option>
          {languages.map((lang) => <option key={lang} value={lang}>{t.languageNames[lang]}</option>)}
        </select></label>
        <label>{t.settings.aiProvider}<select value={settings.aiProvider} disabled={pending}
          onChange={(event) => void save({ key: "ai_provider", value: event.currentTarget.value as AiProvider })}>
          {providers.map((provider) => <option key={provider} value={provider}>{copy[provider]}</option>)}
        </select></label>
        <label>{t.settings.summaryLanguage}<select value={settings.summaryLanguage} disabled={pending}
          onChange={(event) => void save({ key: "summary_language", value: event.currentTarget.value as SummaryLanguage })}>
          <option value="match_ui">{t.settings.matchUi}</option>
          {languages.map((lang) => <option key={lang} value={lang}>{t.languageNames[lang]}</option>)}
        </select></label>
      </div>
      {settings.aiProvider !== "gemini" && (
        <ProviderSettings key={settings.aiProvider} settings={settings} save={save} pending={pending} />
      )}
      <h3>{t.settings.apiKey}</h3>
      {providers.map((provider) => <Credential key={provider === "custom" ? settings.summaryEndpoint?.baseUrl ?? provider : provider} provider={provider}
        enabled={provider !== "custom" || settings.summaryEndpoint !== null}
        optionalWithGoogle={provider === "gemini" && auth?.status === "signed_in" && auth.geminiReady} />)}
    </>}
    {error && <p role="alert" className="error-text">{formatIpcError(error, t, language)}</p>}
  </dialog>;
}

function ProviderSettings({ settings, save, pending }: { settings: Settings; save: (input: SettingInput) => Promise<void>; pending: boolean }) {
  const { t, language } = useTranslation();
  const copy = phase5[language];
  const custom = settings.aiProvider === "custom";
  const [url, setUrl] = useState(settings.summaryEndpoint?.baseUrl ?? "");
  const [model, setModel] = useState((custom ? settings.summaryEndpoint?.model : settings.summaryModel) ?? "");
  const baseIme = useComposition<HTMLInputElement>();
  const modelIme = useComposition<HTMLInputElement>();
  const composing = () => baseIme.composing.current || modelIme.composing.current;
  function blockEnter(event: React.KeyboardEvent<HTMLInputElement>) {
    if (event.key === "Enter" && (composing() || event.nativeEvent.isComposing || event.nativeEvent.keyCode === 229)) event.stopPropagation();
  }
  return <fieldset className="phase-grid">
    {custom && <label>{t.settings.baseUrl}<input type="url" value={url} onChange={(event) => setUrl(event.currentTarget.value)}
      onCompositionStart={baseIme.onCompositionStart} onCompositionEnd={baseIme.onCompositionEnd} onKeyDown={blockEnter} /></label>}
    <label>{t.settings.model}<input value={model} placeholder={custom ? undefined : copy.useDefaultModel}
      onChange={(event) => setModel(event.currentTarget.value)} onCompositionStart={modelIme.onCompositionStart}
      onCompositionEnd={modelIme.onCompositionEnd} onKeyDown={blockEnter} maxLength={256} /></label>
    <button type="button" className="secondary-button" disabled={pending || (custom && (!model.trim() || !url.trim()))}
      onClick={() => {
        if (composing()) return;
        void save(custom
          ? { key: "summary_endpoint", value: { baseUrl: url.trim(), model: model.trim() } }
          : { key: "summary_model", value: model.trim() || null });
      }}>{copy.saveProvider}</button>
  </fieldset>;
}

function Credential({ provider, enabled, optionalWithGoogle = false }: {
  provider: AiProvider;
  enabled: boolean;
  optionalWithGoogle?: boolean;
}) {
  const { t, language } = useTranslation();
  const copy = phase5[language];
  const [configured, setConfigured] = useState<boolean | null>(null);
  const [editing, setEditing] = useState(false);
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<IpcError | null>(null);
  const input = useRef<HTMLInputElement>(null);
  const ime = useComposition<HTMLInputElement>();
  useEffect(() => {
    let active = true;
    void tauriApi.hasApiKey({ provider }).then((value) => { if (active) setConfigured(value); },
      (error) => { if (active) setError(normalizeIpcError(error)); });
    return () => { active = false; };
  }, [provider]);

  async function changeKey(value: string | null) {
    if (pending || ime.composing.current) return;
    if (input.current) input.current.value = "";
    setPending(true);
    setError(null);
    try {
      if (value === null) await tauriApi.deleteApiKey({ provider });
      else await tauriApi.saveApiKey({ provider, key: value });
      setConfigured(value !== null);
      setEditing(false);
    } catch (error) {
      setError(normalizeIpcError(error));
    } finally {
      setPending(false);
    }
  }
  return <div className="credential-row">
    <div><strong>{copy[provider]}</strong> {configured !== null && <small>{configured ? copy.configured : (optionalWithGoogle ? copy.optionalWithGoogle : copy.notSet)}</small>}</div>
    <div className="phase-actions">
      {editing ? <>
        <input ref={input} aria-label={t.settings.apiKey} type="password" autoComplete="off" spellCheck={false}
          onCompositionStart={ime.onCompositionStart} onCompositionEnd={ime.onCompositionEnd}
          onKeyDown={(event) => {
            if (ime.active(event) || event.nativeEvent.keyCode === 229 || event.key !== "Enter") return;
            event.preventDefault();
            const value = input.current?.value.trim();
            if (value) void changeKey(value);
          }} />
        <button type="button" className="tool-button" disabled={pending} onClick={() => {
          const value = input.current?.value.trim();
          if (value) void changeKey(value);
        }}>{t.common.save}</button>
        <button type="button" className="tool-button" disabled={pending} onClick={() => setEditing(false)}>{t.common.cancel}</button>
      </> : <>
        <button type="button" className="tool-button" disabled={pending || !enabled} onClick={() => setEditing(true)}>
          {configured ? copy.replace : copy.saveKey}
        </button>
        {configured && <button type="button" className="tool-button" disabled={pending} onClick={() => void changeKey(null)}>{copy.removeKey}</button>}
      </>}
    </div>
    {error && <p role="alert" className="error-text">{formatIpcError(error, t, language)}</p>}
  </div>;
}
