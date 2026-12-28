'use strict';

const { contextBridge, ipcRenderer } = require('electron');

contextBridge.exposeInMainWorld('jarvisDesktop', {
  isDesktop: true,
  platform: process.platform,
  getDesktopSettings: () => ipcRenderer.invoke('jarvis:get-desktop-settings'),
  setLaunchAtLogin: (enabled) => ipcRenderer.invoke('jarvis:set-launch-at-login', !!enabled),
  showWindow: () => ipcRenderer.invoke('jarvis:show-window'),
  settingsChanged: (settings) => ipcRenderer.send('jarvis:settings-changed', { pttHotkey: settings?.pttHotkey || '' }),
});
