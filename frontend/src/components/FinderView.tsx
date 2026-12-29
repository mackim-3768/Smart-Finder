import { useEffect, useMemo, useState } from 'react'
import {
  ChevronDown,
  ChevronRight,
  ChevronUp,
  ExternalLink,
  File,
  FileSpreadsheet,
  FileText,
  Film,
  Image as ImageIcon,
  Lock,
  Presentation,
  Archive,
  Code2,
} from 'lucide-react'
import { api, formatBytes, formatDateTime } from '../api'
import { useI18n } from '../i18n'
import type { FinderDetailResponse, FinderEntry, FinderListResponse } from '../types'

export type FinderViewMode = 'icons' | 'list' | 'columns'

interface Props {
  profile: string
  listing: FinderListResponse | null
  viewMode: FinderViewMode
  selectedPath: string | null
  showHidden: boolean
  onSelectPath: (path: string | null) => void
  onNavigate: (dirPath: string) => void
  onRefresh: () => void
  onOpenFile: (path: string) => void
  onRevealPath: (path: string) => void
  onIndexPath: (dirPath: string) => void
  onNotify: (msg: string, tone?: 'info' | 'error') => void
}

type SortKey = 'name' | 'modified_at' | 'size_bytes' | 'kind'

/** macOS Finder 특유의 파란 폴더 SVG 아이콘 */
export function MacFolderIcon({ size = 16 }: { size?: number }) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill="none"
      className="shrink-0"
      aria-hidden="true"
    >
      <path
        d="M2.5 6.2C2.5 5.095 3.395 4.2 4.5 4.2H9.1C9.68 4.2 10.23 4.45 10.61 4.89L11.7 6.15C11.89 6.37 12.17 6.5 12.46 6.5H19.5C20.605 6.5 21.5 7.395 21.5 8.5V17.8C21.5 18.905 20.605 19.8 19.5 19.8H4.5C3.395 19.8 2.5 18.905 2.5 17.8V6.2Z"
        fill="url(#macFolderGrad)"
      />
      <path
        d="M2.5 8.6C2.5 7.77 3.17 7.1 4 7.1H20C20.83 7.1 21.5 7.77 21.5 8.6V17.8C21.5 18.905 20.605 19.8 19.5 19.8H4.5C3.395 19.8 2.5 18.905 2.5 17.8V8.6Z"
        fill="url(#macFolderFront)"
      />
      <defs>
        <linearGradient id="macFolderGrad" x1="12" y1="4" x2="12" y2="10" gradientUnits="userSpaceOnUse">
          <stop stopColor="#66C5FF" />
          <stop offset="1" stopColor="#3DA9FC" />
        </linearGradient>
        <linearGradient id="macFolderFront" x1="12" y1="7" x2="12" y2="20" gradientUnits="userSpaceOnUse">
          <stop stopColor="#72CEFF" />
          <stop offset="1" stopColor="#2E96F5" />
        </linearGradient>
      </defs>
    </svg>
  )
}

function EntryIcon({ entry, large = false }: { entry: FinderEntry; large?: boolean }) {
  if (entry.is_dir) return <MacFolderIcon size={large ? 48 : 16} />
  const cls = large ? 'w-11 h-11' : 'w-4 h-4 shrink-0'
  if (entry.is_sensitive) return <Lock className={`${cls} text-amber-500`} />
  const ext = entry.extension
  if (ext === '.pptx') return <Presentation className={`${cls} text-orange-500`} />
  if (ext === '.xlsx' || ext === '.csv') return <FileSpreadsheet className={`${cls} text-emerald-600`} />
  if (ext === '.pdf') return <FileText className={`${cls} text-rose-500`} />
  if (['.docx', '.hwpx', '.hwp', '.md', '.txt'].includes(ext))
    return <FileText className={`${cls} text-[#007aff]`} />
  if (entry.is_image) return <ImageIcon className={`${cls} text-purple-500`} />
  if (['.zip', '.tar', '.gz', '.tgz'].includes(ext)) return <Archive className={`${cls} text-amber-600`} />
  if (['.py', '.ts', '.tsx', '.js', '.json', '.yaml', '.yml', '.sh'].includes(ext))
    return <Code2 className={`${cls} text-sky-600`} />
  if (['.mp4', '.mov', '.mkv'].includes(ext)) return <Film className={`${cls} text-pink-500`} />
  return <File className={`${cls} text-[#86868b]`} />
}

interface ColumnPane {
  path: string
  entries: FinderEntry[]
  selectedPath: string | null
}

async function fetchEntries(path: string, profile: string, showHidden: boolean) {
  if (path.startsWith('__VIRTUAL__:')) {
    return api.virtualTreeFolder(path.replace('__VIRTUAL__:', ''), profile)
  }
  return api.fsList(path, profile, showHidden)
}

export function FinderView({
  profile,
  listing,
  viewMode,
  selectedPath,
  showHidden,
  onSelectPath,
  onNavigate,
  onRefresh,
  onOpenFile,
  onRevealPath,
  onIndexPath,
  onNotify,
}: Props) {
  const { lang, t } = useI18n()
  const [sortKey, setSortKey] = useState<SortKey>('name')
  const [sortAsc, setSortAsc] = useState(true)
  const [detail, setDetail] = useState<FinderDetailResponse | null>(null)

  // macOS Finder 컬럼 보기(Miller Columns) 멀티 컬럼 스택
  const [columns, setColumns] = useState<ColumnPane[]>([])

  // 우클릭 컨텍스트 메뉴 & 이름 변경
  const [ctxMenu, setCtxMenu] = useState<{ x: number; y: number; entry: FinderEntry } | null>(null)
  const [renamingEntry, setRenamingEntry] = useState<FinderEntry | null>(null)
  const [renameText, setRenameText] = useState('')

  useEffect(() => {
    const close = () => setCtxMenu(null)
    window.addEventListener('click', close)
    return () => window.removeEventListener('click', close)
  }, [])

  // listing이 바뀌면 컬럼 스택 초기화 (첫 컬럼 = 현재 폴더)
  useEffect(() => {
    if (!listing) {
      setColumns([])
      return
    }
    setColumns([
      {
        path: listing.current,
        entries: listing.entries,
        selectedPath: selectedPath,
      },
    ])
  }, [listing])

  // 선택한 파일 상세(Quick Look — 파일 클릭 시에만 자연스럽게 표시)
  useEffect(() => {
    if (!selectedPath || selectedPath.startsWith('__VIRTUAL__:')) {
      setDetail(null)
      return
    }
    // 디렉토리이면 Quick Look 파일 미리보기 안 띄움 (컬럼에 하위 목록이 이미 뜸)
    const isDirEntry =
      listing?.entries.find((e) => e.path === selectedPath)?.is_dir ||
      columns.some((c) => c.entries.find((e) => e.path === selectedPath)?.is_dir)
    if (isDirEntry) {
      setDetail(null)
      return
    }

    let cancelled = false
    api
      .fsDetail(selectedPath, profile)
      .then((res) => {
        if (!cancelled && !res.is_dir) setDetail(res)
      })
      .catch(() => {
        if (!cancelled) setDetail(null)
      })
    return () => {
      cancelled = true
    }
  }, [selectedPath, profile, listing, columns])

  const sortedEntries = useMemo(() => {
    if (!listing) return []
    const arr = [...listing.entries]
    arr.sort((a, b) => {
      if (a.is_dir !== b.is_dir) return a.is_dir ? -1 : 1
      let cmp = 0
      if (sortKey === 'name') cmp = a.name.localeCompare(b.name, lang)
      else if (sortKey === 'modified_at') cmp = a.modified_at.localeCompare(b.modified_at)
      else if (sortKey === 'size_bytes') cmp = a.size_bytes - b.size_bytes
      else cmp = a.kind.localeCompare(b.kind, lang)
      return sortAsc ? cmp : -cmp
    })
    return arr
  }, [listing, sortKey, sortAsc, lang])

  const handleColumnItemClick = async (colIdx: number, entry: FinderEntry) => {
    onSelectPath(entry.path)
    // 현재 컬럼 선택 상태 갱신 + 우측 컬럼 잘라내기
    const nextCols = columns.slice(0, colIdx + 1).map((c, i) =>
      i === colIdx ? { ...c, selectedPath: entry.path } : c,
    )
    setColumns(nextCols)

    if (entry.is_dir) {
      setDetail(null)
      try {
        const res = await fetchEntries(entry.path, profile, showHidden)
        setColumns([...nextCols, { path: res.current, entries: res.entries, selectedPath: null }])
      } catch {
        // 접근 불가 폴더는 조용히 패스
      }
    }
  }

  const handleDoubleClick = (entry: FinderEntry) => {
    if (entry.is_dir) onNavigate(entry.path)
    else onOpenFile(entry.path)
  }

  const handleRenameSubmit = async () => {
    if (!renamingEntry || !renameText.trim()) return
    try {
      const res = await api.fsRename(renamingEntry.path, renameText.trim(), profile)
      setRenamingEntry(null)
      onSelectPath(res.path)
      onRefresh()
      onNotify(t.msgRenamed(res.name))
    } catch (e) {
      onNotify(e instanceof Error ? e.message : t.errRenameFailed, 'error')
    }
  }

  const toggleSort = (key: SortKey) => {
    if (sortKey === key) setSortAsc((v) => !v)
    else {
      setSortKey(key)
      setSortAsc(true)
    }
  }

  const SortArrow = ({ k }: { k: SortKey }) =>
    sortKey === k ? (
      sortAsc ? (
        <ChevronUp className="w-3 h-3 inline ml-0.5" />
      ) : (
        <ChevronDown className="w-3 h-3 inline ml-0.5" />
      )
    ) : null

  return (
    <div className="h-full flex flex-col bg-white min-h-0">
      {/* 이름 변경 인라인 팝업 (평소엔 숨김) */}
      {renamingEntry && (
        <div className="flex items-center gap-2 border-b border-black/10 bg-[#f5f5f7] px-4 py-2 text-xs">
          <span className="text-[#6e6e73]">{t.renameLabel}</span>
          <input
            autoFocus
            value={renameText}
            onChange={(e) => setRenameText(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === 'Enter') void handleRenameSubmit()
              if (e.key === 'Escape') setRenamingEntry(null)
            }}
            className="rounded-md border border-[#007aff] bg-white px-2 py-1 text-xs text-[#1d1d1f] focus:outline-none w-64"
          />
          <button
            onClick={() => void handleRenameSubmit()}
            className="rounded-md bg-[#007aff] px-2.5 py-1 text-xs font-medium text-white"
          >
            {t.confirm}
          </button>
          <button
            onClick={() => setRenamingEntry(null)}
            className="text-xs text-[#6e6e73] hover:text-[#1d1d1f]"
          >
            {t.cancel}
          </button>
        </div>
      )}

      {/* 메인 Finder 영역 (화면 100% 깔끔한 화이트!) */}
      <div className="flex-1 flex min-h-0 overflow-hidden">
        {!listing ? (
          <div className="flex-1 flex items-center justify-center text-xs text-[#86868b]">
            {t.loading}
          </div>
        ) : viewMode === 'columns' ? (
          /* ========== 1. macOS Finder 기본: 컬럼 보기 (Miller Columns) ========== */
          <div className="flex-1 flex overflow-x-auto divide-x divide-[#e5e5ea] bg-white">
            {columns.map((col, colIdx) => (
              <div
                key={`${col.path}-${colIdx}`}
                className="w-60 shrink-0 h-full overflow-y-auto py-1.5 px-1.5"
              >
                {col.entries.length === 0 ? (
                  <div className="py-10 text-center text-[11px] text-[#86868b]">{t.empty}</div>
                ) : (
                  col.entries.map((entry) => {
                    const isSelected = col.selectedPath === entry.path
                    return (
                      <div
                        key={entry.path}
                        onClick={() => void handleColumnItemClick(colIdx, entry)}
                        onDoubleClick={() => handleDoubleClick(entry)}
                        onContextMenu={(e) => {
                          e.preventDefault()
                          onSelectPath(entry.path)
                          setCtxMenu({ x: e.clientX, y: e.clientY, entry })
                        }}
                        className={`flex items-center justify-between gap-2 rounded-md px-2 py-[5px] text-[13px] cursor-default ${
                          isSelected
                            ? 'bg-[#0063e1] text-white font-medium'
                            : 'text-[#1d1d1f] hover:bg-black/[0.04]'
                        }`}
                      >
                        <span className="flex items-center gap-2 min-w-0">
                          <EntryIcon entry={entry} />
                          <span className="truncate">{entry.name}</span>
                        </span>
                        {entry.is_dir && (
                          <ChevronRight
                            className={`w-3.5 h-3.5 shrink-0 ${
                              isSelected ? 'text-white/90' : 'text-[#c7c7cc]'
                            }`}
                          />
                        )}
                      </div>
                    )
                  })
                )}
              </div>
            ))}

            {/* 파일 선택 시에만 마지막 컬럼에 macOS Finder 미리보기 자연스럽게 표시! */}
            {detail && (
              <div className="w-72 shrink-0 h-full overflow-y-auto p-5 bg-white flex flex-col gap-4">
                <div className="flex items-center justify-center min-h-[120px] rounded-xl bg-[#f5f5f7] p-3">
                  {detail.is_image ? (
                    <img
                      src={api.thumbnailUrl(detail.path)}
                      alt={detail.name}
                      className="max-h-40 rounded-lg object-contain shadow-sm"
                    />
                  ) : (
                    <EntryIcon
                      entry={{
                        name: detail.name,
                        path: detail.path,
                        is_dir: false,
                        extension: detail.extension || '',
                        kind: detail.kind,
                        size_bytes: detail.size_bytes,
                        modified_at: detail.modified_at,
                        indexed: detail.indexed,
                        is_sensitive: detail.is_sensitive,
                        is_image: detail.is_image,
                        keywords: detail.keywords,
                        text_preview: '',
                        ai_tag: detail.ai_tag,
                      }}
                      large
                    />
                  )}
                </div>

                <div>
                  <div className="text-[14px] font-semibold text-[#1d1d1f] break-all selectable">
                    {detail.name}
                  </div>
                  <div className="text-[11px] text-[#86868b] mt-0.5">
                    {detail.kind} · {formatBytes(detail.size_bytes)}
                  </div>
                  <div className="mt-2.5 flex gap-1.5">
                    <button
                      onClick={() => onOpenFile(detail.path)}
                      className="inline-flex items-center gap-1 rounded-md bg-[#007aff] px-2.5 py-1 text-[11px] font-medium text-white hover:bg-[#0063e1]"
                    >
                      <ExternalLink className="w-3 h-3" /> {t.open}
                    </button>
                    <button
                      onClick={() => onRevealPath(detail.path)}
                      className="rounded-md border border-black/10 bg-[#f5f5f7] px-2.5 py-1 text-[11px] text-[#1d1d1f] hover:bg-black/5"
                    >
                      {t.actualLocation}
                    </button>
                  </div>
                </div>

                <div className="border-t border-[#e5e5ea] pt-3 space-y-1 text-[11px]">
                  <div className="flex justify-between gap-2">
                    <span className="text-[#86868b]">{t.dateModified}</span>
                    <span className="text-[#1d1d1f]">{formatDateTime(detail.modified_at)}</span>
                  </div>
                  <div className="flex justify-between gap-2">
                    <span className="text-[#86868b]">{t.dateCreated}</span>
                    <span className="text-[#1d1d1f]">{formatDateTime(detail.created_at)}</span>
                  </div>
                  <div className="flex justify-between gap-2">
                    <span className="text-[#86868b]">{t.location}</span>
                    <span className="text-[#1d1d1f] truncate max-w-[160px]" title={detail.path}>
                      {detail.path.split(/[\\/]/).slice(-2, -1)[0]}
                    </span>
                  </div>
                </div>

                {detail.extracted_text && (
                  <div className="border-t border-[#e5e5ea] pt-3 space-y-1.5">
                    <div className="text-[10px] font-semibold text-[#86868b]">{t.aiSummary}</div>
                    <div className="rounded-lg bg-[#f5f5f7] p-2.5 text-[11px] text-[#3a3a3c] leading-relaxed max-h-48 overflow-y-auto whitespace-pre-wrap selectable">
                      {detail.extracted_text}
                    </div>
                  </div>
                )}
              </div>
            )}
          </div>
        ) : viewMode === 'list' ? (
          /* ========== 2. macOS Finder 목록 보기 ========== */
          <div className="flex-1 overflow-auto bg-white">
            <table className="w-full text-left border-collapse text-[13px]">
              <thead className="sticky top-0 z-10 bg-white/95 backdrop-blur border-b border-[#e5e5ea] text-[11px] text-[#86868b]">
                <tr>
                  <th
                    onClick={() => toggleSort('name')}
                    className="py-1.5 pl-4 pr-3 font-medium cursor-pointer hover:text-[#1d1d1f]"
                  >
                    {t.colName} <SortArrow k="name" />
                  </th>
                  <th
                    onClick={() => toggleSort('modified_at')}
                    className="py-1.5 px-3 font-medium cursor-pointer hover:text-[#1d1d1f] w-36"
                  >
                    {t.colModified} <SortArrow k="modified_at" />
                  </th>
                  <th
                    onClick={() => toggleSort('size_bytes')}
                    className="py-1.5 px-3 font-medium cursor-pointer hover:text-[#1d1d1f] w-24 text-right"
                  >
                    {t.colSize} <SortArrow k="size_bytes" />
                  </th>
                  <th
                    onClick={() => toggleSort('kind')}
                    className="py-1.5 px-3 font-medium cursor-pointer hover:text-[#1d1d1f] w-40 hidden md:table-cell"
                  >
                    {t.colKind} <SortArrow k="kind" />
                  </th>
                </tr>
              </thead>
              <tbody>
                {sortedEntries.map((entry, idx) => {
                  const selected = selectedPath === entry.path
                  return (
                    <tr
                      key={entry.path}
                      onClick={() => onSelectPath(entry.path)}
                      onDoubleClick={() => handleDoubleClick(entry)}
                      onContextMenu={(e) => {
                        e.preventDefault()
                        onSelectPath(entry.path)
                        setCtxMenu({ x: e.clientX, y: e.clientY, entry })
                      }}
                      className={`cursor-default ${
                        selected
                          ? 'bg-[#0063e1] text-white'
                          : idx % 2 === 1
                            ? 'bg-[#f5f5f7]/60 hover:bg-black/[0.04]'
                            : 'bg-white hover:bg-black/[0.04]'
                      }`}
                    >
                      <td className="py-1.5 pl-4 pr-3">
                        <div className="flex items-center gap-2 min-w-0">
                          <EntryIcon entry={entry} />
                          <span className="truncate">{entry.name}</span>
                        </div>
                      </td>
                      <td
                        className={`py-1.5 px-3 text-[12px] whitespace-nowrap ${
                          selected ? 'text-white/90' : 'text-[#86868b]'
                        }`}
                      >
                        {entry.modified_at ? formatDateTime(entry.modified_at) : '--'}
                      </td>
                      <td
                        className={`py-1.5 px-3 text-[12px] text-right whitespace-nowrap ${
                          selected ? 'text-white/90' : 'text-[#86868b]'
                        }`}
                      >
                        {entry.is_dir ? '--' : formatBytes(entry.size_bytes)}
                      </td>
                      <td
                        className={`py-1.5 px-3 text-[12px] truncate hidden md:table-cell ${
                          selected ? 'text-white/90' : 'text-[#86868b]'
                        }`}
                      >
                        {entry.kind}
                      </td>
                    </tr>
                  )
                })}
              </tbody>
            </table>
          </div>
        ) : (
          /* ========== 3. macOS Finder 아이콘 보기 ========== */
          <div className="flex-1 overflow-auto p-5 bg-white grid grid-cols-3 sm:grid-cols-4 md:grid-cols-6 lg:grid-cols-7 gap-4 content-start">
            {sortedEntries.map((entry) => {
              const selected = selectedPath === entry.path
              return (
                <div
                  key={entry.path}
                  onClick={() => onSelectPath(entry.path)}
                  onDoubleClick={() => handleDoubleClick(entry)}
                  onContextMenu={(e) => {
                    e.preventDefault()
                    onSelectPath(entry.path)
                    setCtxMenu({ x: e.clientX, y: e.clientY, entry })
                  }}
                  className="flex flex-col items-center p-2 rounded-xl cursor-default"
                >
                  <div
                    className={`w-16 h-14 flex items-center justify-center rounded-lg mb-1.5 ${
                      selected ? 'bg-black/[0.08]' : ''
                    }`}
                  >
                    {entry.is_image ? (
                      <img
                        src={api.thumbnailUrl(entry.path)}
                        alt={entry.name}
                        loading="lazy"
                        className="max-w-14 max-h-12 rounded object-cover shadow-sm"
                      />
                    ) : (
                      <EntryIcon entry={entry} large />
                    )}
                  </div>
                  <span
                    className={`text-[12px] text-center leading-tight line-clamp-2 break-all px-1.5 py-0.5 rounded ${
                      selected ? 'bg-[#0063e1] text-white font-medium' : 'text-[#1d1d1f]'
                    }`}
                  >
                    {entry.name}
                  </span>
                </div>
              )
            })}
          </div>
        )}
      </div>

      {/* macOS 라이트 우클릭 컨텍스트 메뉴 */}
      {ctxMenu && (
        <div
          style={{
            left: Math.min(ctxMenu.x, window.innerWidth - 190),
            top: Math.min(ctxMenu.y, window.innerHeight - 170),
          }}
          className="fixed z-50 w-44 rounded-xl border border-black/10 bg-white/95 backdrop-blur-xl shadow-xl py-1 text-[12px] text-[#1d1d1f]"
        >
          <button
            onClick={() => {
              handleDoubleClick(ctxMenu.entry)
              setCtxMenu(null)
            }}
            className="w-full px-3 py-1.5 text-left hover:bg-[#007aff] hover:text-white"
          >
            {ctxMenu.entry.is_dir ? t.open : t.openWithDefaultApp}
          </button>
          {!ctxMenu.entry.path.startsWith('__VIRTUAL__:') && (
            <>
              <button
                onClick={() => {
                  onRevealPath(ctxMenu.entry.path)
                  setCtxMenu(null)
                }}
                className="w-full px-3 py-1.5 text-left hover:bg-[#007aff] hover:text-white"
              >
                {t.showInFinder}
              </button>
              <button
                onClick={() => {
                  setRenamingEntry(ctxMenu.entry)
                  setRenameText(ctxMenu.entry.name)
                  setCtxMenu(null)
                }}
                className="w-full px-3 py-1.5 text-left hover:bg-[#007aff] hover:text-white"
              >
                {t.rename}
              </button>
              {ctxMenu.entry.is_dir && (
                <>
                  <div className="my-1 border-t border-black/10" />
                  <button
                    onClick={() => {
                      onIndexPath(ctxMenu.entry.path)
                      setCtxMenu(null)
                    }}
                    className="w-full px-3 py-1.5 text-left text-[#007aff] hover:bg-[#007aff] hover:text-white"
                  >
                    {t.addToAiTree}
                  </button>
                </>
              )}
            </>
          )}
        </div>
      )}
    </div>
  )
}
