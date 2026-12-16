import { execFile } from 'node:child_process';
import { existsSync } from 'node:fs';
import fs from 'node:fs/promises';
import path from 'node:path';
import { promisify } from 'node:util';
import { parseRegisteredBuilds } from './discovery';

const execFileAsync = promisify(execFile);

async function queryRegistry(...args: string[]): Promise<string> {
    if (process.platform !== 'win32') return '';
    try {
        return (await execFileAsync('reg.exe', ['query', ...args], { windowsHide: true, timeout: 5000 })).stdout;
    } catch { return ''; }
}

const readText = (file: string) => fs.readFile(file, 'utf8').catch(() => '');

function parseJson(text: string): any {
    try { return JSON.parse(text.replace(/^\uFEFF/, '')); } catch { return null; }
}

const isPath = (value: unknown): value is string => typeof value === 'string' && value !== '';

export function parseEnginesCache(text: string): string[] {
    const items = parseJson(text);
    return Array.isArray(items) ? items.map(item => item?.installLocation).filter(isPath) : [];
}

export function parseLauncherInstalled(text: string): string[] {
    const items = parseJson(text)?.InstallationList;
    if (!Array.isArray(items)) return [];
    return items.filter(item => /^UE_/i.test(item?.AppName)).map(item => item.InstallLocation).filter(isPath);
}

export interface FabDownload { id: string; title: string; path: string; size: number }

export function parseFabDownloads(text: string): FabDownload[] {
    return text.split(/\r?\n/).flatMap(line => {
        const item = parseJson(line);
        if (!item || !Array.isArray(item.downloads)) return [];
        return item.downloads
            .filter((download: any) => download?.complete === true && isPath(download.path))
            .map((download: any) => ({
                id: String(item.uid), title: String(item.title || item.uid), path: download.path, size: Number(download.cache_size) || 0,
            }));
    });
}

async function launcherDataDir(): Promise<string | null> {
    const output = await queryRegistry('HKCU\\Software\\Epic Games\\EpicGamesLauncher', '/v', 'AppDataPath');
    const registered = output.match(/AppDataPath\s+REG_SZ\s+(.+?)\s*$/m)?.[1];
    if (registered && existsSync(registered)) return registered;
    return process.env.LOCALAPPDATA ? path.join(process.env.LOCALAPPDATA, 'com.epicgames.eglv2') : null;
}

export async function registeredBuilds(): Promise<Map<string, string>> {
    return parseRegisteredBuilds(await queryRegistry('HKCU\\Software\\Epic Games\\Unreal Engine\\Builds'));
}

export async function registeredEnginePaths(): Promise<string[]> {
    const [dataDir, builds, machine, legacy] = await Promise.all([
        launcherDataDir(),
        registeredBuilds(),
        queryRegistry('HKLM\\SOFTWARE\\EpicGames\\Unreal Engine', '/s', '/v', 'InstalledDirectory'),
        readText(path.join(process.env.PROGRAMDATA || 'C:\\ProgramData', 'Epic', 'UnrealEngineLauncher', 'LauncherInstalled.dat')),
    ]);
    return [
        ...(dataDir ? parseEnginesCache(await readText(path.join(dataDir, 'cache', 'prod', 'engines-cache.json'))) : []),
        ...builds.values(),
        ...[...machine.matchAll(/InstalledDirectory\s+REG_SZ\s+(.+?)\s*$/gm)].map(match => match[1]),
        ...parseLauncherInstalled(legacy),
    ];
}

export async function fabDownloads(): Promise<FabDownload[]> {
    const dataDir = await launcherDataDir();
    if (!dataDir) return [];
    return parseFabDownloads(await readText(path.join(dataDir, 'fab.jsonl'))).filter(download => existsSync(download.path));
}

export function findEditor(enginePath: string): string | undefined {
    const binaries = path.join(enginePath, 'Engine', 'Binaries');
    return ['UnrealEditor', 'UE4Editor'].flatMap(name => [
        path.join(binaries, 'Win64', `${name}.exe`),
        path.join(binaries, 'Mac', `${name}.app`, 'Contents', 'MacOS', name),
        path.join(binaries, 'Linux', name),
    ]).find(file => existsSync(file));
}
