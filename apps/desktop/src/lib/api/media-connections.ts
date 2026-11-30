import { invoke } from "@tauri-apps/api/core";

export type MediaHost = "codex" | "claude-code";
export interface MediaPairingRequest {
  id: string;
  keyId: number;
  client: MediaHost | null;
  code: string | null;
}

export const mediaInstalledEvent = "oceanway-media-installed";

export type MediaConnectionStatus =
  | "notConfigured"
  | "managedReadOnly"
  | "managedGeneration"
  | "managedMissingCredential"
  | "conflict"
  | "unavailable";

export interface MediaConnectionState {
  status: MediaConnectionStatus;
  grantStored: boolean;
}

export interface MediaConnectionsState {
  codex: MediaConnectionState;
  claudeCode: MediaConnectionState;
}

export const mediaConnections = () =>
  invoke<MediaConnectionsState>("oceanway_media_connections");
export const openMediaKeys = () => invoke<void>("oceanway_media_open_keys");
