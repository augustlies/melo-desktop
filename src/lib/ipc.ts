import { translate as t } from './useLanguage'
import { invoke } from '@tauri-apps/api/core'
import { listen, type UnlistenFn } from '@tauri-apps/api/event'
import { open, save } from '@tauri-apps/plugin-dialog'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { LogicalSize, PhysicalSize, PhysicalPosition } from '@tauri-apps/api/dpi'
import { createWindowPresentation } from './windowPresentation'

let requestSequence = 0
let sleepRevision = 0

export const isDesktop = () => '__TAURI_INTERNALS__' in window
export type WindowAction = 'minimize' | 'toggleMaximize' | 'close'

export async function controlWindow(action: WindowAction): Promise<void> {
  if (!isDesktop()) return
  await getCurrentWindow()[action]()
}

let windowPresentation: ReturnType<typeof createWindowPresentation> | null = null
export interface MiniPlayerWindow { mini: boolean; pinned: boolean; error: string | null }
let previewMini = false
let previewPinned = false
/** Main capability only. Browser mode previews presentation without native IO. */
export async function miniPlayerWindow(action: 'enter' | 'exit' | 'pin' | 'unpin'): Promise<MiniPlayerWindow> {
  if (!isDesktop()) {
    if (action === 'enter') previewMini = true
    else if (action === 'exit') { previewMini = false; previewPinned = false }
    else previewPinned = action === 'pin'
    return { mini: previewMini, pinned: previewPinned, error: null }
  }
  if (!windowPresentation) {
    const native = getCurrentWindow()
    windowPresentation = createWindowPresentation({
      innerSize: () => native.innerSize(), outerPosition: () => native.outerPosition(),
      isMaximized: () => native.isMaximized(), isFullscreen: () => native.isFullscreen(),
      isAlwaysOnTop: () => native.isAlwaysOnTop(), isResizable: () => native.isResizable(),
      unmaximize: () => native.unmaximize(), maximize: () => native.maximize(),
      setFullscreen: value => native.setFullscreen(value),
      setAlwaysOnTop: value => native.setAlwaysOnTop(value), setResizable: value => native.setResizable(value),
      setPosition: value => native.setPosition(new PhysicalPosition(value.x, value.y)),
      setPhysicalSize: value => native.setSize(new PhysicalSize(value.width, value.height)),
      setLogicalSize: (width, height) => native.setSize(new LogicalSize(width, height)),
      setLogicalMinSize: (width, height) => native.setMinSize(new LogicalSize(width, height)),
    })
  }
  try {
    if (action === 'enter' || action === 'exit') await windowPresentation.mode(action === 'enter')
    else await windowPresentation.pin(action === 'pin')
    return { ...windowPresentation.state(), error: null }
  } catch (cause) {
    return { ...windowPresentation.state(), error: String(cause) }
  }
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
  headers: Record<string, string>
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

export interface SleepTimerStatus { revision: number; remainingMs: number | null; expired: boolean }

export interface PlaybackObservation {
  sequence: number
  stage: 'select' | 'load' | 'queue' | 'queueRejected' | 'transition' | 'transitionRejected' | 'ready' | 'playing' | 'finished' | 'error' | 'seek' | 'media' | 'mediaDeferred' | 'commit'
  loadId: number; queueId: number | null; afterId: number | null; eventId: number | null; fromId: number | null
  intent: number; ready: boolean; stopped: boolean; playing: boolean
}
/** Opt-in native development diagnostics. Never send music metadata or a clock. */
export async function observePlayback(observation: PlaybackObservation | null = null): Promise<boolean> {
  if (!import.meta.env.DEV || !isDesktop()) return false
  return (await invoke<boolean>('player_observe', { observation })) === true
}

export type PlayerEvent =
  | { type: 'sleepTimer'; payload: SleepTimerStatus }
  | { type: 'ready'; payload: { durationMs: number } }
  | { type: 'positionMs'; payload: number }
  | { type: 'playing'; payload: boolean }
  | { type: 'finished' }
  | { type: 'nextReady'; payload: { nextId: number } }
  | { type: 'transition'; payload: { fromRequestId: number; trackId: string | null; origin: PlaybackOrigin; path: string } }
  | { type: 'error'; payload: string }

async function sendPlayerCommand(
  command: string,
  args: Record<string, unknown> = {},
): Promise<PlayerAck> {
  const requestId = ++requestSequence
  return invoke<PlayerAck>(command, { requestId, ...args })
}

export const loadLocalTrack = (path: string) => sendPlayerCommand('player_load', { path })
export const loadStreamUrl = (url: string, headers: Record<string, string> = {}) => sendPlayerCommand('player_load_url', { url, headers })
export const play = () => sendPlayerCommand('player_play', { sleepRevision })
export const setSleepTimer = (minutes: number | null, query = false) => sendPlayerCommand('player_sleep_timer', { minutes, query })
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
  callback: (event: PlayerEvent & { requestId: number }) => void,
): Promise<UnlistenFn | null> {
  if (!('__TAURI_INTERNALS__' in window)) return null
  return listen<PlayerEvent & { requestId: number }>('player:event', ({ payload }) => {
    if (payload.type === 'sleepTimer') sleepRevision = Math.max(sleepRevision, payload.payload.revision)
    callback(payload)
  })
}

/** The only frontend boundary for native Tauri commands. */
export async function getAppStatus(): Promise<AppStatus | null> {
  if (!('__TAURI_INTERNALS__' in window)) return null
  const requestId = ++requestSequence
  return invoke<AppStatus>('app_status', { requestId })
}

/** Reserve the load ID synchronously, before an engine event can arrive. */
export function beginLoad(source: { path: string } | { url: string; headers: Record<string, string> }, context?: PlaybackContext) {
  const requestId = ++requestSequence
  return {
    requestId,
    result: invoke<PlayerAck>('path' in source ? 'player_load' : 'player_load_url', { requestId, ...source, ...(context ? { context } : {}) }),
  }
}

/** Only local files are speculatively decoded; remote matching stays lazy. */
export function beginQueueNext(afterId: number, track: { path?: string; libraryId?: string; origin?: PlaybackOrigin }) {
  const requestId = ++requestSequence
  return { requestId, result: invoke<PlayerAck>('player_queue_next', { requestId, afterId, path: track.path || null,
    context: track.libraryId ? { trackId: track.libraryId, origin: track.origin || 'playlist' } : null }) }
}
export const clearQueueNext = (afterId: number) => sendPlayerCommand('player_clear_next', { afterId })
export type Normalization = 'track' | 'off'
export const setNormalization = (mode: Normalization) => sendPlayerCommand('player_normalization', { mode })
export const setVolume = (level: number, muted: boolean) => sendPlayerCommand('player_volume', { level, muted })

export async function chooseAudioFiles(): Promise<string[]> {
  if (!isDesktop()) return []
  const selected = await open({ title: t('选择音乐'), multiple: true, directory: false, filters: [{ name: t('音乐'), extensions: ['flac', 'mp3', 'wav', 'ogg', 'opus', 'webm', 'm4a', 'aac'] }] })
  return selected ? (Array.isArray(selected) ? selected : [selected]) : []
}

export type CredentialId = 'ytm_cookie' | 'spotify_tokens' | 'listenbrainz_token' | 'lastfm_key' | 'subsonic_config' | 'http_source_config'
export interface CredentialAck { requestId: number }
export interface CredentialStatus extends CredentialAck { configured: CredentialId[] }

/** Returns presence only. Plaintext credentials have no frontend read endpoint. */
export async function getCredentialStatus(): Promise<CredentialStatus | null> {
  if (!isDesktop()) return null
  return invoke<CredentialStatus>('credential_status', { requestId: ++requestSequence })
}

export function storeCredential(id: CredentialId, value: string): Promise<CredentialAck> {
  return invoke<CredentialAck>('credential_store', { requestId: ++requestSequence, id, value })
}

export function removeCredential(id: CredentialId): Promise<CredentialAck> {
  return invoke<CredentialAck>('credential_remove', { requestId: ++requestSequence, id })
}

export interface AccountLoginEvent { requestId: number; provider: 'ytm'; error: string | null }
export async function onAccountLogin(callback: (event: AccountLoginEvent) => void): Promise<UnlistenFn | null> {
  if (!isDesktop()) return null
  return listen<AccountLoginEvent>('account:login', ({ payload }) => callback(payload))
}
export function beginYtmLogin() {
  const requestId = ++requestSequence
  return { requestId, result: invoke<CredentialAck>('ytm_login', { requestId }) }
}
export function cancelAccount(provider: 'ytm' | 'spotify'): Promise<void> {
  return invoke<void>('account_cancel', { provider })
}
export function loginSpotify(clientId: string, port: number): Promise<CredentialAck> {
  return invoke<CredentialAck>('spotify_login', { requestId: ++requestSequence, clientId, port })
}
export function syncSpotify(): Promise<{ requestId: number; summary: { playlists: number; tracks: number } }> {
  return invoke('spotify_sync', { requestId: ++requestSequence })
}

export interface LibraryTrack {
  id: string; title: string; artist: string; album: string | null; durationMs: number
  isrc: string | null; loved: boolean; matchStatus: string
}
export interface LibraryPlaylist { id: string; name: string; platform: string; count: number; pinned: boolean }
export interface LibraryData { tracks: LibraryTrack[]; playlists: LibraryPlaylist[] }
export interface LibraryResponse<T> { requestId: number; data: T }
export interface ImportSummary { playlistId: string; tracks: number }
export interface LibrarySource { sourceId: number; path: string | null; stream: ResolvedAudioStream | null }
export function readLibrary(playlist: string | null = null): Promise<LibraryResponse<LibraryData>> {
  return invoke('library_read', { requestId: ++requestSequence, playlist })
}
export function loveTrack(id: string, loved: boolean): Promise<LibraryResponse<null>> {
  return invoke('library_love', { requestId: ++requestSequence, id, loved })
}
export function loveTracks(ids: string[], loved: boolean): Promise<LibraryResponse<number>> {
  return invoke('library_love_many', { requestId: ++requestSequence, ids, loved })
}
export function readPlaylists(): Promise<LibraryResponse<LibraryPlaylist[]>> {
  return invoke('library_playlists', { requestId: ++requestSequence })
}
export function setPinnedPlaylists(ids: string[]): Promise<LibraryResponse<null>> {
  return invoke('library_set_pinned', { requestId: ++requestSequence, ids })
}
export async function choosePlaylistFile(): Promise<string | null> {
  const selected = await open({ title: t('导入歌单'), multiple: false, directory: false, filters: [{ name: t('歌单'), extensions: ['csv', 'm3u', 'm3u8'] }] })
  return typeof selected === 'string' ? selected : null
}
export function importPlaylistFile(file: string): Promise<LibraryResponse<ImportSummary>> {
  return invoke('playlist_import_file', { requestId: ++requestSequence, file })
}
export function importPlaylistUrl(url: string): Promise<LibraryResponse<ImportSummary>> {
  return invoke('playlist_import_url', { requestId: ++requestSequence, url })
}
export interface LocalImportProgress {
  requestId: number; discovered: number; processed: number; imported: number; skipped: number
}
export type NativeFileDrop = { type: 'enter' | 'leave' } | { type: 'drop'; paths: string[] }
/** Native main-webview paths only. Browser DataTransfer/URLs never become local paths. */
export async function onNativeFileDrop(callback: (event: NativeFileDrop) => void): Promise<UnlistenFn | null> {
  if (!isDesktop()) return null
  const target = { kind: 'Webview' as const, label: 'main' }
  const subscriptions = await Promise.allSettled([
    listen('tauri://drag-enter', () => callback({ type: 'enter' }), { target }),
    listen('tauri://drag-leave', () => callback({ type: 'leave' }), { target }),
    listen<{ paths: string[] }>('tauri://drag-drop', ({ payload }) => callback({ type: 'drop', paths: payload.paths }), { target }),
  ])
  const dispose = () => { for (const result of subscriptions) if (result.status === 'fulfilled') result.value() }
  const failure = subscriptions.find(result => result.status === 'rejected')
  if (failure?.status === 'rejected') { dispose(); throw failure.reason }
  return dispose
}
export interface LocalImportSummary extends ImportSummary { skipped: number; warnings: string[] }
export async function chooseLocalImportPaths(): Promise<string[]> {
  if (!isDesktop()) return []
  const selected = await open({ title: t('导入本地音乐'), multiple: true, directory: false, filters: [{ name: t('音乐'), extensions: ['flac', 'mp3', 'wav', 'ogg', 'opus', 'webm', 'm4a', 'aac'] }] })
  return selected ? (Array.isArray(selected) ? selected : [selected]) : []
}
export async function chooseLocalImportFolder(): Promise<string | null> {
  if (!isDesktop()) return null
  const selected = await open({ title: t('选择音乐文件夹'), multiple: false, directory: true })
  return typeof selected === 'string' ? selected : null
}
export function beginLocalLibraryImport(files: string[]) {
  const requestId = ++requestSequence
  return { requestId, result: invoke<LibraryResponse<LocalImportSummary>>('library_import_local', { requestId, files }) }
}
export function importLocalLibrary(files: string[]): Promise<LibraryResponse<LocalImportSummary>> {
  return beginLocalLibraryImport(files).result
}
export function cancelLocalImport(requestId: number): Promise<void> {
  return invoke('library_import_local_cancel', { importId: requestId })
}
export async function onLocalImportProgress(callback: (event: LocalImportProgress) => void): Promise<UnlistenFn | null> {
  if (!isDesktop()) return null
  return listen<LocalImportProgress>('library:local-import', ({ payload }) => callback(payload))
}
export function resolveLibraryTrack(id: string, excluded: number[]): Promise<LibraryResponse<LibrarySource>> {
  return invoke('library_resolve', { requestId: ++requestSequence, id, excluded })
}
export interface MatchProgress { requestId: number; completed: number; total: number; running: boolean }
export function beginBackgroundMatch() {
  const requestId = ++requestSequence
  return { requestId, result: invoke('library_match_start', { requestId }) }
}
export function cancelBackgroundMatch(): Promise<void> { return invoke('library_match_cancel') }
export async function onMatchProgress(callback: (event: MatchProgress) => void): Promise<UnlistenFn | null> {
  if (!isDesktop()) return null
  return listen<MatchProgress>('library:match', ({ payload }) => callback(payload))
}

export type RecommendationBucket = 'safe' | 'explore'
export type PlaybackOrigin = 'manual' | 'playlist' | 'rec_safe' | 'rec_explore' | 'llm_dj'
export interface PlaybackContext { trackId: string; origin: PlaybackOrigin }
export interface RecommendationItem { track: LibraryTrack; bucket: RecommendationBucket; reason: string }
export interface RecommendationQueue { items: RecommendationItem[]; notice: string }
export function generateRecommendations(online: boolean, useLastfm: boolean): Promise<LibraryResponse<RecommendationQueue>> {
  return invoke('recommendations_generate', { requestId: ++requestSequence, online, useLastfm })
}
export function cancelRecommendations(): Promise<void> { return invoke('recommendations_cancel') }
export function banRecommendation(id: string): Promise<LibraryResponse<null>> {
  return invoke('recommendations_ban', { requestId: ++requestSequence, id })
}
export function importDjJson(json: string): Promise<LibraryResponse<RecommendationQueue>> {
  return invoke('recommendations_dj', { requestId: ++requestSequence, json })
}
export function getDjContext(): Promise<LibraryResponse<unknown>> {
  return invoke('recommendations_dj_context', { requestId: ++requestSequence })
}

export function registerPlaybackTrack(candidate: TrackCandidate): Promise<LibraryResponse<LibraryTrack>> {
  return invoke('library_register_playback', { requestId: ++requestSequence, candidate })
}

export interface BackupSummary { tracks: number; playlists: number; loved: number; banned: number; history: number; sha256: string }
export type ExportFormat = 'json' | 'csv' | 'm3u8'
export async function chooseExportFile(format: ExportFormat): Promise<string | null> {
  if (!isDesktop()) return null
  return save({ title: format === 'json' ? t('备份完整曲库') : t('导出当前列表'), defaultPath: `melo-${format === 'json' ? 'library' : 'playlist'}.${format}`, filters: [{ name: format.toUpperCase(), extensions: [format] }] })
}
export async function chooseBackupFile(): Promise<string | null> {
  if (!isDesktop()) return null
  const selected = await open({ title: t('选择完整 JSON 备份'), multiple: false, directory: false, filters: [{ name: 'Melo JSON 备份', extensions: ['json'] }] })
  return typeof selected === 'string' ? selected : null
}
export function exportMetadata(file: string, format: ExportFormat, playlist: string | null): Promise<LibraryResponse<null>> {
  return invoke('metadata_export', { requestId: ++requestSequence, file, format, playlist })
}
export function inspectBackup(file: string): Promise<LibraryResponse<BackupSummary>> {
  return invoke('metadata_inspect', { requestId: ++requestSequence, file })
}
export function stageRestore(file: string, sha256: string): Promise<LibraryResponse<BackupSummary>> {
  return invoke('metadata_restore_stage', { requestId: ++requestSequence, file, sha256 })
}
export function pendingRestore(cancel = false): Promise<LibraryResponse<BackupSummary | null>> {
  return invoke('metadata_restore_pending', { requestId: ++requestSequence, cancel })
}

export interface LyricWord { startMs: number; endMs: number; text: string }
export interface LyricLine { startMs: number | null; endMs: number | null; text: string; words: LyricWord[]; translation: string | null }
export interface Lyrics { provider: string; format: string; lines: LyricLine[] }
export interface LyricsResult { lyrics: Lyrics | null; diagnostics: string[] }
export function lookupLyrics(id: string, online = false): Promise<LibraryResponse<LyricsResult>> {
  return invoke('lyrics_lookup', { requestId: ++requestSequence, id, online })
}

export interface MediaControl { loadId: number; action: 'play' | 'pause' | 'toggle' | 'next' | 'previous' | 'stop' | 'seek'; positionMs: number | null }
export async function onMediaControl(callback: (event: MediaControl) => void): Promise<UnlistenFn | null> {
  if (!isDesktop()) return null
  return listen<MediaControl>('media:control', ({ payload }) => callback(payload))
}
/** Windows plugin owns native hit testing, measured DPI geometry and fallback controls. */
export async function prepareWindowDecoration(): Promise<'custom' | 'native' | 'existing'> {
  if (!isDesktop()) return 'existing'
  return invoke('window_decoration_ready')
}

export type SelfhostKind = 'opensubsonic' | 'http'
export interface SelfhostConfig { kind: SelfhostKind; baseUrl: string; username: string; password: string; headerName: string; headerValue: string; allowInsecure: boolean }
export function configureSelfhost(config: SelfhostConfig): Promise<CredentialAck> {
  return invoke('selfhost_configure', { requestId: ++requestSequence, config })
}
export function checkSelfhost(kind: SelfhostKind) {
  const requestId = ++requestSequence
  return { requestId, result: invoke<CredentialAck>('selfhost_check', { requestId, kind }) }
}
export function importSelfhost(kind: SelfhostKind, query: string) {
  const requestId = ++requestSequence
  return { requestId, result: invoke<LibraryResponse<ImportSummary>>('selfhost_import', { requestId, kind, query }) }
}
export function cancelSelfhost(requestId: number): Promise<void> {
  return invoke('selfhost_cancel', { requestId })
}

export interface UpdateStatus { requestId: number; enabled: boolean; readyVersion: string | null }
export function getUpdatePreferences(enabled?: boolean): Promise<UpdateStatus> {
  return invoke('updater_preferences', { requestId: ++requestSequence, enabled: enabled ?? null })
}
export function checkForUpdates(): Promise<UpdateStatus> {
  return invoke('updater_check', { requestId: ++requestSequence })
}
export async function installPreparedUpdate(): Promise<void> {
  await invoke<UpdateStatus>('updater_install', { requestId: ++requestSequence })
  await invoke('plugin:process|restart')
}
