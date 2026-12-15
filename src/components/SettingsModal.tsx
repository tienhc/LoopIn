import { useEffect, useRef, useState } from "react";
import { X } from "lucide-react";
import { languages, useTranslation } from "../i18n";
import { phase5 } from "../i18n/phase5";
import { useComposition } from "../lib/useDraft";
import { formatIpcError, normalizeIpcError, tauriApi } from "../services/tauriApi";
import { useSettingsStore } from "../store/useSettingsStore";
import type { AiProvider, IpcError, Settings, SettingInput, SpokenLanguage, SummaryLanguage, WhisperLanguage, WhisperProvider } from "../types/meeting";

const providers = ["openai", "groq", "gemini", "custom"] as const;
const spokenLanguages = ["vi-VN", "en-US", "ja-JP"] as const;

export function SettingsModal({ onClose }: { onClose: () => void }) {
  const { t, language } = useTranslation();
  const copy = phase5[language];
  const { settings, pending, error, save } = useSettingsStore();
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
    {settings && <>
      <div className="phase-grid">
        <label>{t.settings.spokenLanguage}<select value={settings.spokenLanguage} disabled={pending}
          onChange={(event) => void save({ key: "spoken_language", value: event.currentTarget.value as SpokenLanguage })}>
          {spokenLanguages.map((lang) => <option key={lang} value={lang}>{t.spokenLanguageNames[lang]}</option>)}
        </select></label>
        <label>{t.settings.whisperProvider}<select value={settings.whisperProvider} disabled={pending}
          onChange={(event) => void save({ key: "whisper_provider", value: event.currentTarget.value as WhisperProvider })}>
          {providers.slice(0, 2).map((provider) => <option key={provider} value={provider}>{copy[provider]}</option>)}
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
      <ProviderSettings key={settings.aiProvider} settings={settings} save={save} pending={pending} />
      <h3>{t.settings.apiKey}</h3>
      {providers.map((provider) => <Credential key={provider === "custom" ? settings.summaryEndpoint?.baseUrl ?? provider : provider} provider={provider}
        enabled={provider !== "custom" || settings.summaryEndpoint !== null} />)}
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

function Credential({ provider, enabled }: { provider: AiProvider; enabled: boolean }) {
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
    <div><strong>{copy[provider]}</strong> {configured !== null && <small>{configured ? copy.configured : copy.notSet}</small>}</div>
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
