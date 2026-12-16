import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const directory = fileURLToPath(new URL('../src/locales/', import.meta.url));
const read = code => JSON.parse(fs.readFileSync(path.join(directory, `${code}.json`), 'utf8'));
const flatten = (value, prefix = '') => Object.entries(value).flatMap(([key, child]) =>
    child && typeof child === 'object' ? flatten(child, `${prefix}${key}.`) : [[prefix + key, child]]);
const placeholders = text => [...text.matchAll(/{{\s*(\w+)\s*}}/g)].map(match => match[1]).sort().join(', ');

const [command, code, ...name] = process.argv.slice(2);

if (command === 'new') {
    if (!code || !name.length) {
        console.error('Usage: npm run locale:new -- <code> <language name>\nExample: npm run locale:new -- de Deutsch');
        process.exit(1);
    }
    if (Intl.getCanonicalLocales(code)[0] !== code) throw new Error(`Use the standard code: ${Intl.getCanonicalLocales(code)[0]}`);
    fs.writeFileSync(path.join(directory, `${code}.json`), JSON.stringify({ ...read('en'), language: name.join(' ') }, null, 2) + '\n', { flag: 'wx' });
    console.log(`Created src/locales/${code}.json. Translate the values, then run: npm run locale:check`);
} else {
    const english = new Map(flatten(read('en')));
    const errors = [];
    for (const file of fs.readdirSync(directory).filter(file => file.endsWith('.json'))) {
        const locale = file.slice(0, -5);
        let strings;
        try {
            if (Intl.getCanonicalLocales(locale)[0] !== locale) errors.push(`${file}: rename to ${Intl.getCanonicalLocales(locale)[0]}.json`);
            strings = new Map(flatten(read(locale)));
        } catch (error) {
            errors.push(`${file}: ${error.message}`);
            continue;
        }
        if (!strings.get('language')) errors.push(`${file}: "language" must hold the language's own name`);
        for (const [key, text] of strings) {
            if (!english.has(key)) errors.push(`${file}: unknown key "${key}"`);
            else if (typeof text !== 'string' || !text.trim()) errors.push(`${file}: "${key}" is empty`);
            else if (placeholders(text) !== placeholders(english.get(key))) errors.push(`${file}: "${key}" must keep these placeholders: ${placeholders(english.get(key)) || 'none'}`);
        }
        const missing = [...english.keys()].filter(key => !strings.has(key));
        console.log(`${locale}: ${english.size - missing.length}/${english.size}${missing.length ? `, shown in English: ${missing.join(', ')}` : ''}`);
    }
    if (errors.length) {
        console.error(errors.join('\n'));
        process.exit(1);
    }
    console.log('PASS: locale files.');
}
