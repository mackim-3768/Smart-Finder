import { useEffect, useRef, useState } from 'react'
import {
  ChevronLeft,
  ChevronRight,
  Columns3,
  Download,
  FileText,
  FolderPlus,
  FolderTree,
  HardDrive,
  Home,
  LayoutGrid,
  List,
  Loader2,
  Monitor,
  MoreHorizontal,
  SlidersHorizontal,
  Sparkles,
} from 'lucide-react'
import { api } from './api'
import { useI18n } from './i18n'
import { FinderView, MacFolderIcon, type FinderViewMode } from './components/FinderView'
import { FolderPickerModal } from './components/FolderPickerModal'
import { RagSearchBar } from './components/RagSearchBar'
import { SettingsView } from './components/SettingsView'
import { VirtualTreeBlueprintView } from './components/VirtualTreeBlueprintView'
import type {
  EvolutionRunResult,
  FinderFavorite,
  FinderListResponse,
  HealthResponse,
  TidySettings,
  VirtualTreeSnapshot,
} from './types'

type ActiveScreen = 'finder' | 'blueprint' | 'settings'

export function App() {
  const { setLang, t } = useI18n()
  const [screen, setScreen] = useState<ActiveScreen>('finder')
  const [profile, setProfile] = useState<'work' | 'personal'>('work')
  const [health, setHealth] = useState<HealthResponse | null>(null)
  const [settings, setSettings] = useState<TidySettings | null>(null)
  const [virtualTree, setVirtualTree] = useState<VirtualTreeSnapshot | null>(null)
  const [evolutionRuns, setEvolutionRuns] = useState<EvolutionRunResult[]>([])

  // Finder 탐색 상태 (기본값 = macOS Finder 컬럼 보기!)
  const [favorites, setFavorites] = useState<FinderFavorite[]>([])
  const [drives, setDrives] = useState<{ name: string; path: string }[]>([])
  const [finderViewMode, setFinderViewMode] = useState<FinderViewMode>('columns')
  const [showHidden, setShowHidden] = useState(false)
  const [listing, setListing] = useState<FinderListResponse | null>(null)
  const [selectedPath, setSelectedPath] = useState<string | null>(null)
  const [navHistory, setNavHistory] = useState<string[]>([])
  const [navIdx, setNavIdx] = useState(-1)

  const [busy, setBusy] = useState(false)
  const [syncInfo, setSyncInfo] = useState<{
    running: boolean
    phase: string
    current_dir: string
    indexed_files: number
    watched_dirs: string[]
  } | null>(null)
  const [moreMenuOpen, setMoreMenuOpen] = useState(false)
  const [scanPickerOpen, setScanPickerOpen] = useState(false)
  const [toast, setToast] = useState<{ msg: string; tone: 'info' | 'error' } | null>(null)
  const moreRef = useRef<HTMLDivElement>(null)

  const notify = (msg: string, tone: 'info' | 'error' = 'info') => {
    setToast({ msg, tone })
    window.setTimeout(() => {
      setToast((prev) => (prev?.msg === msg ? null : prev))
    }, 3200)
  }

  useEffect(() => {
    const onOutside = (e: MouseEvent) => {
      if (moreRef.current && !moreRef.current.contains(e.target as Node)) {
        setMoreMenuOpen(false)
      }
    }
    document.addEventListener('mousedown', onOutside)
    return () => document.removeEventListener('mousedown', onOutside)
  }, [])

  const loadDirectory = async (
    targetPath: string,
    activeProfile: string,
    opts?: { pushHistory?: boolean; selectAfter?: string | null; hidden?: boolean },
  ) => {
    try {
      const isVirt = targetPath.startsWith('__VIRTUAL__:')
      const res = isVirt
        ? await api.virtualTreeFolder(targetPath.replace('__VIRTUAL__:', ''), activeProfile)
        : await api.fsList(targetPath, activeProfile, opts?.hidden ?? showHidden)
      setListing(res)
      setSelectedPath(opts?.selectAfter ?? null)
      if (opts?.pushHistory !== false) {
        setNavHistory((prev) => {
          const sliced = prev.slice(0, navIdx + 1)
          if (sliced[sliced.length - 1] === res.current) return sliced
          const next = [...sliced, res.current]
          setNavIdx(next.length - 1)
          return next
        })
      }
    } catch (e) {
      notify(e instanceof Error ? e.message : t.errOpenFolder, 'error')
    }
  }

  const bootstrap = async (activeProfile: string) => {
    try {
      const [h, st, fav, vt, evo] = await Promise.all([
        api.health(activeProfile),
        api.getSettings(activeProfile),
        api.fsFavorites(),
        api.getVirtualTree(activeProfile),
        api.evolutionHistory(activeProfile),
      ])
      setHealth(h)
      setSettings(st)
      if (st.language === 'en' || st.language === 'ko') {
        setLang(st.language)
      }
      setFavorites(fav.favorites.filter((f) => f.id !== 'organized'))
      setDrives(fav.drives)
      setVirtualTree(vt)
      setEvolutionRuns(evo.runs)

      const initialDir =
        listing?.current ||
        (vt.total_files > 0
          ? '__VIRTUAL__:'
          : fav.favorites.find((f) => f.id === 'home')?.path || h.default_downloads)
      if (initialDir) {
        await loadDirectory(initialDir, activeProfile, { pushHistory: navHistory.length === 0 })
      }
    } catch (e) {
      notify(e instanceof Error ? e.message : t.errBackendConnect, 'error')
    }
  }

  useEffect(() => {
    void bootstrap(profile)
  }, [profile])

  // 백그라운드 자동 인덱싱 진행률 폴링 (돌고 있을 때만 표시, 끝나면 AI 폴더 트리 자동 갱신!)
  useEffect(() => {
    let wasRunning = false
    let active = true
    const poll = async () => {
      try {
        const st = await api.autoSyncStatus()
        if (!active) return
        setSyncInfo({
          running: st.running,
          phase: st.phase,
          current_dir: st.current_dir,
          indexed_files: st.indexed_files,
          watched_dirs: st.watched_dirs,
        })
        if (wasRunning && !st.running) {
          const [h, vt, evo] = await Promise.all([
            api.health(profile),
            api.getVirtualTree(profile),
            api.evolutionHistory(profile),
          ])
          if (!active) return
          setHealth(h)
          setVirtualTree(vt)
          setEvolutionRuns(evo.runs)
          if (listing?.is_virtual) {
            await loadDirectory(listing.current, profile, { pushHistory: false })
          }
        }
        wasRunning = st.running
      } catch {
        // ignore transient poll error
      }
    }
    void poll()
    const timer = window.setInterval(() => void poll(), 1800)
    return () => {
      active = false
      window.clearInterval(timer)
    }
  }, [profile, listing?.current, listing?.is_virtual])

  const handleNavigate = (dirPath: string) => {
    setScreen('finder')
    void loadDirectory(dirPath, profile, { pushHistory: true })
  }

  const handleOpenVirtualFolder = (folderPath: string) => {
    const clean = folderPath.replace(/^\/+|\/+$/g, '')
    setScreen('finder')
    void loadDirectory(`__VIRTUAL__:${clean}`, profile, { pushHistory: true })
  }

  const handleBack = () => {
    if (navIdx <= 0) return
    const prevIdx = navIdx - 1
    setNavIdx(prevIdx)
    setScreen('finder')
    void loadDirectory(navHistory[prevIdx], profile, { pushHistory: false })
  }

  const handleForward = () => {
    if (navIdx >= navHistory.length - 1) return
    const nextIdx = navIdx + 1
    setNavIdx(nextIdx)
    setScreen('finder')
    void loadDirectory(navHistory[nextIdx], profile, { pushHistory: false })
  }

  const handleIndexPath = async (dirPath: string) => {
    if (!dirPath || dirPath.startsWith('__VIRTUAL__:')) return
    setBusy(true)
    try {
      const res = await api.fsIndex(dirPath, profile, true)
      const [h, vt] = await Promise.all([api.health(profile), api.getVirtualTree(profile)])
      setHealth(h)
      setVirtualTree(vt)
      notify(t.msgIndexed(res.scan_summary.total_indexed))
    } catch (e) {
      notify(e instanceof Error ? e.message : t.errIndexFailed, 'error')
    } finally {
      setBusy(false)
    }
  }

  const handleRebuildVirtualTree = async (
    newMode: 'hybrid' | 'auto_cluster',
    scanDirs?: string[],
  ) => {
    setBusy(true)
    try {
      const vt = await api.rebuildVirtualTree({ profile, mode: newMode, scan_dirs: scanDirs })
      setVirtualTree(vt)
      const h = await api.health(profile)
      setHealth(h)
      if (listing?.is_virtual) {
        await loadDirectory(listing.current, profile, { pushHistory: false })
      }
      notify(t.msgTreeRebuilt(vt.total_folders))
    } catch (e) {
      notify(e instanceof Error ? e.message : t.errTreeFailed, 'error')
    } finally {
      setBusy(false)
    }
  }

  const handleRunEvolution = async () => {
    setBusy(true)
    try {
      const res = await api.runEvolution(profile)
      setVirtualTree(res.virtual_tree)
      const evo = await api.evolutionHistory(profile)
      setEvolutionRuns(evo.runs)
      if (listing?.is_virtual) {
        await loadDirectory(listing.current, profile, { pushHistory: false })
      }
      notify(res.evolution.summary)
    } catch (e) {
      notify(e instanceof Error ? e.message : t.errEvolutionFailed, 'error')
    } finally {
      setBusy(false)
    }
  }

  const handleRunDemo = async () => {
    setBusy(true)
    try {
      const demo = await api.createDemo()
      const vt = await api.rebuildVirtualTree({
        profile,
        scan_dirs: [demo.source_dir],
        mode: 'hybrid',
      })
      const [h, fav] = await Promise.all([api.health(profile), api.fsFavorites()])
      setVirtualTree(vt)
      setHealth(h)
      setFavorites(fav.favorites.filter((f) => f.id !== 'organized'))
      await loadDirectory('__VIRTUAL__:', profile, { pushHistory: true })
      notify(t.msgDemoCreated(vt.total_files))
    } catch (e) {
      notify(e instanceof Error ? e.message : t.errDemoFailed, 'error')
    } finally {
      setBusy(false)
    }
  }

  const handleRenameVirtualFolder = async (oldFolder: string, newFolder: string) => {
    const vt = await api.renameVirtualFolder(profile, oldFolder, newFolder)
    setVirtualTree(vt)
    notify(t.msgVirtualRenamed(newFolder))
  }

  const handleOpenFile = async (p: string) => {
    try {
      await api.openPath(p)
    } catch (e) {
      notify(e instanceof Error ? e.message : t.errOpenFile, 'error')
    }
  }

  const handleRevealPath = async (p: string) => {
    try {
      await api.revealPath(p)
    } catch (e) {
      notify(e instanceof Error ? e.message : t.errRevealPath, 'error')
    }
  }

  const getFavLabel = (fav: FinderFavorite) => {
    if (fav.id === 'home') return t.favHome
    if (fav.id === 'desktop') return t.favDesktop
    if (fav.id === 'downloads') return t.favDownloads
    if (fav.id === 'documents') return t.favDocuments
    if (fav.id === 'demo') return t.favDemo
    return fav.label
  }

  const renderFavIcon = (icon: string) => {
    const cls = 'w-4 h-4 text-[#007aff] shrink-0'
    if (icon === 'sparkles') return <Sparkles className={cls} />
    if (icon === 'home') return <Home className={cls} />
    if (icon === 'monitor') return <Monitor className={cls} />
    if (icon === 'download') return <Download className={cls} />
    return <FileText className={cls} />
  }

  const titleText =
    screen === 'blueprint'
      ? t.aiFolderStructureTitle
      : screen === 'settings'
        ? t.settingsPageTitle
        : listing?.current === '__VIRTUAL__:'
          ? t.allAiFolders
          : listing?.breadcrumbs[listing.breadcrumbs.length - 1]?.name || 'Smart Finder'

  return (
    <div className="h-screen w-screen flex bg-white text-[#1d1d1f] overflow-hidden">
      {/* ========== 좌측 macOS Finder 사이드바 (극도로 단순한 188px) ========== */}
      <aside className="w-[188px] shrink-0 border-r border-[#e5e5ea] bg-[#f2f2f7] flex flex-col min-h-0">
        {/* macOS 트래픽 라이트 전용 여백 (우측 52px 툴바와 높이 일치 — 절대 안 겹침) */}
        <div className="h-[52px] shrink-0 titlebar-drag" />

        <div className="flex-1 overflow-y-auto px-2 pb-4 space-y-4 text-[13px]">
          {/* 섹션 1: AI가 프로젝트/작업 연관성으로 자동 생성한 가상 폴더 */}
          <div>
            <div className="px-2.5 mb-1 text-[11px] font-semibold text-[#86868b]">
              {t.aiFolders}
            </div>
            <div className="space-y-0.5">
              <button
                type="button"
                onClick={() => setScreen('blueprint')}
                className={`w-full flex items-center justify-between gap-2 rounded-md px-2.5 py-1 text-left transition ${
                  screen === 'blueprint'
                    ? 'bg-black/[0.08] text-[#1d1d1f] font-medium'
                    : 'text-[#1d1d1f] hover:bg-black/[0.04]'
                }`}
              >
                <span className="flex items-center gap-2 min-w-0">
                  <FolderTree className="w-4 h-4 text-[#007aff] shrink-0" />
                  <span className="truncate">{t.structureTable}</span>
                </span>
                {virtualTree && virtualTree.total_folders > 0 && (
                  <span className="text-[11px] text-[#86868b]">{virtualTree.total_folders}</span>
                )}
              </button>

              <button
                type="button"
                onClick={() => handleOpenVirtualFolder('')}
                className={`w-full flex items-center justify-between gap-2 rounded-md px-2.5 py-1 text-left transition ${
                  screen === 'finder' && listing?.current === '__VIRTUAL__:'
                    ? 'bg-black/[0.08] text-[#1d1d1f] font-medium'
                    : 'text-[#1d1d1f] hover:bg-black/[0.04]'
                }`}
              >
                <span className="flex items-center gap-2 min-w-0">
                  <Sparkles className="w-4 h-4 text-[#007aff] shrink-0" />
                  <span className="truncate">{t.allAiFolders}</span>
                </span>
              </button>

              {virtualTree?.tree_nodes.map((node) => {
                const active =
                  screen === 'finder' && listing?.current === `__VIRTUAL__:${node.full_path}`
                return (
                  <button
                    key={node.node_id}
                    type="button"
                    onClick={() => handleOpenVirtualFolder(node.full_path)}
                    className={`w-full flex items-center justify-between gap-2 rounded-md px-2.5 py-1 text-left transition ${
                      active
                        ? 'bg-black/[0.08] text-[#1d1d1f] font-medium'
                        : 'text-[#1d1d1f] hover:bg-black/[0.04]'
                    }`}
                  >
                    <span className="flex items-center gap-2 min-w-0">
                      <MacFolderIcon size={15} />
                      <span className="truncate">{node.name}</span>
                    </span>
                    <span className="text-[11px] text-[#86868b]">{node.file_count}</span>
                  </button>
                )
              })}
            </div>
          </div>

          {/* 섹션 2: 위치 (macOS Finder 그대로!) */}
          <div>
            <div className="px-2.5 mb-1 text-[11px] font-semibold text-[#86868b]">
              {t.locations}
            </div>
            <div className="space-y-0.5">
              {favorites.map((fav) => {
                const active = screen === 'finder' && listing?.current === fav.path
                const label = getFavLabel(fav)
                return (
                  <button
                    key={fav.id}
                    type="button"
                    onClick={() => {
                      if (fav.id === 'demo' && !fav.exists) {
                        void handleRunDemo()
                      } else if (fav.exists) {
                        handleNavigate(fav.path)
                      }
                    }}
                    className={`w-full flex items-center gap-2 rounded-md px-2.5 py-1 text-left transition ${
                      active
                        ? 'bg-black/[0.08] text-[#1d1d1f] font-medium'
                        : 'text-[#1d1d1f] hover:bg-black/[0.04]'
                    }`}
                  >
                    {renderFavIcon(fav.icon)}
                    <span className="truncate">{label}</span>
                  </button>
                )
              })}
              {drives.map((d) => (
                <button
                  key={d.path}
                  type="button"
                  onClick={() => handleNavigate(d.path)}
                  className="w-full flex items-center gap-2 rounded-md px-2.5 py-1 text-left text-[#1d1d1f] hover:bg-black/[0.04]"
                >
                  <HardDrive className="w-4 h-4 text-[#86868b] shrink-0" />
                  <span className="truncate">{d.name}</span>
                </button>
              ))}
            </div>
          </div>
        </div>
        {/* 백그라운드 자동 정리 중일 때만 사이드바 맨 아래에 조용히 1줄 표시 */}
        {syncInfo?.running && (
          <div className="shrink-0 border-t border-[#e5e5ea] px-3 py-2 flex items-center gap-2 text-[11px] text-[#6e6e73]">
            <Loader2 className="w-3 h-3 text-[#007aff] animate-spin shrink-0" />
            <span className="truncate">
              {syncInfo.phase === 'evolving'
                ? t.evolvingAiFolders
                : syncInfo.phase === 'building_tree'
                  ? t.buildingAiFolders
                  : t.analyzingFolder(syncInfo.current_dir, syncInfo.indexed_files)}
            </span>
          </div>
        )}
        {/* 사이드바 하단 전용 설정·튜닝 탭 버튼 */}
        <div className="shrink-0 border-t border-[#e5e5ea] p-2">
          <button
            type="button"
            onClick={() => setScreen(screen === 'settings' ? 'finder' : 'settings')}
            className={`w-full flex items-center gap-2 rounded-md px-2.5 py-1.5 text-[12px] text-left transition ${
              screen === 'settings'
                ? 'bg-black/[0.08] text-[#1d1d1f] font-medium'
                : 'text-[#6e6e73] hover:bg-black/[0.04] hover:text-[#1d1d1f]'
            }`}
          >
            <SlidersHorizontal className="w-3.5 h-3.5 text-[#007aff] shrink-0" />
            <span className="truncate">{t.sidebarSettings}</span>
          </button>
        </div>
      </aside>

      {/* ========== 우측 메인 창 (macOS Finder 딱 1줄 툴바 + 순백 콘텐츠) ========== */}
      <div className="flex-1 flex flex-col min-w-0 min-h-0 bg-white">
        <header className="h-[52px] shrink-0 border-b border-[#e5e5ea] bg-[#fbfbfd] px-3.5 flex items-center justify-between gap-3 titlebar-drag">
          {/* 좌측: ‹ › + 현재 폴더 이름 */}
          <div className="flex items-center gap-2 titlebar-no-drag min-w-0">
            <div className="flex items-center gap-0.5">
              <button
                type="button"
                onClick={handleBack}
                disabled={navIdx <= 0}
                title={t.back}
                className="rounded-md p-1 text-[#1d1d1f] hover:bg-black/[0.06] disabled:opacity-25"
              >
                <ChevronLeft className="w-4 h-4" />
              </button>
              <button
                type="button"
                onClick={handleForward}
                disabled={navIdx >= navHistory.length - 1}
                title={t.forward}
                className="rounded-md p-1 text-[#1d1d1f] hover:bg-black/[0.06] disabled:opacity-25"
              >
                <ChevronRight className="w-4 h-4" />
              </button>
            </div>
            <h1 className="text-[15px] font-semibold text-[#1d1d1f] truncate">{titleText}</h1>
          </div>

          {/* 우측: Finder 보기 전환 3버튼 + 구조표 + ··· 더보기 + RAG 검색창 */}
          <div className="flex items-center gap-2 titlebar-no-drag shrink-0">
            <div className="inline-flex items-center rounded-lg border border-black/10 bg-black/[0.03] p-0.5">
              {(
                [
                  ['icons', LayoutGrid, t.viewIcons],
                  ['list', List, t.viewList],
                  ['columns', Columns3, t.viewColumns],
                ] as [FinderViewMode, typeof List, string][]
              ).map(([vm, Icon, tip]) => (
                <button
                  key={vm}
                  type="button"
                  title={tip}
                  onClick={() => {
                    setScreen('finder')
                    setFinderViewMode(vm)
                  }}
                  className={`rounded-md p-1.5 transition ${
                    screen === 'finder' && finderViewMode === vm
                      ? 'bg-white text-[#1d1d1f] shadow-sm'
                      : 'text-[#6e6e73] hover:text-[#1d1d1f]'
                  }`}
                >
                  <Icon className="w-3.5 h-3.5" />
                </button>
              ))}
            </div>

            <button
              type="button"
              title={t.aiFolderStructureTitle}
              onClick={() => setScreen(screen === 'blueprint' ? 'finder' : 'blueprint')}
              className={`rounded-lg border p-1.5 transition ${
                screen === 'blueprint'
                  ? 'border-[#007aff]/40 bg-[#007aff]/10 text-[#007aff]'
                  : 'border-black/10 bg-black/[0.03] text-[#6e6e73] hover:text-[#1d1d1f]'
              }`}
            >
              <FolderTree className="w-3.5 h-3.5" />
            </button>

            {/* macOS Finder 스타일 `···` 더보기 메뉴 (모든 보조 기능을 여기에 깔끔히 숨김!) */}
            <div ref={moreRef} className="relative">
              <button
                type="button"
                title={t.more}
                onClick={() => setMoreMenuOpen((v) => !v)}
                className="rounded-lg border border-black/10 bg-black/[0.03] p-1.5 text-[#6e6e73] hover:text-[#1d1d1f]"
              >
                <MoreHorizontal className="w-3.5 h-3.5" />
              </button>

              {moreMenuOpen && (
                <div className="absolute right-0 top-9 z-50 w-56 rounded-xl border border-black/10 bg-white/95 backdrop-blur-xl shadow-xl py-1 text-[12px] text-[#1d1d1f]">
                  <button
                    type="button"
                    onClick={() => {
                      setMoreMenuOpen(false)
                      void handleRunEvolution()
                    }}
                    className="w-full px-3 py-1.5 text-left hover:bg-[#007aff] hover:text-white"
                  >
                    {t.evolveNowMenu}
                  </button>
                  <button
                    type="button"
                    onClick={() => {
                      setMoreMenuOpen(false)
                      void api.triggerAutoSync({ profile, mode: virtualTree?.mode ?? 'hybrid' })
                      notify(t.msgRescanStarted)
                    }}
                    className="w-full px-3 py-1.5 text-left hover:bg-[#007aff] hover:text-white"
                  >
                    {t.rescanPcMenu}
                  </button>
                  <button
                    type="button"
                    onClick={() => {
                      setMoreMenuOpen(false)
                      setScanPickerOpen(true)
                    }}
                    className="w-full flex items-center gap-2 px-3 py-1.5 text-left hover:bg-[#007aff] hover:text-white"
                  >
                    <FolderPlus className="w-3.5 h-3.5" /> {t.addWatchFolderMenu}
                  </button>
                  {listing?.current && !listing.is_virtual && (
                    <button
                      type="button"
                      onClick={() => {
                        setMoreMenuOpen(false)
                        void handleIndexPath(listing.current)
                      }}
                      className="w-full px-3 py-1.5 text-left hover:bg-[#007aff] hover:text-white"
                    >
                      {t.addCurrentToTreeMenu}
                    </button>
                  )}
                  <button
                    type="button"
                    onClick={() => {
                      setMoreMenuOpen(false)
                      void handleRebuildVirtualTree(
                        virtualTree?.mode === 'auto_cluster' ? 'hybrid' : 'auto_cluster',
                      )
                    }}
                    className="w-full px-3 py-1.5 text-left hover:bg-[#007aff] hover:text-white"
                  >
                    {virtualTree?.mode === 'auto_cluster'
                      ? t.switchToHybridMenu
                      : t.switchToAutoClusterMenu}
                  </button>
                  <div className="my-1 border-t border-black/10" />
                  <button
                    type="button"
                    onClick={() => {
                      const next = !showHidden
                      setShowHidden(next)
                      setMoreMenuOpen(false)
                      if (listing?.current && !listing.is_virtual) {
                        void loadDirectory(listing.current, profile, {
                          pushHistory: false,
                          hidden: next,
                        })
                      }
                    }}
                    className="w-full px-3 py-1.5 text-left hover:bg-[#007aff] hover:text-white"
                  >
                    {showHidden ? t.hideHiddenFiles : t.showHiddenFiles}
                  </button>
                  <button
                    type="button"
                    onClick={() => {
                      setMoreMenuOpen(false)
                      setProfile(profile === 'work' ? 'personal' : 'work')
                    }}
                    className="w-full px-3 py-1.5 text-left hover:bg-[#007aff] hover:text-white"
                  >
                    {profile === 'work'
                      ? t.switchProfileWorkToPersonal
                      : t.switchProfilePersonalToWork}
                  </button>
                  <button
                    type="button"
                    onClick={() => {
                      setMoreMenuOpen(false)
                      void handleRunDemo()
                    }}
                    className="w-full px-3 py-1.5 text-left hover:bg-[#007aff] hover:text-white"
                  >
                    {t.tryDemoMenu}
                  </button>
                  <div className="my-1 border-t border-black/10" />
                  <button
                    type="button"
                    onClick={() => {
                      setMoreMenuOpen(false)
                      setScreen('settings')
                    }}
                    className="w-full px-3 py-1.5 text-left hover:bg-[#007aff] hover:text-white"
                  >
                    {t.settingsMenu}
                  </button>
                </div>
              )}
            </div>

            {/* 상단 RAG 검색창 (Finder 우측 검색창 자리 그대로!) */}
            <RagSearchBar
              profile={profile}
              currentDir={listing?.is_virtual ? '' : listing?.current || ''}
              indexedCount={health?.indexed_files_count ?? 0}
              onJumpToFile={(parentDir, filePath) => {
                setScreen('finder')
                void loadDirectory(parentDir, profile, {
                  pushHistory: true,
                  selectAfter: filePath,
                })
              }}
              onOpenFile={(p) => void handleOpenFile(p)}
              onIndexCurrentDir={async () => {
                if (listing?.current && !listing.is_virtual) {
                  await handleIndexPath(listing.current)
                }
              }}
            />
          </div>
        </header>

        {/* 간결한 토스트 */}
        {toast && (
          <div className="fixed bottom-4 right-4 z-50 pointer-events-none">
            <div
              className={`rounded-xl px-3.5 py-2 text-xs shadow-lg border ${
                toast.tone === 'error'
                  ? 'bg-rose-50 border-rose-200 text-rose-700'
                  : 'bg-[#1d1d1f]/90 border-black/10 text-white'
              }`}
            >
              {toast.msg}
            </div>
          </div>
        )}

        {/* 본문 */}
        <main className="flex-1 min-h-0 overflow-hidden">
          {screen === 'settings' ? (
            <SettingsView
              profile={profile}
              settings={settings}
              onChangeProfile={setProfile}
              onAddWatchedFolder={() => setScanPickerOpen(true)}
              onNotify={notify}
              onSave={async (updated, resyncAfter) => {
                const saved = await api.saveSettings(profile, updated)
                setSettings(saved)
                if (resyncAfter) {
                  await api.triggerAutoSync({ profile, mode: virtualTree?.mode ?? 'hybrid' })
                  notify(t.msgRescanStarted)
                } else {
                  notify(t.msgSettingsSaved)
                }
              }}
            />
          ) : screen === 'blueprint' ? (
            <VirtualTreeBlueprintView
              snapshot={virtualTree}
              evolutionRuns={evolutionRuns}
              busy={busy}
              onRebuildMode={(m) => void handleRebuildVirtualTree(m)}
              onRunEvolution={() => void handleRunEvolution()}
              onAddScanFolder={() => setScanPickerOpen(true)}
              onRunDemo={() => void handleRunDemo()}
              onOpenVirtualFolder={handleOpenVirtualFolder}
              onRenameVirtualFolder={(o, n) => void handleRenameVirtualFolder(o, n)}
              onOpenFile={(p) => void handleOpenFile(p)}
              onJumpRealFolder={(parentDir, filePath) => {
                setScreen('finder')
                void loadDirectory(parentDir, profile, {
                  pushHistory: true,
                  selectAfter: filePath,
                })
              }}
              onNotify={notify}
            />
          ) : (
            <FinderView
              profile={profile}
              listing={listing}
              viewMode={finderViewMode}
              selectedPath={selectedPath}
              showHidden={showHidden}
              onSelectPath={setSelectedPath}
              onNavigate={handleNavigate}
              onRefresh={() =>
                listing?.current &&
                void loadDirectory(listing.current, profile, {
                  pushHistory: false,
                  selectAfter: selectedPath,
                })
              }
              onOpenFile={(p) => void handleOpenFile(p)}
              onRevealPath={(p) => void handleRevealPath(p)}
              onIndexPath={(p) => void handleIndexPath(p)}
              onNotify={notify}
            />
          )}
        </main>
      </div>

      {/* 폴더 추가 스캔 모달 */}
      <FolderPickerModal
        open={scanPickerOpen}
        title={t.scanPickerTitle}
        onSelect={(selected) => {
          void api.triggerAutoSync({
            profile,
            extra_dirs: [selected],
            mode: virtualTree?.mode ?? 'hybrid',
          })
          notify(t.msgWatchFolderAdded(selected.split(/[\\/]/).pop() || selected))
        }}
        onClose={() => setScanPickerOpen(false)}
      />
    </div>
  )
}

export default App
