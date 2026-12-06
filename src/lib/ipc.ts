import { invoke } from '@tauri-apps/api/core'

let requestSequence = 0

export interface AppStatus {
  requestId: number
  ready: boolean
  version: string
}

/** The only frontend boundary for native Tauri commands. */
export async function getAppStatus(): Promise<AppStatus | null> {
  if (!('__TAURI_INTERNALS__' in window)) return null
  const requestId = ++requestSequence
  return invoke<AppStatus>('app_status', { requestId })
}
