# Translating UnrealHub

Each language is one file in `legacy/src/locales/`. The app finds the files by itself, so adding a language needs no code change.

| Language | File |
|---|---|
| Türkçe | `tr.json` |
| English (reference) | `en.json` |
| 简体中文 | `zh-CN.json` |

## Add a language

With Node.js 22 or newer, from the project folder:

```bash
cd legacy
npm run locale:new -- de Deutsch
```

This creates `legacy/src/locales/de.json` with the English text. Translate the values and open a pull request.

Without Node.js: on GitHub, copy `legacy/src/locales/en.json` to a new file named after the [language code](https://en.wikipedia.org/wiki/IETF_language_tag), such as `de.json` or `pt-BR.json`. The check runs on the pull request.

## Rules

- Set `language` at the top to the language's own name, for example `Deutsch`. It appears in Settings.
- Translate the values only. Keep the keys as they are.
- Keep placeholders such as `{{count}}`. You may move them within the sentence.
- You can leave a key out. The app shows the English text for it.

## Check your work

In the `legacy/` folder:

```bash
npm run locale:check
npm run dev
```

The first command reports unknown keys, empty text and broken placeholders. The second opens the app; choose your language in Settings.

## Add text to the app

Add the key to `en.json` first, then use it with `t('section.key')`. Other languages can follow later.
