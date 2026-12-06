import { invoke } from '@tauri-apps/api/core'
import { listen, type UnlistenFn } from '@tauri-apps/api/event'
import { getCurrentWindow } from '@tauri-apps/api/window'

let requestSequence = 0

export const isDesktop = () => '__TAURI_INTERNALS__' in window
export type WindowAction = 'minimize' | 'toggleMaximize' | 'close'

export async function controlWindow(action: WindowAction): Promise<void> {
  if (!isDesktop()) return
  await getCurrentWindow()[action]()
}

export interface AppStatus {
  requestId: number
  ready: boolean
  version: string
}

export interface PlayerAck {
  requestId: number
  accepted: boolean
  error: string | null
}

export interface TrackCandidate {
  id: string | null
  title: string
  artist: string | null
  album: string | null
  durationMs: number | null
  webpageUrl: string | null
}

export interface YtDlpResponse {
  requestId: number
  candidates: TrackCandidate[]
  error: string | null
}

export interface ResolvedAudioStream {
  url: string
  formatId: string | null
  extension: string | null
  audioCodec: string | null
  durationMs: number | null
}

export interface YtDlpStreamResponse {
  requestId: number
  stream: ResolvedAudioStream | null
  error: string | null
}

export type PlayerEvent =
  | { type: 'ready'; payload: { durationMs: number } }
  | { type: 'positionMs'; payload: number }
  | { type: 'finished' }
  | { type: 'error'; payload: string }

async function sendPlayerCommand(
  command: string,
  args: Record<string, unknown> = {},
): Promise<PlayerAck> {
  const requestId = ++requestSequence
  return invoke<PlayerAck>(command, { requestId, ...args })
}

export const loadLocalTrack = (path: string) => sendPlayerCommand('player_load', { path })
export const loadStreamUrl = (url: string) => sendPlayerCommand('player_load_url', { url })
export const play = () => sendPlayerCommand('player_play')
export const pause = () => sendPlayerCommand('player_pause')
export const seek = (positionMs: number) => sendPlayerCommand('player_seek', { positionMs })
export const stop = () => sendPlayerCommand('player_stop')

export async function searchYtDlp(query: string, limit = 5): Promise<YtDlpResponse> {
  const requestId = ++requestSequence
  return invoke<YtDlpResponse>('ytdlp_search', { requestId, query, limit })
}

export async function resolveYtDlp(url: string): Promise<YtDlpResponse> {
  const requestId = ++requestSequence
  return invoke<YtDlpResponse>('ytdlp_resolve', { requestId, url })
}

export async function resolveYtDlpAudio(url: string): Promise<YtDlpStreamResponse> {
  const requestId = ++requestSequence
  return invoke<YtDlpStreamResponse>('ytdlp_resolve_audio', { requestId, url })
}

/** Subscribe to low-frequency playback events; callers must invoke the returned disposer. */
export async function onPlayerEvent(
  callback: (event: PlayerEvent) => void,
): Promise<UnlistenFn | null> {
  if (!('__TAURI_INTERNALS__' in window)) return null
  return listen<PlayerEvent>('player:event', ({ payload }) => callback(payload))
}

/** The only frontend boundary for native Tauri commands. */
export async function getAppStatus(): Promise<AppStatus | null> {
  if (!('__TAURI_INTERNALS__' in window)) return null
  const requestId = ++requestSequence
  return invoke<AppStatus>('app_status', { requestId })
}
