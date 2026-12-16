# Translating UnrealHub

Each language is one file in `locales/`. The build finds the files by itself, so adding a language needs no code change.

| Language | File |
|---|---|
| Türkçe | `tr.json` |
| English (reference) | `en.json` |
| 简体中文 | `zh-CN.json` |

These files belong to UnrealHub 2.0. The old Electron app keeps its own copies in `legacy/src/locales/`; they no longer change.

## Add a language

1. Copy `locales/en.json` to a new file named after the [language code](https://en.wikipedia.org/wiki/IETF_language_tag), such as `de.json` or `pt-BR.json`. You can do this on GitHub.
2. Translate the values and open a pull request.

## Rules

- Set `language` at the top to the language's own name, for example `Deutsch`. It appears in Settings.
- Translate the values only. Keep the keys as they are.
- Keep placeholders such as `{{count}}`. You may move them within the sentence.
- You can leave a key out. The app shows the English text for it.

## Check your work

With [Rust](https://rustup.rs) installed, from the project folder:

```bash
cargo test locale
```

It reports unknown keys, empty text and broken placeholders.

## Add text to the app

Add the key to `en.json` first, then use it with `i18n.t("section.key")`, or `i18n.tf("section.key", &[("count", &count)])` when it has placeholders. Other languages can follow later.
