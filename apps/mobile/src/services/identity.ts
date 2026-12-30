import AsyncStorage from "@react-native-async-storage/async-storage";
import * as Device from "expo-device";
import { Platform } from "react-native";
import { makeId, PROTOCOL_VERSION, type PeerInfo } from "../protocol";

const KEY_DEVICE_ID = "drop:device_id";
const KEY_ALIAS = "drop:alias";
const KEY_AUTO_SAVE_MEDIA = "drop:auto_save_media";
const KEY_SAVED_HOSTS = "drop:saved_hosts";

export interface MobileSettings {
  deviceId: string;
  alias: string;
  autoSaveMedia: boolean;
}

export async function loadMobileSettings(): Promise<MobileSettings> {
  const [storedId, storedAlias, storedAutoSave] = await Promise.all([
    AsyncStorage.getItem(KEY_DEVICE_ID),
    AsyncStorage.getItem(KEY_ALIAS),
    AsyncStorage.getItem(KEY_AUTO_SAVE_MEDIA),
  ]);

  let deviceId = storedId;
  if (!deviceId) {
    deviceId = makeId();
    await AsyncStorage.setItem(KEY_DEVICE_ID, deviceId);
  }

  let alias = storedAlias;
  if (!alias) {
    alias =
      Device.deviceName ||
      Device.modelName ||
      (Platform.OS === "ios" ? "iPhone" : "Android Phone");
    await AsyncStorage.setItem(KEY_ALIAS, alias);
  }

  return {
    deviceId,
    alias,
    autoSaveMedia: storedAutoSave === "true",
  };
}

export async function saveAlias(alias: string): Promise<void> {
  await AsyncStorage.setItem(KEY_ALIAS, alias.trim());
}

export async function saveAutoSaveMedia(enabled: boolean): Promise<void> {
  await AsyncStorage.setItem(KEY_AUTO_SAVE_MEDIA, enabled ? "true" : "false");
}

export interface SavedHost {
  ip: string;
  port: number;
  alias?: string;
}

export async function loadSavedHosts(): Promise<SavedHost[]> {
  try {
    const raw = await AsyncStorage.getItem(KEY_SAVED_HOSTS);
    if (!raw) return [];
    const parsed = JSON.parse(raw);
    return Array.isArray(parsed) ? parsed : [];
  } catch {
    return [];
  }
}

export async function upsertSavedHost(host: SavedHost): Promise<SavedHost[]> {
  const current = await loadSavedHosts();
  const filtered = current.filter((h) => !(h.ip === host.ip && h.port === host.port));
  const next = [host, ...filtered].slice(0, 10);
  await AsyncStorage.setItem(KEY_SAVED_HOSTS, JSON.stringify(next));
  return next;
}

export async function removeSavedHost(ip: string, port: number): Promise<SavedHost[]> {
  const current = await loadSavedHosts();
  const next = current.filter((h) => !(h.ip === ip && h.port === port));
  await AsyncStorage.setItem(KEY_SAVED_HOSTS, JSON.stringify(next));
  return next;
}

export function buildLocalPeerInfo(settings: MobileSettings, ip: string): PeerInfo {
  return {
    id: settings.deviceId,
    alias: settings.alias,
    platform: Platform.OS === "ios" ? "ios" : Platform.OS === "android" ? "android" : "unknown",
    kind: "mobile",
    ip,
    port: 0,
    transport: "ws_client",
    protocolVersion: PROTOCOL_VERSION,
    lastSeenMs: Date.now(),
  };
}
