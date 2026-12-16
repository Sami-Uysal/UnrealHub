import i18n from 'i18next';
import { initReactI18next } from 'react-i18next';
import LanguageDetector from 'i18next-browser-languagedetector';

const files = import.meta.glob<{ language: string }>('./locales/*.json', { eager: true, import: 'default' });
const resources = Object.fromEntries(Object.entries(files).map(([file, strings]) =>
    [file.slice('./locales/'.length, -'.json'.length), { translation: strings }]));
const codes = Object.keys(resources);

export const languages = codes
    .map(key => ({ key, label: resources[key].translation.language }))
    .sort((a, b) => a.label.localeCompare(b.label));

const matchLanguage = (language: string) => {
    const wanted = language.replace(/_/g, '-').toLowerCase();
    return codes.find(code => code.toLowerCase() === wanted)
        ?? codes.find(code => code.split('-')[0] === wanted.split('-')[0])
        ?? language;
};

const updateDocumentLanguage = (language: string) => {
    document.documentElement.lang = language;
    void window.unreal?.setTrayLabels({ show: i18n.t('tray.show'), quit: i18n.t('tray.quit') })
        .catch(error => console.warn('Failed to update tray labels:', error));
};

i18n.on('languageChanged', updateDocumentLanguage);

i18n
    .use(LanguageDetector)
    .use(initReactI18next)
    .init({
        resources,
        supportedLngs: codes,
        fallbackLng: 'en',
        interpolation: {
            escapeValue: false, 
        },
        detection: {
            order: ['localStorage', 'navigator'],
            caches: ['localStorage'], 
            lookupLocalStorage: 'i18nextLng', 
            convertDetectedLanguage: matchLanguage,
        }
    });

export default i18n;
