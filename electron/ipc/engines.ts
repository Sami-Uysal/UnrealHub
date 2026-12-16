import { ipcMain, dialog } from 'electron';
import { loadConfig, saveConfig } from '../services/configStore';
import { findEditor } from '../services/launcher';
import { getEngineScan, getEnginesComplete } from '../services/scanCoordinator';

export function registerEngineHandlers() {
    ipcMain.handle('get-engines', () => getEnginesComplete());
    ipcMain.handle('get-engine-scan', (_, refresh?: boolean) => getEngineScan(refresh === true));

    ipcMain.handle('add-engine-path', async () => {
        const result = await dialog.showOpenDialog({ properties: ['openDirectory'] });
        if (result.canceled) return false;
        const addedPath = result.filePaths[0];
        const config = await loadConfig();
        if (!config.enginePaths.includes(addedPath)) {
            config.enginePaths.push(addedPath);
            await saveConfig(config);
            return true;
        }
        return false;
    });

    ipcMain.handle('launch-engine', async (_, enginePath: string) => {
        const exePath = findEditor(enginePath);
        if (!exePath) return false;
        const { spawn } = await import('node:child_process');
        spawn(exePath, [], { detached: true, stdio: 'ignore' }).unref();
        return true;
    });
}
