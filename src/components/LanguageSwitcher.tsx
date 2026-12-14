import { languages, useTranslation } from "../i18n";
import { useSettingsStore } from "../store/useSettingsStore";

export function LanguageSwitcher() {
  const { language, t } = useTranslation();
  const settings = useSettingsStore();
  return (
    <div className="language-picker" role="group" aria-label={t.settings.uiLanguage}>
      {languages.map((option) => (
        <button key={option} type="button" lang={option}
          aria-pressed={option === language} disabled={!settings.settings || settings.pending}
          onClick={() => void settings.save({ key: "ui_language", value: option })}>
          {t.languageButtons[option]}
        </button>
      ))}
    </div>
  );
}
