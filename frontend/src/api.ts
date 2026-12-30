import type {
  BatchRecord,
  BrowseResponse,
  CountAuditResponse,
  EvolutionRunResult,
  FinderDetailResponse,
  FinderFavorite,
  FinderListResponse,
  HealthResponse,
  OrganizationPlan,
  RagQueryResponse,
  ScanSummary,
  SearchResult,
  TidySettings,
  VirtualTreeSnapshot,
  WatcherEvent,
  WatcherStatus,
} from './types'

async function request<T>(url: string, init?: RequestInit): Promise<T> {
  const res = await fetch(url, {
    headers: { 'Content-Type': 'application/json', ...(init?.headers ?? {}) },
    ...init,
  })
  if (!res.ok) {
    let detail = `HTTP ${res.status}`
    try {
      const body = await res.json()
      if (body?.detail) detail = String(body.detail)
    } catch {
      // ignore
    }
    throw new Error(detail)
  }
  return res.json() as Promise<T>
}

export const api = {
  health(profile: string) {
    return request<HealthResponse>(`/api/health?profile=${encodeURIComponent(profile)}`)
  },
  getSettings(profile: string) {
    return request<TidySettings>(`/api/settings?profile=${encodeURIComponent(profile)}`)
  },
  saveSettings(profile: string, settings: TidySettings) {
    return request<TidySettings>(`/api/settings?profile=${encodeURIComponent(profile)}`, {
      method: 'PUT',
      body: JSON.stringify(settings),
    })
  },
  createDemo(baseDir?: string) {
    return request<{ ok: boolean; base_dir: string; source_dir: string; target_root: string }>(
      '/api/demo/create',
      {
        method: 'POST',
        body: JSON.stringify({ base_dir: baseDir ?? null }),
      },
    )
  },
  createPlan(payload: {
    profile: string
    source_dir: string
    target_root: string
    mode: 'existing' | 'auto_cluster' | 'hybrid'
    threshold?: number
    organize_versions?: boolean
  }) {
    return request<{ plan: OrganizationPlan; scan_summary: ScanSummary }>('/api/plan', {
      method: 'POST',
      body: JSON.stringify(payload),
    })
  },
  getLatestPlan(profile: string) {
    return request<{ plan: OrganizationPlan | null }>(
      `/api/plans/latest?profile=${encodeURIComponent(profile)}`,
    )
  },
  patchThreshold(profile: string, planId: string, threshold: number) {
    return request<{ plan: OrganizationPlan }>(
      `/api/plans/${encodeURIComponent(planId)}/threshold?profile=${encodeURIComponent(profile)}`,
      {
        method: 'PATCH',
        body: JSON.stringify({ threshold }),
      },
    )
  },
  patchPlanItem(
    profile: string,
    planId: string,
    itemId: string,
    patch: {
      target_folder?: string
      use_standard_name?: boolean
      selected?: boolean
      record_user_feedback?: boolean
    },
  ) {
    return request<{ plan: OrganizationPlan }>(
      `/api/plans/${encodeURIComponent(planId)}/items/${encodeURIComponent(itemId)}?profile=${encodeURIComponent(profile)}`,
      {
        method: 'PATCH',
        body: JSON.stringify(patch),
      },
    )
  },
  bulkUpdatePlanItems(
    profile: string,
    planId: string,
    payload: {
      item_ids: string[]
      target_folder?: string
      use_standard_name?: boolean
      selected?: boolean
      record_user_feedback?: boolean
    },
  ) {
    return request<{ plan: OrganizationPlan }>(
      `/api/plans/${encodeURIComponent(planId)}/bulk-update?profile=${encodeURIComponent(profile)}`,
      {
        method: 'POST',
        body: JSON.stringify(payload),
      },
    )
  },
  revealPath(path: string) {
    return request<{ ok: boolean; path: string }>('/api/fs/reveal', {
      method: 'POST',
      body: JSON.stringify({ path }),
    })
  },
  openPath(path: string) {
    return request<{ ok: boolean; path: string }>('/api/fs/open', {
      method: 'POST',
      body: JSON.stringify({ path }),
    })
  },
  fsFavorites() {
    return request<{
      os: string
      favorites: FinderFavorite[]
      drives: { name: string; path: string }[]
    }>('/api/fs/favorites')
  },
  fsList(path: string | undefined, profile: string, showHidden = false) {
    const params = new URLSearchParams({ profile, show_hidden: String(showHidden) })
    if (path) params.set('path', path)
    return request<FinderListResponse>(`/api/fs/list?${params.toString()}`)
  },
  fsDetail(path: string, profile: string) {
    const params = new URLSearchParams({ path, profile })
    return request<FinderDetailResponse>(`/api/fs/detail?${params.toString()}`)
  },
  fsMkdir(parentPath: string, name: string, profile = 'work') {
    return request<{ ok: boolean; path: string; name: string }>('/api/fs/mkdir', {
      method: 'POST',
      body: JSON.stringify({ parent_path: parentPath, name, profile }),
    })
  },
  fsRename(path: string, newName: string, profile: string) {
    return request<{ ok: boolean; path: string; name: string }>('/api/fs/rename', {
      method: 'POST',
      body: JSON.stringify({ path, new_name: newName, profile }),
    })
  },
  fsIndex(path: string, profile: string, recursive = true) {
    return request<{ scan_summary: ScanSummary; indexed_files_count: number }>('/api/fs/index', {
      method: 'POST',
      body: JSON.stringify({ path, profile, recursive }),
    })
  },
  ragQuery(payload: {
    profile: string
    query: string
    top_k?: number
    path_prefix?: string | null
  }) {
    return request<RagQueryResponse>('/api/rag/query', {
      method: 'POST',
      body: JSON.stringify(payload),
    })
  },
  thumbnailUrl(path: string) {
    return `/api/fs/thumbnail?path=${encodeURIComponent(path)}`
  },
  getVirtualTree(profile: string, mode?: 'hybrid' | 'auto_cluster') {
    const params = new URLSearchParams({ profile })
    if (mode) params.set('mode', mode)
    return request<VirtualTreeSnapshot>(`/api/virtual-tree?${params.toString()}`)
  },
  rebuildVirtualTree(payload: {
    profile: string
    scan_dirs?: string[]
    mode: 'hybrid' | 'auto_cluster'
  }) {
    return request<VirtualTreeSnapshot>('/api/virtual-tree/rebuild', {
      method: 'POST',
      body: JSON.stringify(payload),
    })
  },
  virtualTreeFolder(folder: string, profile: string) {
    const params = new URLSearchParams({ folder, profile })
    return request<FinderListResponse>(`/api/virtual-tree/folder?${params.toString()}`)
  },
  renameVirtualFolder(profile: string, oldFolder: string, newFolder: string) {
    return request<VirtualTreeSnapshot>('/api/virtual-tree/rename-folder', {
      method: 'POST',
      body: JSON.stringify({ profile, old_folder: oldFolder, new_folder: newFolder }),
    })
  },
  moveFileInVirtualTree(profile: string, fileId: string, targetFolder: string) {
    return request<VirtualTreeSnapshot>('/api/virtual-tree/move-file', {
      method: 'POST',
      body: JSON.stringify({ profile, file_id: fileId, target_folder: targetFolder }),
    })
  },
  applyPlan(profile: string, planId: string, itemIds?: string[]) {
    return request<{ batch: BatchRecord; plan: OrganizationPlan }>(
      `/api/plans/${encodeURIComponent(planId)}/apply?profile=${encodeURIComponent(profile)}`,
      {
        method: 'POST',
        body: JSON.stringify({ item_ids: itemIds ?? null }),
      },
    )
  },
  listBatches(profile: string) {
    return request<{ batches: BatchRecord[] }>(
      `/api/batches?profile=${encodeURIComponent(profile)}`,
    )
  },
  rollbackBatch(profile: string, batchId: string) {
    return request<{ batch: BatchRecord }>(
      `/api/batches/${encodeURIComponent(batchId)}/rollback?profile=${encodeURIComponent(profile)}`,
      { method: 'POST' },
    )
  },
  search(profile: string, query: string, topK = 15) {
    return request<{ query: string; count: number; results: SearchResult[] }>(
      `/api/search?profile=${encodeURIComponent(profile)}&q=${encodeURIComponent(query)}&top_k=${topK}`,
    )
  },
  watcherEvents(profile: string) {
    return request<{ status: WatcherStatus; events: WatcherEvent[] }>(
      `/api/watcher/events?profile=${encodeURIComponent(profile)}`,
    )
  },
  watcherStart(payload: {
    profile: string
    watch_dir: string
    target_root: string
    auto_move: boolean
  }) {
    return request<WatcherStatus>('/api/watcher/start', {
      method: 'POST',
      body: JSON.stringify(payload),
    })
  },
  watcherStop() {
    return request<WatcherStatus>('/api/watcher/stop', { method: 'POST' })
  },
  watcherApprove(profile: string, eventId: string) {
    return request<{ event: WatcherEvent; batch: BatchRecord }>(
      `/api/watcher/events/${encodeURIComponent(eventId)}/approve?profile=${encodeURIComponent(profile)}`,
      { method: 'POST' },
    )
  },
  watcherDismiss(profile: string, eventId: string) {
    return request<{ event: WatcherEvent }>(
      `/api/watcher/events/${encodeURIComponent(eventId)}/dismiss?profile=${encodeURIComponent(profile)}`,
      { method: 'POST' },
    )
  },
  browse(path?: string) {
    const q = path ? `?path=${encodeURIComponent(path)}` : ''
    return request<BrowseResponse>(`/api/fs/browse${q}`)
  },
  autoSyncStatus() {
    return request<{
      running: boolean
      phase: 'idle' | 'scanning' | 'building_tree'
      profile: string
      current_dir: string
      scanned_dirs_done: number
      scanned_dirs_total: number
      indexed_files: number
      total_virtual_folders: number
      watched_dirs: string[]
      last_synced_at: string | null
      error: string | null
    }>('/api/auto-sync/status')
  },
  triggerAutoSync(payload: {
    profile: string
    extra_dirs?: string[]
    mode?: 'hybrid' | 'auto_cluster'
  }) {
    return request<{ running: boolean; phase: string }>('/api/auto-sync/trigger', {
      method: 'POST',
      body: JSON.stringify(payload),
    })
  },
  evolutionHistory(profile: string, limit = 15) {
    return request<{
      profile: string
      latest_generation: number
      runs: EvolutionRunResult[]
    }>(`/api/evolution/history?profile=${encodeURIComponent(profile)}&limit=${limit}`)
  },
  runEvolution(profile: string) {
    return request<{ evolution: EvolutionRunResult; virtual_tree: VirtualTreeSnapshot }>(
      `/api/evolution/run?profile=${encodeURIComponent(profile)}`,
      { method: 'POST' },
    )
  },
  auditCounts(profile: string) {
    return request<CountAuditResponse>(
      `/api/audit/counts?profile=${encodeURIComponent(profile)}`,
    )
  },
}

export function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`
  if (bytes < 1024 * 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(1)} MB`
  return `${(bytes / (1024 * 1024 * 1024)).toFixed(2)} GB`
}

export function formatDateTime(iso: string): string {
  if (!iso) return ''
  try {
    const d = new Date(iso)
    const mm = String(d.getMonth() + 1).padStart(2, '0')
    const dd = String(d.getDate()).padStart(2, '0')
    const hh = String(d.getHours()).padStart(2, '0')
    const mi = String(d.getMinutes()).padStart(2, '0')
    return `${mm}/${dd} · ${hh}:${mi}`
  } catch {
    return iso.slice(0, 16)
  }
}
